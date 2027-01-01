use std::ffi::c_void;
use std::mem::size_of;
use std::sync::OnceLock;

use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use slint::winit_030::winit::window::Window as WinitWindow;
use windows::core::{w, PCSTR, PCWSTR};
use windows::Win32::Foundation::{BOOL, COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmExtendFrameIntoClientArea, DwmSetWindowAttribute, DWMSBT_NONE, DWMSBT_TRANSIENTWINDOW,
    DWMWA_BORDER_COLOR, DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE,
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DWM_SYSTEMBACKDROP_TYPE,
    DWM_WINDOW_CORNER_PREFERENCE,
};
use windows::Win32::Graphics::Gdi::{
    CreateRoundRectRgn, CreateSolidBrush, DeleteObject, EnumDisplayMonitors, GetMonitorInfoW,
    MonitorFromWindow, RedrawWindow, SetWindowRgn, HDC, HMONITOR, MONITORINFO, MONITORINFOEXW,
    MONITOR_DEFAULTTONEAREST, RDW_FRAME, RDW_INVALIDATE, RDW_UPDATENOW,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
    COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleA, GetModuleHandleW, GetProcAddress};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, RegisterHotKey, UnregisterHotKey, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT,
    MOD_SHIFT, VK_LBUTTON,
};
use windows::Win32::UI::Shell::{
    DefSubclassProc, ITaskbarList, RemoveWindowSubclass, SetWindowSubclass, TaskbarList,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, GetClassNameW, GetCursorPos, GetForegroundWindow,
    GetWindowLongPtrW, GetWindowRect, IsIconic, RegisterClassW, SetLayeredWindowAttributes,
    SetWindowLongPtrW, SetWindowPos, ShowWindow, EVENT_SYSTEM_FOREGROUND,
    EVENT_SYSTEM_MINIMIZEEND,
    EVENT_SYSTEM_MINIMIZESTART, GWL_EXSTYLE, GWL_STYLE, HWND_TOPMOST, LWA_ALPHA, MA_NOACTIVATE,
    SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_NOZORDER,
    SW_HIDE, SW_SHOWNOACTIVATE, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS, WM_HOTKEY,
    WM_MOUSEACTIVATE, WM_NCCALCSIZE, WM_NCDESTROY, WNDCLASSW, WS_BORDER, WS_CAPTION,
    WS_EX_APPWINDOW,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
    WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_POPUP, WS_SYSMENU, WS_THICKFRAME,
};

const NO_ACTIVATE_SUBCLASS_ID: usize = 0x5749_4E49; // "WINI"
const HOTKEY_TOGGLE_ID: i32 = 1;
const HOTKEY_MIC_MUTE_ID: i32 = 2;
const HOTKEY_CLICK_THROUGH_ID: i32 = 3;
const DWMWA_COLOR_NONE: u32 = 0xFFFF_FFFE;
const WCA_ACCENT_POLICY: u32 = 19;
const ACCENT_ENABLE_ACRYLICBLURBEHIND: u32 = 4;
const MONITORINFOF_PRIMARY: u32 = 1;

