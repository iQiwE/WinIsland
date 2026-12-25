use std::ffi::c_void;
use std::mem::size_of;
use std::sync::OnceLock;

use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use slint::winit_030::winit::window::Window as WinitWindow;
use windows::core::PCSTR;
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmExtendFrameIntoClientArea, DwmSetWindowAttribute, DWMSBT_NONE, DWMSBT_TRANSIENTWINDOW,
    DWMWA_BORDER_COLOR, DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE,
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DWM_SYSTEMBACKDROP_TYPE,
    DWM_WINDOW_CORNER_PREFERENCE,
};
use windows::Win32::Graphics::Gdi::{
    CreateRoundRectRgn, DeleteObject, GetMonitorInfoW, MonitorFromPoint, SetWindowRgn,
    MONITORINFO, MONITOR_DEFAULTTOPRIMARY,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, RegisterHotKey, UnregisterHotKey, MOD_ALT, MOD_NOREPEAT, MOD_SHIFT,
    VK_LBUTTON,
};
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClassNameW, GetCursorPos, GetForegroundWindow, GetWindowLongPtrW, IsIconic,
    SetWindowLongPtrW, SetWindowPos, ShowWindow, EVENT_SYSTEM_FOREGROUND,
    EVENT_SYSTEM_MINIMIZEEND, EVENT_SYSTEM_MINIMIZESTART, GWL_EXSTYLE, HWND_TOPMOST,
    MA_NOACTIVATE, SWP_NOACTIVATE, SWP_NOOWNERZORDER, SW_HIDE, SW_SHOWNOACTIVATE,
    WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WM_HOTKEY, WM_MOUSEACTIVATE, WM_NCDESTROY,
    WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
};

const NO_ACTIVATE_SUBCLASS_ID: usize = 0x5749_4E49; // "WINI"
const HOTKEY_TOGGLE_ID: i32 = 1;
const DWMWA_COLOR_NONE: u32 = 0xFFFF_FFFE;
const WCA_ACCENT_POLICY: u32 = 19;
const ACCENT_ENABLE_ACRYLICBLURBEHIND: u32 = 4;

static HOTKEY_CALLBACK: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();
static FOREGROUND_CALLBACK: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackdropKind {
    /// Windows 11 22H2+ native DWM Acrylic (DWMSBT_TRANSIENTWINDOW + DWMWCP_ROUND)
    Win11Acrylic,
    /// Windows 10 fallback via SetWindowCompositionAttribute
    LegacyAcrylic,
}

#[repr(C)]
struct AccentPolicy {
    accent_state: u32,
    accent_flags: u32,
    gradient_color: u32, // Формат ABGR (0xAABBGGRR)
    animation_id: u32,
}

#[repr(C)]
struct WindowCompositionAttribData {
    attribute: u32,
    data: *mut c_void,
    size_of_data: usize,
}

type SetWindowCompositionAttributeFn =
    unsafe extern "system" fn(HWND, *mut WindowCompositionAttribData) -> BOOL;

/// Извлекает нативный Win32 HWND из окна winit через raw-window-handle 0.6.
pub fn hwnd_from_winit(window: &WinitWindow) -> Option<HWND> {
    let handle = window.window_handle().ok()?;
    match handle.as_raw() {
        RawWindowHandle::Win32(win32) => Some(HWND(win32.hwnd.get() as *mut c_void)),
        _ => None,
    }
}

/// Настраивает окно островка: не забирает фокус у игр, не отображается в панели задач,
/// всегда поверх всех окон, включает нативный Acrylic blur через DWM API
/// и регистрирует глобальную горячую клавишу `Alt+Shift+I`.
pub fn configure_island_window<F>(hwnd: HWND, on_hotkey: F) -> BackdropKind
where
    F: Fn() + Send + Sync + 'static,
{
    let _ = HOTKEY_CALLBACK.set(Box::new(on_hotkey));

    unsafe {
        // 1. Extended-стили: поверх всех окон, toolwindow (без иконки на таскбаре), без активации.
        let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        let new_ex_style = (ex_style
            | WS_EX_TOPMOST.0
            | WS_EX_TOOLWINDOW.0
            | WS_EX_NOACTIVATE.0)
            & !WS_EX_APPWINDOW.0;
        let _ = SetWindowLongPtrW(hwnd, GWL_EXSTYLE, new_ex_style as isize);

        // 2. Сабклассинг WM_MOUSEACTIVATE -> MA_NOACTIVATE и обработка глобального WM_HOTKEY.
        let _ = SetWindowSubclass(hwnd, Some(no_activate_subclass), NO_ACTIVATE_SUBCLASS_ID, 0);

        // 3. Глобальный хоткей Alt + Shift + I для показа/скрытия островка.
        let _ = RegisterHotKey(
            hwnd,
            HOTKEY_TOGGLE_ID,
            MOD_ALT | MOD_SHIFT | MOD_NOREPEAT,
            b'I' as u32,
        );

        // 3. Расширяем прозрачную DWM-рамку на всю клиентскую область.
        let margins = MARGINS {
            cxLeftWidth: -1,
            cxRightWidth: -1,
            cyTopHeight: -1,
            cyBottomHeight: -1,
        };
        let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);

        // 4. Принудительная тёмная тема для корректного оттенка системного Acrylic.
        let dark_mode = BOOL::from(true);
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &dark_mode as *const _ as *const c_void,
            size_of::<BOOL>() as u32,
        );

        // 5. Убираем системную серую рамку Windows 11 (рисуем свою 1px rgba(255,255,255,0.10) в Slint).
        let border_none = DWMWA_COLOR_NONE;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR,
            &border_none as *const _ as *const c_void,
            size_of::<u32>() as u32,
        );

        // 6. Нативные скруглённые углы Windows 11.
        let corner_pref: DWM_WINDOW_CORNER_PREFERENCE = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &corner_pref as *const _ as *const c_void,
            size_of::<DWM_WINDOW_CORNER_PREFERENCE>() as u32,
        );

        // 7. Windows 11 22H2+ Acrylic Backdrop (DWMSBT_TRANSIENTWINDOW), с откатом на Windows 10.
        let backdrop: DWM_SYSTEMBACKDROP_TYPE = DWMSBT_TRANSIENTWINDOW;
        let dwm_res = DwmSetWindowAttribute(
            hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE,
            &backdrop as *const _ as *const c_void,
            size_of::<DWM_SYSTEMBACKDROP_TYPE>() as u32,
        );

        if dwm_res.is_ok() {
            BackdropKind::Win11Acrylic
        } else {
            enable_legacy_acrylic(hwnd);
            BackdropKind::LegacyAcrylic
        }
    }
}

/// Возвращает логические размеры основного монитора `(width, height)`.
pub fn primary_monitor_logical_size(scale_factor: f32) -> (f32, f32) {
    let scale = scale_factor.max(1.0);
    unsafe {
        let monitor = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(monitor, &mut info).as_bool() {
            let mon = info.rcMonitor;
            (
                (mon.right - mon.left) as f32 / scale,
                (mon.bottom - mon.top) as f32 / scale,
            )
        } else {
            (1920.0, 1080.0)
        }
    }
}

/// Возвращает глобальную позицию курсора в логических координатах относительно основного монитора.
pub fn current_cursor_logical(scale_factor: f32) -> Option<(f32, f32)> {
    let scale = scale_factor.max(1.0);
    unsafe {
        let mut pt = POINT::default();
        if GetCursorPos(&mut pt).is_err() {
            return None;
        }
        let monitor = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(monitor, &mut info).as_bool() {
            let mon = info.rcMonitor;
            Some((
                (pt.x - mon.left) as f32 / scale,
                (pt.y - mon.top) as f32 / scale,
            ))
        } else {
            Some((pt.x as f32 / scale, pt.y as f32 / scale))
        }
    }
}

/// Позиционирует островок по заданным логическим координатам относительно основного монитора
/// (если `x_logical == None`, центрирует по горизонтали), не активируя окно.
pub fn position_and_resize_at(
    hwnd: HWND,
    x_logical: Option<f32>,
    y_logical: f32,
    logical_w: f32,
    logical_h: f32,
    scale_factor: f32,
    use_pill_region: bool,
    corner_radius_logical: f32,
) {
    let scale = scale_factor.max(1.0);
    let w_px = (logical_w * scale).round().max(1.0) as i32;
    let h_px = (logical_h * scale).round().max(1.0) as i32;
    let y_off_px = (y_logical * scale).round() as i32;

    unsafe {
        let monitor = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };

        let (x, y) = if GetMonitorInfoW(monitor, &mut info).as_bool() {
            let mon = info.rcMonitor;
            let mon_w = mon.right - mon.left;
            let x_px = match x_logical {
                Some(xl) => mon.left + (xl * scale).round() as i32,
                None => mon.left + (mon_w - w_px) / 2,
            };
            (x_px, mon.top + y_off_px)
        } else {
            (x_logical.unwrap_or(0.0).round() as i32, y_off_px)
        };

        let _ = SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            x,
            y,
            w_px,
            h_px,
            SWP_NOACTIVATE | SWP_NOOWNERZORDER,
        );

        if use_pill_region {
            let diam = ((corner_radius_logical * 2.0) * scale).round().max(2.0) as i32;
            let rgn = CreateRoundRectRgn(0, 0, w_px + 1, h_px + 1, diam, diam);
            if !rgn.is_invalid() {
                // После успешного SetWindowRgn система владеет HRGN и сама освобождает его.
                if SetWindowRgn(hwnd, rgn, true) == 0 {
                    let _ = DeleteObject(rgn);
                }
            }
        }
    }
}