static HOTKEY_CALLBACK: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();
static MIC_HOTKEY_CALLBACK: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();
static CLICK_THROUGH_CALLBACK: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();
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
pub fn configure_island_window<F, G, H>(
    hwnd: HWND,
    toggle_hotkey: crate::config::Hotkey,
    mic_hotkey: crate::config::Hotkey,
    click_through_hotkey: crate::config::Hotkey,
    on_hotkey: F,
    on_mic_hotkey: G,
    on_click_through_hotkey: H,
) -> BackdropKind
where
    F: Fn() + Send + Sync + 'static,
    G: Fn() + Send + Sync + 'static,
    H: Fn() + Send + Sync + 'static,
{
    let _ = HOTKEY_CALLBACK.set(Box::new(on_hotkey));
    let _ = MIC_HOTKEY_CALLBACK.set(Box::new(on_mic_hotkey));
    let _ = CLICK_THROUGH_CALLBACK.set(Box::new(on_click_through_hotkey));

    unsafe {
        // 1. Обычные стили: чистый WS_POPUP без системного заголовка/кнопки закрытия «×».
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
        let strip_mask = WS_CAPTION.0
            | WS_SYSMENU.0
            | WS_MINIMIZEBOX.0
            | WS_MAXIMIZEBOX.0
            | WS_THICKFRAME.0
            | WS_BORDER.0;
        let new_style = (style & !strip_mask) | WS_POPUP.0;
        let _ = SetWindowLongPtrW(hwnd, GWL_STYLE, new_style as isize);

        // 2. Extended-стили: поверх всех окон, toolwindow (без иконки на таскбаре), без активации.
        let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        let new_ex_style = (ex_style
            | WS_EX_TOPMOST.0
            | WS_EX_TOOLWINDOW.0
            | WS_EX_NOACTIVATE.0)
            & !WS_EX_APPWINDOW.0;
        let _ = SetWindowLongPtrW(hwnd, GWL_EXSTYLE, new_ex_style as isize);

        // 2. Сабклассинг WM_MOUSEACTIVATE -> MA_NOACTIVATE, WM_NCCALCSIZE -> 0 и глобальный WM_HOTKEY.
        // Устанавливаем ДО SWP_FRAMECHANGED, чтобы Windows не резервировала место под системный заголовок.
        let _ = SetWindowSubclass(hwnd, Some(no_activate_subclass), NO_ACTIVATE_SUBCLASS_ID, 0);

        let _ = SetWindowPos(
            hwnd,
            None,
            0,
            0,
            0,
            0,
            SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        );

        // Принудительно удаляем вкладку с панели задач (fix для Win7-оболочек / StartAllBack / RetroBar).
        remove_from_taskbar(hwnd);

        // 3. Регистрируем глобальные хоткеи из конфига.
        let _ = register_toggle_hotkey(hwnd, toggle_hotkey);
        let _ = register_mic_hotkey(hwnd, mic_hotkey);
        let _ = register_click_through_hotkey(hwnd, click_through_hotkey);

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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonitorBounds {
    pub index: usize,
    pub label: String,
    pub device_name: String,
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
    pub is_primary: bool,
}

impl MonitorBounds {
    pub fn primary_fallback() -> Self {
        Self {
            index: 0,
            label: "Монитор 1 (основной)".to_string(),
            device_name: String::new(),
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
            is_primary: true,
        }
    }

    pub fn logical_size(&self, scale_factor: f32) -> (f32, f32) {
        let scale = scale_factor.max(1.0);
        (
            (self.right - self.left).max(1) as f32 / scale,
            (self.bottom - self.top).max(1) as f32 / scale,
        )
    }

    pub fn contains_px(&self, x: i32, y: i32) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }
}

unsafe extern "system" fn enum_monitors_proc(
    hmonitor: HMONITOR,
    _hdc: HDC,
    _lprect: *mut RECT,
    lparam: LPARAM,
) -> BOOL {
    let list = &mut *(lparam.0 as *mut Vec<MonitorBounds>);
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    if GetMonitorInfoW(hmonitor, &mut info.monitorInfo as *mut MONITORINFO).as_bool() {
        let rc = info.monitorInfo.rcMonitor;
        let is_primary = (info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY) != 0;
        let dev_len = info
            .szDevice
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(info.szDevice.len());
        let device_name = String::from_utf16_lossy(&info.szDevice[..dev_len]);
        let w = rc.right - rc.left;
        let h = rc.bottom - rc.top;
        list.push(MonitorBounds {
            index: 0,
            label: format!("{w}×{h}"),
            device_name,
            left: rc.left,
            top: rc.top,
            right: rc.right,
            bottom: rc.bottom,
            is_primary,
        });
    }
    BOOL::from(true)
}

/// Перечисляет все подключённые мониторы (режим «Расширенный»).
/// Основной монитор всегда идёт первым.
pub fn enumerate_monitors() -> Vec<MonitorBounds> {
    let mut list: Vec<MonitorBounds> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(
            None,
            None,
            Some(enum_monitors_proc),
            LPARAM(&mut list as *mut _ as isize),
        );
    }
    if list.is_empty() {
        return vec![MonitorBounds::primary_fallback()];
    }
    list.sort_by(|a, b| {
        b.is_primary
            .cmp(&a.is_primary)
            .then_with(|| a.left.cmp(&b.left))
            .then_with(|| a.top.cmp(&b.top))
    });
    for (i, m) in list.iter_mut().enumerate() {
        m.index = i;
        let suffix = if m.is_primary { ", основн." } else { "" };
        m.label = format!("Монитор {} ({}{})", i + 1, m.label, suffix);
    }
    list
}