/// Возвращает `true`, если на переднем плане активна обычная программа (не рабочий стол и не панель задач).
pub fn is_foreground_app_active(own_hwnd: HWND) -> bool {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() || fg == own_hwnd || IsIconic(fg).as_bool() {
            return false;
        }

        let mut class_buf = [0u16; 128];
        let len = GetClassNameW(fg, &mut class_buf);
        if len <= 0 {
            return false;
        }
        let class_name = String::from_utf16_lossy(&class_buf[..len as usize]);

        // Классы оболочки Windows (рабочий стол и панель задач) считаем «рабочим столом».
        !matches!(
            class_name.as_str(),
            "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
        )
    }
}

/// Устанавливает лёгкие out-of-context хуки Windows на смену активного окна / сворачивание.
pub fn install_foreground_hooks<F>(on_change: F) -> Vec<HWINEVENTHOOK>
where
    F: Fn() + Send + Sync + 'static,
{
    let _ = FOREGROUND_CALLBACK.set(Box::new(on_change));
    let mut hooks = Vec::new();
    let flags = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;

    unsafe {
        let h_fg = SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            None,
            Some(foreground_event_proc),
            0,
            0,
            flags,
        );
        if !h_fg.is_invalid() {
            hooks.push(h_fg);
        }

        let h_min = SetWinEventHook(
            EVENT_SYSTEM_MINIMIZESTART,
            EVENT_SYSTEM_MINIMIZEEND,
            None,
            Some(foreground_event_proc),
            0,
            0,
            flags,
        );
        if !h_min.is_invalid() {
            hooks.push(h_min);
        }
    }

    hooks
}

pub fn remove_foreground_hooks(hooks: &[HWINEVENTHOOK]) {
    unsafe {
        for hook in hooks {
            let _ = UnhookWinEvent(*hook);
        }
    }
}

unsafe extern "system" fn foreground_event_proc(
    _h_win_event_hook: HWINEVENTHOOK,
    _event: u32,
    _hwnd: HWND,
    _id_object: i32,
    _id_child: i32,
    _id_event_thread: u32,
    _dwms_event_time: u32,
) {
    if let Some(cb) = FOREGROUND_CALLBACK.get() {
        cb();
    }
}

/// Включает или полностью отключает системное Acrylic-размытие, чтобы при `opacity = 0.0`
/// позади окна не оставался тёмный размытый прямоугольник DWM.
pub fn set_backdrop_enabled(hwnd: HWND, backdrop: BackdropKind, enabled: bool) {
    unsafe {
        match backdrop {
            BackdropKind::Win11Acrylic => {
                let kind: DWM_SYSTEMBACKDROP_TYPE = if enabled {
                    DWMSBT_TRANSIENTWINDOW
                } else {
                    DWMSBT_NONE
                };
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_SYSTEMBACKDROP_TYPE,
                    &kind as *const _ as *const c_void,
                    size_of::<DWM_SYSTEMBACKDROP_TYPE>() as u32,
                );
            }
            BackdropKind::LegacyAcrylic => {
                if enabled {
                    enable_legacy_acrylic(hwnd);
                } else {
                    disable_legacy_acrylic(hwnd);
                }
            }
        }
    }
}

unsafe fn disable_legacy_acrylic(hwnd: HWND) {
    let Ok(user32) = GetModuleHandleA(PCSTR(b"user32.dll\0".as_ptr())) else {
        return;
    };
    let Some(proc_addr) = GetProcAddress(user32, PCSTR(b"SetWindowCompositionAttribute\0".as_ptr()))
    else {
        return;
    };
    let set_attrib: SetWindowCompositionAttributeFn = std::mem::transmute(proc_addr);
    let mut accent = AccentPolicy {
        accent_state: 0, // ACCENT_DISABLED
        accent_flags: 0,
        gradient_color: 0,
        animation_id: 0,
    };
    let mut data = WindowCompositionAttribData {
        attribute: WCA_ACCENT_POLICY,
        data: &mut accent as *mut _ as *mut c_void,
        size_of_data: size_of::<AccentPolicy>(),
    };
    let _ = set_attrib(hwnd, &mut data);
}