/// Возвращает выбранный монитор по имени устройства или основной монитор.
pub fn resolve_monitor(device_name: Option<&str>) -> MonitorBounds {
    let list = enumerate_monitors();
    if let Some(target) = device_name {
        if let Some(found) = list
            .iter()
            .find(|m| !m.device_name.is_empty() && m.device_name.eq_ignore_ascii_case(target))
        {
            return found.clone();
        }
    }
    list.into_iter()
        .next()
        .unwrap_or_else(MonitorBounds::primary_fallback)
}

/// Возвращает глобальную позицию курсора в физических пикселях.
pub fn current_cursor_physical() -> Option<(i32, i32)> {
    unsafe {
        let mut pt = POINT::default();
        if GetCursorPos(&mut pt).is_err() {
            return None;
        }
        Some((pt.x, pt.y))
    }
}

/// Возвращает глобальную позицию курсора в логических координатах относительно указанного монитора.
pub fn current_cursor_logical_on(mon: &MonitorBounds, scale_factor: f32) -> Option<(f32, f32)> {
    let scale = scale_factor.max(1.0);
    let (px, py) = current_cursor_physical()?;
    Some(((px - mon.left) as f32 / scale, (py - mon.top) as f32 / scale))
}

/// Позиционирует островок на выбранном мониторе по заданным логическим координатам
/// (если `x_logical == None`, центрирует по горизонтали), не активируя окно.
pub fn position_and_resize_on_monitor(
    hwnd: HWND,
    mon: &MonitorBounds,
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

    let mon_w = mon.right - mon.left;
    let x_px = match x_logical {
        Some(xl) => mon.left + (xl * scale).round() as i32,
        None => mon.left + (mon_w - w_px) / 2,
    };
    let y_px = mon.top + y_off_px;

    unsafe {
        let _ = SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            x_px,
            y_px,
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

/// Возвращает `true`, если активное окно (не оболочка и не сам островок) занимает весь монитор.
pub fn is_fullscreen_app_active(island_hwnd: HWND) -> bool {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.is_invalid() || fg == island_hwnd || IsIconic(fg).as_bool() {
            return false;
        }
        let mut class_buf = [0u16; 64];
        let len = GetClassNameW(fg, &mut class_buf);
        if len > 0 {
            let class_name = String::from_utf16_lossy(&class_buf[..len as usize]);
            if matches!(
                class_name.as_str(),
                "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
            ) {
                return false;
            }
        }
        let mut rect = RECT::default();
        if GetWindowRect(fg, &mut rect).is_err() {
            return false;
        }
        let hmon = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(hmon, &mut mi).as_bool() {
            return false;
        }
        let m = mi.rcMonitor;
        rect.left <= m.left && rect.top <= m.top && rect.right >= m.right && rect.bottom >= m.bottom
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

/// Принудительно убирает кнопку окна с панели задач (включая сторонние Win7-оболочки
/// вроде StartAllBack / ExplorerPatcher / RetroBar), вызывая `ITaskbarList::DeleteTab`.
pub fn remove_from_taskbar(hwnd: HWND) {
    unsafe {
        let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let should_uninit = hr.is_ok();
        if let Ok(taskbar) =
            CoCreateInstance::<_, ITaskbarList>(&TaskbarList, None, CLSCTX_INPROC_SERVER)
        {
            let _ = taskbar.HrInit();
            let _ = taskbar.DeleteTab(hwnd);
        }
        if should_uninit {
            CoUninitialize();
        }
    }
}

/// Полностью скрывает окно на уровне Win32, чтобы оно не перехватывало клики по вкладкам браузера.
pub fn hide_window(hwnd: HWND) {
    unsafe {
        let _ = ShowWindow(hwnd, SW_HIDE);
    }
}

pub fn register_toggle_hotkey(hwnd: HWND, hk: crate::config::Hotkey) -> bool {
    register_hotkey_id(hwnd, HOTKEY_TOGGLE_ID, hk)
}

pub fn register_mic_hotkey(hwnd: HWND, hk: crate::config::Hotkey) -> bool {
    register_hotkey_id(hwnd, HOTKEY_MIC_MUTE_ID, hk)
}

pub fn register_click_through_hotkey(hwnd: HWND, hk: crate::config::Hotkey) -> bool {
    register_hotkey_id(hwnd, HOTKEY_CLICK_THROUGH_ID, hk)
}

/// Включает или выключает режим Click-Through (`WS_EX_TRANSPARENT`),
/// чтобы клики мыши проходили сквозь островок прямо в игру.
pub fn set_click_through(hwnd: HWND, enabled: bool) {
    unsafe {
        let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        let new_ex = if enabled {
            ex_style | WS_EX_TRANSPARENT.0 | WS_EX_LAYERED.0
        } else {
            ex_style & !WS_EX_TRANSPARENT.0
        };
        if new_ex != ex_style {
            let _ = SetWindowLongPtrW(hwnd, GWL_EXSTYLE, new_ex as isize);
            let _ = SetWindowPos(
                hwnd,
                None,
                0,
                0,
                0,
                0,
                SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }
}

fn register_hotkey_id(hwnd: HWND, id: i32, hk: crate::config::Hotkey) -> bool {
    let mut mods = MOD_NOREPEAT;
    if hk.ctrl {
        mods |= MOD_CONTROL;
    }
    if hk.alt {
        mods |= MOD_ALT;
    }
    if hk.shift {
        mods |= MOD_SHIFT;
    }
    unsafe {
        let _ = UnregisterHotKey(hwnd, id);
        RegisterHotKey(hwnd, id, mods, hk.vk).is_ok()
    }
}

/// Принудительно пересчитывает неклиентскую область и перерисовывает кадр окна.
pub fn force_frame_redraw(hwnd: HWND) {
    unsafe {
        let _ = RedrawWindow(
            hwnd,
            None,
            None,
            RDW_FRAME | RDW_INVALIDATE | RDW_UPDATENOW,
        );
    }
}

/// Показывает окно без захвата фокуса у игр и полноэкранных приложений.
pub fn show_window_no_activate(hwnd: HWND) {
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    }
    remove_from_taskbar(hwnd);
}

use crate::config::DockEdge;

/// Проверяет, находится ли курсор в узкой зоне (по умолчанию 3 px) у заданного края экрана
/// на указанном мониторе (`Top`, `Bottom`, `Left`, `Right`). Игнорируется при зажатой ЛКМ.
pub fn is_cursor_in_dock_edge(
    mon: &MonitorBounds,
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

/// Создаёт тонкую некликабельную (click-through) полосочку-индикатор на краю экрана,
/// чтобы пользователь всегда видел, где находится островок (особенно после установки или при автоскрытии).
pub fn create_indicator_window() -> Option<HWND> {
    unsafe {
        let hinst: HINSTANCE = GetModuleHandleW(None).ok()?.into();
        let class_name = w!("WinIslandEdgeIndicator");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(indicator_wnd_proc),
            hInstance: hinst,
            hbrBackground: CreateSolidBrush(COLORREF(0x00A5_E56C)), // #6ce5a5 (BGR)
            lpszClassName: class_name,
            ..Default::default()
        };
        let _ = RegisterClassW(&wc);

        let ex_style = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        let hwnd = CreateWindowExW(
            ex_style,
            class_name,
            PCWSTR::null(),
            WS_POPUP,
            0,
            0,
            84,
            4,
            None,
            None,
            hinst,
            None,
        )
        .ok()?;

        let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 175, LWA_ALPHA);
        Some(hwnd)
    }
}

unsafe extern "system" fn indicator_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

/// Показывает и позиционирует полосочку-индикатор ровно на том краю и мониторе,
/// где сейчас находится островок.
pub fn show_indicator_bar(
    ind_hwnd: HWND,
    mon: &MonitorBounds,
    edge: DockEdge,
    center_along_logical: Option<f32>,
    scale_factor: f32,
    bright: bool,
) {
    let scale = scale_factor.max(1.0);
    let len_px = ((if bright { 120.0 } else { 78.0 }) * scale).round() as i32;
    let thick_px = ((if bright { 5.0 } else { 3.5 }) * scale).round().max(3.0) as i32;
    let edge_gap = (2.0 * scale).round() as i32;

    let (x, y, w, h) = match edge {
        DockEdge::Top | DockEdge::Bottom => {
            let cx = match center_along_logical {
                Some(c) => mon.left + (c * scale).round() as i32,
                None => mon.left + (mon.right - mon.left) / 2,
            };
            let yy = if edge == DockEdge::Top {
                mon.top + edge_gap
            } else {
                mon.bottom - thick_px - edge_gap
            };
            (cx - len_px / 2, yy, len_px, thick_px)
        }
        DockEdge::Left | DockEdge::Right => {
            let cy = match center_along_logical {
                Some(c) => mon.top + (c * scale).round() as i32,
                None => mon.top + (mon.bottom - mon.top) / 2,
            };
            let xx = if edge == DockEdge::Left {
                mon.left + edge_gap
            } else {
                mon.right - thick_px - edge_gap
            };
            (xx, cy - len_px / 2, thick_px, len_px)
        }
    };

    let alpha: u8 = if bright { 235 } else { 155 };
    unsafe {
        let _ = SetLayeredWindowAttributes(ind_hwnd, COLORREF(0), alpha, LWA_ALPHA);
        let _ = SetWindowPos(
            ind_hwnd,
            HWND_TOPMOST,
            x,
            y,
            w,
            h,
            SWP_NOACTIVATE | SWP_NOOWNERZORDER,
        );
        let diam = thick_px.max(2);
        let rgn = CreateRoundRectRgn(0, 0, w + 1, h + 1, diam, diam);
        if !rgn.is_invalid() && SetWindowRgn(ind_hwnd, rgn, true) == 0 {
            let _ = DeleteObject(rgn);
        }
        let _ = ShowWindow(ind_hwnd, SW_SHOWNOACTIVATE);
    }
}

pub fn hide_indicator_bar(ind_hwnd: HWND) {
    unsafe {
        let _ = ShowWindow(ind_hwnd, SW_HIDE);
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
        WM_NCCALCSIZE => {
            if wparam.0 != 0 {
                return LRESULT(0);
            }
            DefSubclassProc(hwnd, umsg, wparam, lparam)
        }
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_HOTKEY => {
            if wparam.0 as i32 == HOTKEY_TOGGLE_ID {
                if let Some(cb) = HOTKEY_CALLBACK.get() {
                    cb();
                }
                return LRESULT(0);
            }
            if wparam.0 as i32 == HOTKEY_MIC_MUTE_ID {
                if let Some(cb) = MIC_HOTKEY_CALLBACK.get() {
                    cb();
                }
                return LRESULT(0);
            }
            if wparam.0 as i32 == HOTKEY_CLICK_THROUGH_ID {
                if let Some(cb) = CLICK_THROUGH_CALLBACK.get() {
                    cb();
                }
                return LRESULT(0);
            }
            DefSubclassProc(hwnd, umsg, wparam, lparam)
        }
        WM_NCDESTROY => {
            let _ = UnregisterHotKey(hwnd, HOTKEY_TOGGLE_ID);
            let _ = UnregisterHotKey(hwnd, HOTKEY_MIC_MUTE_ID);
            let _ = UnregisterHotKey(hwnd, HOTKEY_CLICK_THROUGH_ID);
            let _ = RemoveWindowSubclass(hwnd, Some(no_activate_subclass), NO_ACTIVATE_SUBCLASS_ID);
            DefSubclassProc(hwnd, umsg, wparam, lparam)
        }
        _ => DefSubclassProc(hwnd, umsg, wparam, lparam),
    }
}