unsafe fn enable_legacy_acrylic(hwnd: HWND) {
    let Ok(user32) = GetModuleHandleA(PCSTR(b"user32.dll\0".as_ptr())) else {
        return;
    };
    let Some(proc_addr) = GetProcAddress(user32, PCSTR(b"SetWindowCompositionAttribute\0".as_ptr()))
    else {
        return;
    };

    let set_attrib: SetWindowCompositionAttributeFn = std::mem::transmute(proc_addr);

    let mut accent = AccentPolicy {
        accent_state: ACCENT_ENABLE_ACRYLICBLURBEHIND,
        accent_flags: 2,
        gradient_color: 0xB814_1010, // Полупрозрачный матовый тёмно-графитовый (ABGR)
        animation_id: 0,
    };

    let mut data = WindowCompositionAttribData {
        attribute: WCA_ACCENT_POLICY,
        data: &mut accent as *mut _ as *mut c_void,
        size_of_data: size_of::<AccentPolicy>(),
    };

    let _ = set_attrib(hwnd, &mut data);
}

/// Полностью скрывает окно на уровне Win32, чтобы оно не перехватывало клики по вкладкам браузера.
pub fn hide_window(hwnd: HWND) {
    unsafe {
        let _ = ShowWindow(hwnd, SW_HIDE);
    }
}

/// Показывает окно без захвата фокуса у игр и полноэкранных приложений.
pub fn show_window_no_activate(hwnd: HWND) {
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    }
}

use crate::config::DockEdge;

/// Проверяет, находится ли курсор в узкой зоне (по умолчанию 3 px) у заданного края экрана
/// (`Top`, `Bottom`, `Left`, `Right`). Игнорируется при зажатой ЛКМ.
pub fn is_cursor_in_dock_edge(
    edge: DockEdge,
    center_along_logical: Option<f32>,
    half_span_logical: f32,
    edge_thickness_px: i32,
    scale_factor: f32,
) -> bool {
    let scale = scale_factor.max(1.0);
    unsafe {
        if GetAsyncKeyState(VK_LBUTTON.0 as i32) < 0 {
            return false;
        }
        let mut pt = POINT::default();
        if GetCursorPos(&mut pt).is_err() {
            return false;
        }

        let monitor = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(monitor, &mut info).as_bool() {
            return false;
        }

        let mon = info.rcMonitor;
        let half_span_px = (half_span_logical * scale).round() as i32;

        match edge {
            DockEdge::Top | DockEdge::Bottom => {
                let center_x = match center_along_logical {
                    Some(cx) => mon.left + (cx * scale).round() as i32,
                    None => mon.left + (mon.right - mon.left) / 2,
                };
                let near_edge = if edge == DockEdge::Top {
                    pt.y >= mon.top && pt.y <= mon.top + edge_thickness_px
                } else {
                    pt.y <= mon.bottom && pt.y >= mon.bottom - edge_thickness_px
                };
                near_edge && (pt.x - center_x).abs() <= half_span_px
            }
            DockEdge::Left | DockEdge::Right => {
                let center_y = match center_along_logical {
                    Some(cy) => mon.top + (cy * scale).round() as i32,
                    None => mon.top + (mon.bottom - mon.top) / 2,
                };
                let near_edge = if edge == DockEdge::Left {
                    pt.x >= mon.left && pt.x <= mon.left + edge_thickness_px
                } else {
                    pt.x <= mon.right && pt.x >= mon.right - edge_thickness_px
                };
                near_edge && (pt.y - center_y).abs() <= half_span_px
            }
        }
    }
}

unsafe extern "system" fn no_activate_subclass(
    hwnd: HWND,
    umsg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _uid_subclass: usize,
    _dw_ref_data: usize,
) -> LRESULT {
    match umsg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_HOTKEY => {
            if wparam.0 as i32 == HOTKEY_TOGGLE_ID {
                if let Some(cb) = HOTKEY_CALLBACK.get() {
                    cb();
                }
                return LRESULT(0);
            }
            DefSubclassProc(hwnd, umsg, wparam, lparam)
        }
        WM_NCDESTROY => {
            let _ = UnregisterHotKey(hwnd, HOTKEY_TOGGLE_ID);
            let _ = RemoveWindowSubclass(hwnd, Some(no_activate_subclass), NO_ACTIVATE_SUBCLASS_ID);
            DefSubclassProc(hwnd, umsg, wparam, lparam)
        }
        _ => DefSubclassProc(hwnd, umsg, wparam, lparam),
    }
}
