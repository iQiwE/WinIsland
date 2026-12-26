#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::env;
use std::ffi::OsStr;
use std::fs;
use std::io::Read;
use std::iter::once;
use std::mem::size_of;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use flate2::read::ZlibDecoder;
use windows::core::{w, Interface, PCWSTR};
use windows::Win32::Foundation::{
    BOOL, COLORREF, ERROR_SUCCESS, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM,
};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE,
    DWMWCP_ROUND, DWM_WINDOW_CORNER_PREFERENCE,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW, CreatePen,
    CreateSolidBrush, DeleteDC, DeleteObject, DrawTextW, EndPaint, FillRect, GetStockObject,
    InvalidateRect, LineTo, MoveToEx, RoundRect, SelectObject, SetBkMode, SetTextColor,
    CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_GUI_FONT, DEFAULT_PITCH,
    DT_CENTER, DT_LEFT, DT_SINGLELINE, DT_VCENTER, FF_SWISS, FW_BOLD, FW_NORMAL, FW_SEMIBOLD,
    HBRUSH, HFONT, OUT_DEFAULT_PRECIS, PAINTSTRUCT, PS_SOLID, SRCCOPY, TRANSPARENT,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IPersistFile,
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteTreeW, RegDeleteValueW, RegOpenKeyExW, RegSetValueExW,
    HKEY, HKEY_CURRENT_USER, KEY_WRITE, REG_DWORD, REG_OPTION_NON_VOLATILE, REG_SZ,
};
use windows::Win32::UI::Shell::{
    FileOpenDialog, IFileOpenDialog, IShellItem, IShellLinkW, SHCreateItemFromParsingName,
    ShellLink, FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, SIGDN_FILESYSPATH,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AdjustWindowRectEx, CreateWindowExW, DefWindowProcW, DispatchMessageW, DrawIconEx,
    GetClientRect, GetMessageW, GetSystemMetrics, GetWindowTextLengthW, GetWindowTextW,
    LoadCursorW, LoadIconW, LoadImageW, MessageBoxW, PostQuitMessage, RegisterClassW,
    SendMessageW, SetWindowTextW, ShowWindow, TranslateMessage, CS_HREDRAW, CS_VREDRAW,
    CW_USEDEFAULT, DI_NORMAL, ES_AUTOHSCROLL, HICON, HMENU, IDC_ARROW, IMAGE_ICON, LR_SHARED,
    MB_ICONERROR, MB_OK, MSG, SM_CXSCREEN,
    SM_CYSCREEN, SW_HIDE, SW_SHOW, WINDOW_EX_STYLE, WINDOW_STYLE, WM_CLOSE, WM_COMMAND, WM_CREATE,
    WM_CTLCOLOREDIT, WM_DESTROY, WM_ERASEBKGND, WM_LBUTTONDOWN, WM_MOUSEMOVE, WM_PAINT,
    WM_SETFONT, WNDCLASSW, WS_CAPTION, WS_CHILD, WS_MINIMIZEBOX, WS_SYSMENU, WS_TABSTOP,
    WS_VISIBLE,
};

const APP_NAME: &str = "WinIsland";
const APP_VERSION: &str = "0.1.3";
const APP_PUBLISHER: &str = "WinIsland";
const APP_EXE_NAME: &str = "win-island.exe";
const UNINSTALL_EXE_NAME: &str = "uninstall.exe";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const RUN_KEY_PATH: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const UNINSTALL_KEY_PATH: PCWSTR =
    w!("Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\WinIsland");

const PAYLOAD_ZLIB: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/win-island.exe.zlib"));

const CLIENT_W: i32 = 544;
const CLIENT_H: i32 = 420;
const IDC_PATH_EDIT: usize = 101;

// Цвета (формат Win32 COLORREF: 0x00BB_GGRR)
const fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    COLORREF(((b as u32) << 16) | ((g as u32) << 8) | (r as u32))
}

const COL_BG: COLORREF = rgb(0x11, 0x13, 0x1A);
const COL_HEADER: COLORREF = rgb(0x17, 0x1B, 0x28);
const COL_CARD: COLORREF = rgb(0x1A, 0x1F, 0x2C);
const COL_CARD_BORDER: COLORREF = rgb(0x2B, 0x32, 0x45);
const COL_INPUT_BG: COLORREF = rgb(0x12, 0x15, 0x1E);
const COL_INPUT_BORDER: COLORREF = rgb(0x34, 0x3C, 0x52);
const COL_TEXT: COLORREF = rgb(0xF3, 0xF5, 0xFA);
const COL_TEXT_MUTED: COLORREF = rgb(0x95, 0x9E, 0xB3);
const COL_TEXT_DIM: COLORREF = rgb(0x6D, 0x76, 0x8C);
const COL_ACCENT: COLORREF = rgb(0x6C, 0xE5, 0xA5);
const COL_ACCENT_HOVER: COLORREF = rgb(0x82, 0xED, 0xB4);
const COL_ACCENT_TEXT: COLORREF = rgb(0x0D, 0x14, 0x12);
const COL_DANGER: COLORREF = rgb(0xEE, 0x64, 0x64);
const COL_DANGER_HOVER: COLORREF = rgb(0xF6, 0x7A, 0x7A);
const COL_DANGER_TEXT: COLORREF = rgb(0x16, 0x0B, 0x0B);
const COL_BTN_DARK: COLORREF = rgb(0x25, 0x2B, 0x3B);
const COL_BTN_DARK_HOVER: COLORREF = rgb(0x30, 0x38, 0x4C);
const COL_ROW_HOVER: COLORREF = rgb(0x22, 0x28, 0x38);
const COL_BLUE: COLORREF = rgb(0x79, 0xB8, 0xFF);
const COL_DIVIDER: COLORREF = rgb(0x24, 0x2A, 0x3A);

#[derive(Clone, Copy, PartialEq, Eq)]
enum HoverTarget {
    None,
    Browse,
    Install,
    Cancel,
    Chk(usize),
    LangEn,
    LangRu,
}

#[derive(Clone)]
struct UiState {
    uninstall_mode: bool,
    remove_config: bool,
    pending_delete_dir: Option<PathBuf>,
    install_dir_display: String,
    chk: [bool; 4], // start_menu, desktop, autostart, launch_after
    lang_ru: bool,  // false = English (default), true = Russian
    hover: HoverTarget,
    finished: bool,
    installed_path: String,
    h_edit: HWND,
    h_edit_brush: HBRUSH,
    h_icon: HICON,
    f_title: HFONT,
    f_sub: HFONT,
    f_label: HFONT,
    f_body: HFONT,
    f_btn: HFONT,
    f_badge: HFONT,
    f_small: HFONT,
}

static mut UI: Option<UiState> = None;
static mut START_UNINSTALL_MODE: bool = false;

fn rect_lang_en() -> RECT {
    RECT { left: 454, top: 24, right: 486, bottom: 46 }
}
fn rect_lang_ru() -> RECT {
    RECT { left: 488, top: 24, right: 520, bottom: 46 }
}
fn rect_browse() -> RECT {
    RECT { left: 416, top: 150, right: 504, bottom: 182 }
}
fn rect_chk(idx: usize) -> RECT {
    let y = 236 + (idx as i32) * 28;
    RECT { left: 32, top: y, right: 512, bottom: y + 26 }
}
fn rect_install() -> RECT {
    RECT { left: 378, top: 368, right: 520, bottom: 404 }
}
fn rect_cancel() -> RECT {
    RECT { left: 280, top: 368, right: 368, bottom: 404 }
}

fn pt_in(r: &RECT, x: i32, y: i32) -> bool {
    x >= r.left && x <= r.right && y >= r.top && y <= r.bottom
}

const CHK_LABELS_EN: [&str; 4] = [
    "Create Start Menu shortcut",
    "Create Desktop shortcut",
    "Start with Windows",
    "Launch immediately (shows edge indicator bar)",
];

const CHK_LABELS_RU: [&str; 4] = [
    "Создать ярлык в меню «Пуск»",
    "Создать ярлык на рабочем столе",
    "Запускать вместе с Windows",
    "Запустить сразу (покажет полоску-индикатор)",
];

#[derive(Debug, Clone)]
struct InstallOptions {
    dir: PathBuf,
    start_menu: bool,
    desktop: bool,
    autostart: Option<bool>,
    lang: Option<&'static str>,
    launch_after: bool,
}

fn default_install_dir() -> PathBuf {
    if let Ok(local) = env::var("LOCALAPPDATA") {
        PathBuf::from(local).join("Programs").join("WinIsland")
    } else if let Ok(profile) = env::var("USERPROFILE") {
        PathBuf::from(profile).join("WinIsland")
    } else {
        PathBuf::from("C:\\WinIsland")
    }
}

fn start_menu_shortcut_path() -> Option<PathBuf> {
    let appdata = env::var("APPDATA").ok()?;
    Some(
        PathBuf::from(appdata)
            .join("Microsoft")
            .join("Windows")
            .join("Start Menu")
            .join("Programs")
            .join("WinIsland.lnk"),
    )
}

fn desktop_shortcut_path() -> Option<PathBuf> {
    let profile = env::var("USERPROFILE").ok()?;
    Some(PathBuf::from(profile).join("Desktop").join("WinIsland.lnk"))
}

fn config_dir_path() -> Option<PathBuf> {
    let appdata = env::var("APPDATA").ok()?;
    Some(PathBuf::from(appdata).join("WinIsland"))
}

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(once(0)).collect()
}

fn to_wide_bytes(s: &str) -> Vec<u8> {
    to_wide(s).into_iter().flat_map(u16::to_le_bytes).collect()
}

fn stop_running_app() {
    let _ = Command::new("taskkill")
        .args(["/F", "/IM", APP_EXE_NAME])
        .creation_flags(CREATE_NO_WINDOW)
        .status();
}

fn create_shortcut(lnk_path: &Path, target_exe: &Path, work_dir: &Path, desc: &str) -> Result<(), String> {
    if let Some(parent) = lnk_path.parent() {
        let _ = fs::create_dir_all(parent);
    }

    unsafe {
        let com_ok = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let res = (|| -> windows::core::Result<()> {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            let target_w = to_wide(&target_exe.to_string_lossy());
            let dir_w = to_wide(&work_dir.to_string_lossy());
            let desc_w = to_wide(desc);
            link.SetPath(PCWSTR(target_w.as_ptr()))?;
            link.SetWorkingDirectory(PCWSTR(dir_w.as_ptr()))?;
            link.SetDescription(PCWSTR(desc_w.as_ptr()))?;

            let persist: IPersistFile = link.cast()?;
            let lnk_w = to_wide(&lnk_path.to_string_lossy());
            persist.Save(PCWSTR(lnk_w.as_ptr()), true)?;
            Ok(())
        })();
        if com_ok {
            CoUninitialize();
        }
        res.map_err(|e| e.to_string())
    }
}

fn set_autostart(enable: bool, exe_path: &Path) {
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, RUN_KEY_PATH, 0, KEY_WRITE, &mut hkey) != ERROR_SUCCESS
        {
            return;
        }
        if enable {
            let quoted = format!("\"{}\"", exe_path.display());
            let bytes = to_wide_bytes(&quoted);
            let _ = RegSetValueExW(hkey, w!("WinIsland"), 0, REG_SZ, Some(&bytes));
        } else {
            let _ = RegDeleteValueW(hkey, w!("WinIsland"));
        }
        let _ = RegCloseKey(hkey);
    }
}

fn register_uninstaller(install_dir: &Path, exe_path: &Path, uninstall_exe: &Path, size_kb: u32) {
    unsafe {
        let mut hkey = HKEY::default();
        let mut disp = windows::Win32::System::Registry::REG_CREATE_KEY_DISPOSITION::default();
        if RegCreateKeyExW(
            HKEY_CURRENT_USER,
            UNINSTALL_KEY_PATH,
            0,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut hkey,
            Some(&mut disp),
        ) != ERROR_SUCCESS
        {
            return;
        }

        let set_sz = |name: PCWSTR, value: &str| {
            let bytes = to_wide_bytes(value);
            let _ = RegSetValueExW(hkey, name, 0, REG_SZ, Some(&bytes));
        };

        set_sz(w!("DisplayName"), APP_NAME);
        set_sz(w!("DisplayVersion"), APP_VERSION);
        set_sz(w!("Publisher"), APP_PUBLISHER);
        set_sz(w!("InstallLocation"), &install_dir.to_string_lossy());
        set_sz(w!("DisplayIcon"), &exe_path.to_string_lossy());
        set_sz(
            w!("UninstallString"),
            &format!("\"{}\" --uninstall", uninstall_exe.display()),
        );

        let no_modify: u32 = 1;
        let _ = RegSetValueExW(hkey, w!("NoModify"), 0, REG_DWORD, Some(&no_modify.to_le_bytes()));
        let _ = RegSetValueExW(hkey, w!("NoRepair"), 0, REG_DWORD, Some(&no_modify.to_le_bytes()));
        let _ = RegSetValueExW(
            hkey,
            w!("EstimatedSize"),
            0,
            REG_DWORD,
            Some(&size_kb.to_le_bytes()),
        );

        let _ = RegCloseKey(hkey);
    }
}

fn save_language_pref(lang: &str) {
    let Some(cfg_dir) = config_dir_path() else {
        return;
    };
    let _ = fs::create_dir_all(&cfg_dir);
    let cfg_path = cfg_dir.join("config.ini");
    let existing = fs::read_to_string(&cfg_path).unwrap_or_default();
    let mut found = false;
    let mut out = String::new();
    for line in existing.lines() {
        if line.trim_start().starts_with("lang=") {
            out.push_str(&format!("lang={lang}\n"));
            found = true;
        } else {
            out.push_str(line);
            out.push('\n');
        }
    }
    if !found {
        out.push_str(&format!("lang={lang}\n"));
    }
    let _ = fs::write(cfg_path, out);
}

fn perform_install(opts: &InstallOptions) -> Result<PathBuf, String> {
    stop_running_app();
    fs::create_dir_all(&opts.dir).map_err(|e| format!("Не удалось создать папку: {e}"))?;

    let mut decoder = ZlibDecoder::new(PAYLOAD_ZLIB);
    let mut exe_bytes = Vec::new();
    decoder
        .read_to_end(&mut exe_bytes)
        .map_err(|e| format!("Ошибка распаковки: {e}"))?;

    let target_exe = opts.dir.join(APP_EXE_NAME);
    fs::write(&target_exe, &exe_bytes).map_err(|e| format!("Не удалось записать файл: {e}"))?;

    let current_exe = env::current_exe().map_err(|e| e.to_string())?;
    let uninstall_exe = opts.dir.join(UNINSTALL_EXE_NAME);
    if current_exe != uninstall_exe {
        let _ = fs::copy(&current_exe, &uninstall_exe);
    }

    if opts.start_menu {
        if let Some(lnk) = start_menu_shortcut_path() {
            let _ = create_shortcut(&lnk, &target_exe, &opts.dir, "WinIsland — Dynamic Island");
        }
    }
    if opts.desktop {
        if let Some(lnk) = desktop_shortcut_path() {
            let _ = create_shortcut(&lnk, &target_exe, &opts.dir, "WinIsland — Dynamic Island");
        }
    }

    if let Some(enable) = opts.autostart {
        set_autostart(enable, &target_exe);
    }
    if let Some(lang) = opts.lang {
        save_language_pref(lang);
    }
    register_uninstaller(
        &opts.dir,
        &target_exe,
        &uninstall_exe,
        (exe_bytes.len() / 1024) as u32,
    );

    if opts.launch_after {
        // Передаём --installed, чтобы островок сразу показался с яркой полосочкой-индикатором.
        let _ = Command::new(&target_exe)
            .arg("--installed")
            .current_dir(&opts.dir)
            .spawn();
    }

    Ok(target_exe)
}

fn show_msg(
    parent: HWND,
    title: &str,
    text: &str,
    flags: windows::Win32::UI::WindowsAndMessaging::MESSAGEBOX_STYLE,
) -> i32 {
    let t = to_wide(title);
    let m = to_wide(text);
    unsafe { MessageBoxW(parent, PCWSTR(m.as_ptr()), PCWSTR(t.as_ptr()), flags).0 }
}

fn read_saved_lang_ru() -> bool {
    let Some(cfg_dir) = config_dir_path() else {
        return false;
    };
    let Ok(content) = fs::read_to_string(cfg_dir.join("config.ini")) else {
        return false;
    };
    content
        .lines()
        .find_map(|l| l.trim().strip_prefix("lang="))
        .is_some_and(|v| v.trim().eq_ignore_ascii_case("ru"))
}

fn current_install_dir() -> PathBuf {
    env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(default_install_dir)
}

fn perform_uninstall_steps(remove_config: bool) -> PathBuf {
    stop_running_app();
    set_autostart(false, Path::new(""));

    if let Some(lnk) = start_menu_shortcut_path() {
        let _ = fs::remove_file(lnk);
    }
    if let Some(lnk) = desktop_shortcut_path() {
        let _ = fs::remove_file(lnk);
    }

    unsafe {
        let _ = RegDeleteTreeW(HKEY_CURRENT_USER, UNINSTALL_KEY_PATH);
    }

    if remove_config {
        if let Some(cfg_dir) = config_dir_path() {
            let _ = fs::remove_dir_all(cfg_dir);
        }
    }

    let install_dir = current_install_dir();
    let _ = fs::remove_file(install_dir.join(APP_EXE_NAME));
    install_dir
}

/// Запускает отложенное удаление `uninstall.exe` и папки установки через временный `.bat` в `%TEMP%`
/// строго ПОСЛЕ закрытия окна (без проблем с экранированием кавычек в `cmd /C`).
fn schedule_self_delete(install_dir: &Path) {
    let temp_dir = env::temp_dir();
    let bat_path = temp_dir.join("winisland-cleanup.bat");
    let dir_s = install_dir.to_string_lossy();
    let exe_s = install_dir.join(UNINSTALL_EXE_NAME).to_string_lossy().to_string();

    let bat = format!(
        "@echo off\r\n\
         chcp 65001 >nul\r\n\
         for /L %%i in (1,1,15) do (\r\n\
             del /f /q \"{exe_s}\" >nul 2>&1\r\n\
             rmdir /s /q \"{dir_s}\" >nul 2>&1\r\n\
             if not exist \"{dir_s}\" goto done\r\n\
             ping 127.0.0.1 -n 2 >nul\r\n\
         )\r\n\
         :done\r\n\
         del /f /q \"%~f0\" >nul 2>&1\r\n"
    );

    if fs::write(&bat_path, bat).is_ok() {
        let _ = Command::new("cmd")
            .args(["/C", &bat_path.to_string_lossy()])
            .current_dir(&temp_dir)
            .creation_flags(CREATE_NO_WINDOW)
            .spawn();
    }
}

unsafe fn get_window_string(hwnd: HWND) -> String {
    let len = GetWindowTextLengthW(hwnd);
    if len <= 0 {
        return String::new();
    }
    let mut buf = vec![0u16; len as usize + 1];
    let copied = GetWindowTextW(hwnd, &mut buf);
    String::from_utf16_lossy(&buf[..copied.max(0) as usize])
}

fn pick_install_folder(owner: HWND, current: &str) -> Option<PathBuf> {
    unsafe {
        let com_ok = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let result = (|| -> Option<PathBuf> {
            let dialog: IFileOpenDialog =
                CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
            let mut opts = dialog.GetOptions().ok()?;
            opts |= FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM;
            dialog.SetOptions(opts).ok()?;
            dialog.SetTitle(w!("Выберите папку для установки WinIsland")).ok()?;

            let cur_path = PathBuf::from(current.trim());
            let initial = if cur_path.exists() {
                Some(cur_path)
            } else {
                cur_path.parent().filter(|p| p.exists()).map(|p| p.to_path_buf())
            };
            if let Some(init) = initial {
                let init_w = to_wide(&init.to_string_lossy());
                if let Ok(item) = SHCreateItemFromParsingName::<_, _, IShellItem>(
                    PCWSTR(init_w.as_ptr()),
                    None,
                ) {
                    let _ = dialog.SetFolder(&item);
                }
            }

            if dialog.Show(owner).is_err() {
                return None;
            }
            let item = dialog.GetResult().ok()?;
            let pwstr = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
            let picked = pwstr.to_string().ok();
            CoTaskMemFree(Some(pwstr.0 as *const _));

            let mut path = PathBuf::from(picked?);
            let ends_with_name = path
                .file_name()
                .is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(APP_NAME));
            if !ends_with_name {
                path.push(APP_NAME);
            }
            Some(path)
        })();
        if com_ok {
            CoUninitialize();
        }
        result
    }
}

unsafe fn make_font(size: i32, weight: i32) -> HFONT {
    let name = to_wide("Segoe UI");
    let f = CreateFontW(
        -size,
        0,
        0,
        0,
        weight,
        0,
        0,
        0,
        DEFAULT_CHARSET.0 as u32,
        OUT_DEFAULT_PRECIS.0 as u32,
        CLIP_DEFAULT_PRECIS.0 as u32,
        CLEARTYPE_QUALITY.0 as u32,
        (DEFAULT_PITCH.0 | FF_SWISS.0) as u32,
        PCWSTR(name.as_ptr()),
    );
    if f.0.is_null() {
        HFONT(GetStockObject(DEFAULT_GUI_FONT).0)
    } else {
        f
    }
}

unsafe fn fill_round_rect(
    hdc: windows::Win32::Graphics::Gdi::HDC,
    r: RECT,
    radius: i32,
    fill: COLORREF,
    border: Option<COLORREF>,
) {
    let brush = CreateSolidBrush(fill);
    let pen = match border {
        Some(c) => CreatePen(PS_SOLID, 1, c),
        None => CreatePen(PS_SOLID, 1, fill),
    };
    let old_b = SelectObject(hdc, brush);
    let old_p = SelectObject(hdc, pen);
    let _ = RoundRect(hdc, r.left, r.top, r.right, r.bottom, radius * 2, radius * 2);
    SelectObject(hdc, old_b);
    SelectObject(hdc, old_p);
    let _ = DeleteObject(brush);
    let _ = DeleteObject(pen);
}

unsafe fn draw_text_line(
    hdc: windows::Win32::Graphics::Gdi::HDC,
    font: HFONT,
    color: COLORREF,
    text: &str,
    mut r: RECT,
    flags: windows::Win32::Graphics::Gdi::DRAW_TEXT_FORMAT,
) {
    let old_f = SelectObject(hdc, font);
    SetTextColor(hdc, color);
    SetBkMode(hdc, TRANSPARENT);
    let mut w = to_wide(text);
    w.pop(); // without NUL
    let _ = DrawTextW(hdc, &mut w, &mut r, flags);
    SelectObject(hdc, old_f);
}

unsafe fn paint_ui(hwnd: HWND, st: &UiState) {
    let mut ps = PAINTSTRUCT::default();
    let hdc_win = BeginPaint(hwnd, &mut ps);
    let mut rc = RECT::default();
    let _ = GetClientRect(hwnd, &mut rc);
    let w = rc.right - rc.left;
    let h = rc.bottom - rc.top;

    // Двойная буферизация для идеальной плавности без мерцания
    let hdc = CreateCompatibleDC(hdc_win);
    let bmp = CreateCompatibleBitmap(hdc_win, w, h);
    let old_bmp = SelectObject(hdc, bmp);

    // Основной фон
    let bg_brush = CreateSolidBrush(COL_BG);
    FillRect(hdc, &rc, bg_brush);
    let _ = DeleteObject(bg_brush);

    // Верхний hero-баннер
    let header_rc = RECT { left: 0, top: 0, right: w, bottom: 104 };
    let hdr_brush = CreateSolidBrush(COL_HEADER);
    FillRect(hdc, &header_rc, hdr_brush);
    let _ = DeleteObject(hdr_brush);

    // Тонкая акцентная линия под баннером (мятный + синий)
    let line_l = RECT { left: 0, top: 102, right: w / 2, bottom: 104 };
    let line_r = RECT { left: w / 2, top: 102, right: w, bottom: 104 };
    let bl = CreateSolidBrush(COL_ACCENT);
    let br = CreateSolidBrush(COL_BLUE);
    FillRect(hdc, &line_l, bl);
    FillRect(hdc, &line_r, br);
    let _ = DeleteObject(bl);
    let _ = DeleteObject(br);

    // Иконка приложения
    if !st.h_icon.0.is_null() {
        let _ = DrawIconEx(hdc, 28, 22, st.h_icon, 58, 58, 0, None, DI_NORMAL);
    }

    // Заголовок и бейдж версии
    draw_text_line(
        hdc,
        st.f_title,
        COL_TEXT,
        "WinIsland",
        RECT { left: 102, top: 20, right: 240, bottom: 54 },
        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
    );
    fill_round_rect(
        hdc,
        RECT { left: 222, top: 27, right: 278, bottom: 48 },
        10,
        rgb(0x1D, 0x35, 0x2C),
        Some(rgb(0x3B, 0x7A, 0x5C)),
    );
    draw_text_line(
        hdc,
        st.f_badge,
        COL_ACCENT,
        &format!("v{APP_VERSION}"),
        RECT { left: 222, top: 27, right: 278, bottom: 48 },
        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
    );
    draw_text_line(
        hdc,
        st.f_sub,
        COL_TEXT_MUTED,
        if st.lang_ru {
            "Нативный Dynamic Island для Windows 10/11 · без WebView"
        } else {
            "Native Dynamic Island for Windows 10/11 · no WebView"
        },
        RECT { left: 102, top: 54, right: 520, bottom: 78 },
        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
    );

    // Переключатель языка EN | RU в правом верхнем углу баннера
    fill_round_rect(
        hdc,
        RECT { left: 452, top: 22, right: 522, bottom: 48 },
        8,
        rgb(0x11, 0x14, 0x1F),
        Some(COL_CARD_BORDER),
    );
    let r_en = rect_lang_en();
    let r_ru = rect_lang_ru();
    if !st.lang_ru {
        fill_round_rect(hdc, r_en, 6, rgb(0x21, 0x3A, 0x30), Some(rgb(0x3B, 0x7A, 0x5C)));
    } else if st.hover == HoverTarget::LangEn {
        fill_round_rect(hdc, r_en, 6, COL_ROW_HOVER, None);
    }
    if st.lang_ru {
        fill_round_rect(hdc, r_ru, 6, rgb(0x21, 0x3A, 0x30), Some(rgb(0x3B, 0x7A, 0x5C)));
    } else if st.hover == HoverTarget::LangRu {
        fill_round_rect(hdc, r_ru, 6, COL_ROW_HOVER, None);
    }
    draw_text_line(
        hdc,
        st.f_badge,
        if !st.lang_ru { COL_ACCENT } else { COL_TEXT_MUTED },
        "EN",
        r_en,
        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
    );
    draw_text_line(
        hdc,
        st.f_badge,
        if st.lang_ru { COL_ACCENT } else { COL_TEXT_MUTED },
        "RU",
        r_ru,
        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
    );

    if st.finished {
        // Карточка успешной установки / удаления
        fill_round_rect(
            hdc,
            RECT { left: 24, top: 128, right: 520, bottom: 320 },
            14,
            COL_CARD,
            Some(COL_CARD_BORDER),
        );
        fill_round_rect(
            hdc,
            RECT { left: 244, top: 156, right: 300, bottom: 212 },
            28,
            rgb(0x1C, 0x3A, 0x2E),
            Some(COL_ACCENT),
        );
        let pen = CreatePen(PS_SOLID, 3, COL_ACCENT);
        let old_p = SelectObject(hdc, pen);
        let _ = MoveToEx(hdc, 260, 184, None);
        let _ = LineTo(hdc, 269, 193);
        let _ = LineTo(hdc, 286, 174);
        SelectObject(hdc, old_p);
        let _ = DeleteObject(pen);

        let done_title = if st.uninstall_mode {
            if st.lang_ru { "WinIsland удалён" } else { "WinIsland Removed" }
        } else if st.lang_ru {
            "Установка завершена"
        } else {
            "Installation Complete"
        };
        let done_sub = if st.uninstall_mode {
            if st.lang_ru {
                "Папка и ярлыки будут полностью очищены после закрытия окна."
            } else {
                "Remaining folder and uninstaller will be removed on close."
            }
        } else {
            st.installed_path.as_str()
        };

        draw_text_line(
            hdc,
            st.f_title,
            COL_TEXT,
            done_title,
            RECT { left: 40, top: 226, right: 504, bottom: 258 },
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
        draw_text_line(
            hdc,
            st.f_body,
            COL_TEXT_MUTED,
            done_sub,
            RECT { left: 38, top: 266, right: 506, bottom: 292 },
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );

        let r_done = rect_install();
        fill_round_rect(
            hdc,
            r_done,
            10,
            if st.hover == HoverTarget::Install { COL_ACCENT_HOVER } else { COL_ACCENT },
            None,
        );
        draw_text_line(
            hdc,
            st.f_btn,
            COL_ACCENT_TEXT,
            if st.lang_ru { "Готово" } else { "Done" },
            r_done,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
    } else if st.uninstall_mode {
        // Единое окно удаления в стиле WinIsland
        fill_round_rect(
            hdc,
            RECT { left: 24, top: 126, right: 520, bottom: 320 },
            14,
            COL_CARD,
            Some(COL_CARD_BORDER),
        );
        draw_text_line(
            hdc,
            st.f_label,
            COL_DANGER,
            if st.lang_ru { "УДАЛЕНИЕ ПРИЛОЖЕНИЯ" } else { "UNINSTALL APPLICATION" },
            RECT { left: 42, top: 146, right: 420, bottom: 164 },
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );
        draw_text_line(
            hdc,
            st.f_title,
            COL_TEXT,
            if st.lang_ru { "Удалить WinIsland?" } else { "Remove WinIsland?" },
            RECT { left: 42, top: 170, right: 500, bottom: 204 },
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );
        draw_text_line(
            hdc,
            st.f_body,
            COL_TEXT_MUTED,
            &st.install_dir_display,
            RECT { left: 42, top: 208, right: 500, bottom: 230 },
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );

        let rr = rect_chk(0);
        let chk_rc = RECT { left: 36, top: 254, right: 508, bottom: 282 };
        if st.hover == HoverTarget::Chk(0) {
            fill_round_rect(hdc, chk_rc, 7, COL_ROW_HOVER, None);
        }
        let box_rc = RECT {
            left: chk_rc.left + 8,
            top: chk_rc.top + 5,
            right: chk_rc.left + 26,
            bottom: chk_rc.top + 23,
        };
        if st.remove_config {
            fill_round_rect(hdc, box_rc, 5, COL_ACCENT, None);
            let pen = CreatePen(PS_SOLID, 2, COL_ACCENT_TEXT);
            let old_p = SelectObject(hdc, pen);
            let _ = MoveToEx(hdc, box_rc.left + 4, box_rc.top + 9, None);
            let _ = LineTo(hdc, box_rc.left + 7, box_rc.top + 12);
            let _ = LineTo(hdc, box_rc.left + 14, box_rc.top + 5);
            SelectObject(hdc, old_p);
            let _ = DeleteObject(pen);
        } else {
            fill_round_rect(hdc, box_rc, 5, COL_INPUT_BG, Some(COL_INPUT_BORDER));
        }
        let _ = rr;
        draw_text_line(
            hdc,
            st.f_body,
            if st.remove_config { COL_TEXT } else { COL_TEXT_MUTED },
            if st.lang_ru {
                "Также удалить сохранённые настройки и позицию"
            } else {
                "Also remove saved settings and layout"
            },
            RECT { left: chk_rc.left + 36, top: chk_rc.top, right: chk_rc.right - 8, bottom: chk_rc.bottom },
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );

        let div = RECT { left: 0, top: 358, right: w, bottom: 359 };
        let bd = CreateSolidBrush(COL_DIVIDER);
        FillRect(hdc, &div, bd);
        let _ = DeleteObject(bd);

        draw_text_line(
            hdc,
            st.f_small,
            COL_TEXT_DIM,
            if st.lang_ru { "Очистит ярлыки, автозапуск и папку" } else { "Removes shortcuts, autostart & files" },
            RECT { left: 26, top: 368, right: 260, bottom: 404 },
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );

        let rc_cancel = rect_cancel();
        fill_round_rect(
            hdc,
            rc_cancel,
            9,
            if st.hover == HoverTarget::Cancel { COL_BTN_DARK_HOVER } else { COL_BTN_DARK },
            Some(COL_INPUT_BORDER),
        );
        draw_text_line(
            hdc,
            st.f_body,
            COL_TEXT,
            if st.lang_ru { "Отмена" } else { "Cancel" },
            rc_cancel,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );

        let rc_uninst = rect_install();
        fill_round_rect(
            hdc,
            rc_uninst,
            9,
            if st.hover == HoverTarget::Install { COL_DANGER_HOVER } else { COL_DANGER },
            None,
        );
        draw_text_line(
            hdc,
            st.f_btn,
            COL_DANGER_TEXT,
            if st.lang_ru { "Удалить" } else { "Uninstall" },
            rc_uninst,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
    } else {
        // Карточка 1: Папка установки
        fill_round_rect(
            hdc,
            RECT { left: 24, top: 118, right: 520, bottom: 196 },
            12,
            COL_CARD,
            Some(COL_CARD_BORDER),
        );
        draw_text_line(
            hdc,
            st.f_label,
            COL_TEXT_MUTED,
            if st.lang_ru { "ПАПКА УСТАНОВКИ" } else { "INSTALL LOCATION" },
            RECT { left: 40, top: 128, right: 320, bottom: 146 },
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );

        // Обводка вокруг поля пути
        fill_round_rect(
            hdc,
            RECT { left: 40, top: 150, right: 408, bottom: 182 },
            8,
            COL_INPUT_BG,
            Some(COL_INPUT_BORDER),
        );

        // Кнопка "Browse..." / "Обзор..."
        let rb = rect_browse();
        fill_round_rect(
            hdc,
            rb,
            8,
            if st.hover == HoverTarget::Browse { COL_BTN_DARK_HOVER } else { COL_BTN_DARK },
            Some(COL_INPUT_BORDER),
        );
        draw_text_line(
            hdc,
            st.f_body,
            COL_TEXT,
            if st.lang_ru { "Обзор..." } else { "Browse..." },
            rb,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );

        // Карточка 2: Параметры
        fill_round_rect(
            hdc,
            RECT { left: 24, top: 208, right: 520, bottom: 350 },
            12,
            COL_CARD,
            Some(COL_CARD_BORDER),
        );
        draw_text_line(
            hdc,
            st.f_label,
            COL_TEXT_MUTED,
            if st.lang_ru { "ПАРАМЕТРЫ" } else { "OPTIONS" },
            RECT { left: 40, top: 217, right: 320, bottom: 234 },
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );

        let labels = if st.lang_ru { &CHK_LABELS_RU } else { &CHK_LABELS_EN };
        for (i, label) in labels.iter().enumerate() {
            let rr = rect_chk(i);
            if st.hover == HoverTarget::Chk(i) {
                fill_round_rect(hdc, rr, 6, COL_ROW_HOVER, None);
            }
            let box_rc = RECT {
                left: rr.left + 8,
                top: rr.top + 4,
                right: rr.left + 26,
                bottom: rr.top + 22,
            };
            if st.chk[i] {
                fill_round_rect(hdc, box_rc, 5, COL_ACCENT, None);
                let pen = CreatePen(PS_SOLID, 2, COL_ACCENT_TEXT);
                let old_p = SelectObject(hdc, pen);
                let _ = MoveToEx(hdc, box_rc.left + 4, box_rc.top + 9, None);
                let _ = LineTo(hdc, box_rc.left + 7, box_rc.top + 12);
                let _ = LineTo(hdc, box_rc.left + 14, box_rc.top + 5);
                SelectObject(hdc, old_p);
                let _ = DeleteObject(pen);
            } else {
                fill_round_rect(hdc, box_rc, 5, COL_INPUT_BG, Some(COL_INPUT_BORDER));
            }
            draw_text_line(
                hdc,
                st.f_body,
                if st.chk[i] { COL_TEXT } else { COL_TEXT_MUTED },
                label,
                RECT {
                    left: rr.left + 36,
                    top: rr.top,
                    right: rr.right - 8,
                    bottom: rr.bottom,
                },
                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            );
        }

        // Разделитель и подвал
        let div = RECT { left: 0, top: 358, right: w, bottom: 359 };
        let bd = CreateSolidBrush(COL_DIVIDER);
        FillRect(hdc, &div, bd);
        let _ = DeleteObject(bd);

        draw_text_line(
            hdc,
            st.f_small,
            COL_TEXT_DIM,
            if st.lang_ru { "~8.0 МБ · 64-bit · MIT License" } else { "~8.0 MB · 64-bit · MIT License" },
            RECT { left: 26, top: 368, right: 260, bottom: 404 },
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );

        let rc_cancel = rect_cancel();
        fill_round_rect(
            hdc,
            rc_cancel,
            9,
            if st.hover == HoverTarget::Cancel { COL_BTN_DARK_HOVER } else { COL_BTN_DARK },
            Some(COL_INPUT_BORDER),
        );
        draw_text_line(
            hdc,
            st.f_body,
            COL_TEXT,
            if st.lang_ru { "Отмена" } else { "Cancel" },
            rc_cancel,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );

        let rc_inst = rect_install();
        fill_round_rect(
            hdc,
            rc_inst,
            9,
            if st.hover == HoverTarget::Install { COL_ACCENT_HOVER } else { COL_ACCENT },
            None,
        );
        draw_text_line(
            hdc,
            st.f_btn,
            COL_ACCENT_TEXT,
            if st.lang_ru { "Установить" } else { "Install" },
            rc_inst,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
    }

    let _ = BitBlt(hdc_win, 0, 0, w, h, hdc, 0, 0, SRCCOPY);
    SelectObject(hdc, old_bmp);
    let _ = DeleteObject(bmp);
    let _ = DeleteDC(hdc);
    let _ = EndPaint(hwnd, &ps);
}

fn hit_test(x: i32, y: i32, finished: bool, uninstall_mode: bool) -> HoverTarget {
    if pt_in(&rect_lang_en(), x, y) {
        return HoverTarget::LangEn;
    }
    if pt_in(&rect_lang_ru(), x, y) {
        return HoverTarget::LangRu;
    }
    if finished {
        return if pt_in(&rect_install(), x, y) {
            HoverTarget::Install
        } else {
            HoverTarget::None
        };
    }
    if uninstall_mode {
        if pt_in(&rect_install(), x, y) {
            return HoverTarget::Install;
        }
        if pt_in(&rect_cancel(), x, y) {
            return HoverTarget::Cancel;
        }
        if pt_in(&RECT { left: 36, top: 254, right: 508, bottom: 282 }, x, y) {
            return HoverTarget::Chk(0);
        }
        return HoverTarget::None;
    }
    if pt_in(&rect_browse(), x, y) {
        return HoverTarget::Browse;
    }
    if pt_in(&rect_install(), x, y) {
        return HoverTarget::Install;
    }
    if pt_in(&rect_cancel(), x, y) {
        return HoverTarget::Cancel;
    }
    for i in 0..4 {
        if pt_in(&rect_chk(i), x, y) {
            return HoverTarget::Chk(i);
        }
    }
    HoverTarget::None
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_CREATE => {
            let hinst: HINSTANCE = GetModuleHandleW(None).unwrap_or_default().into();
            let h_icon = LoadImageW(hinst, PCWSTR(1 as *const u16), IMAGE_ICON, 64, 64, LR_SHARED)
                .map(|h| HICON(h.0))
                .unwrap_or_default();
            let h_edit_brush = CreateSolidBrush(COL_INPUT_BG);
            let f_title = make_font(22, FW_BOLD.0 as i32);
            let f_sub = make_font(12, FW_NORMAL.0 as i32);
            let f_label = make_font(10, FW_SEMIBOLD.0 as i32);
            let f_body = make_font(13, FW_NORMAL.0 as i32);
            let f_btn = make_font(13, FW_SEMIBOLD.0 as i32);
            let f_badge = make_font(11, FW_SEMIBOLD.0 as i32);
            let f_small = make_font(11, FW_NORMAL.0 as i32);

            let def_dir = to_wide(&default_install_dir().to_string_lossy());
            let edit_style = if START_UNINSTALL_MODE {
                WINDOW_STYLE(WS_CHILD.0 | ES_AUTOHSCROLL as u32)
            } else {
                WINDOW_STYLE(WS_CHILD.0 | WS_VISIBLE.0 | WS_TABSTOP.0 | ES_AUTOHSCROLL as u32)
            };
            let h_edit = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("EDIT"),
                PCWSTR(def_dir.as_ptr()),
                edit_style,
                48,
                158,
                352,
                18,
                hwnd,
                HMENU(IDC_PATH_EDIT as *mut _),
                hinst,
                None,
            )
            .unwrap();
            SendMessageW(h_edit, WM_SETFONT, WPARAM(f_body.0 as usize), LPARAM(1));

            let lang_ru = if START_UNINSTALL_MODE { read_saved_lang_ru() } else { false };
            UI = Some(UiState {
                uninstall_mode: START_UNINSTALL_MODE,
                remove_config: false,
                pending_delete_dir: None,
                install_dir_display: current_install_dir().display().to_string(),
                chk: [true, true, false, true],
                lang_ru,
                hover: HoverTarget::None,
                finished: false,
                installed_path: String::new(),
                h_edit,
                h_edit_brush,
                h_icon,
                f_title,
                f_sub,
                f_label,
                f_body,
                f_btn,
                f_badge,
                f_small,
            });
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_CTLCOLOREDIT => {
            if let Some(ref st) = UI {
                let hdc = windows::Win32::Graphics::Gdi::HDC(wparam.0 as *mut _);
                SetTextColor(hdc, COL_TEXT);
                SetBkMode(hdc, TRANSPARENT);
                return LRESULT(st.h_edit_brush.0 as isize);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_MOUSEMOVE => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            if let Some(ref mut st) = UI {
                let next = hit_test(x, y, st.finished, st.uninstall_mode);
                if next != st.hover {
                    st.hover = next;
                    let _ = InvalidateRect(hwnd, None, false);
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let action = if let Some(ref mut st) = UI {
                let hit = hit_test(x, y, st.finished, st.uninstall_mode);
                match hit {
                    HoverTarget::Chk(idx) => {
                        if st.uninstall_mode {
                            st.remove_config = !st.remove_config;
                        } else {
                            st.chk[idx] = !st.chk[idx];
                        }
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                    HoverTarget::LangEn => {
                        st.lang_ru = false;
                        let title = if st.uninstall_mode { w!("Uninstall WinIsland") } else { w!("WinIsland Setup") };
                        let _ = SetWindowTextW(hwnd, title);
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                    HoverTarget::LangRu => {
                        st.lang_ru = true;
                        let title = if st.uninstall_mode { w!("Удаление WinIsland") } else { w!("Установка WinIsland") };
                        let _ = SetWindowTextW(hwnd, title);
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                    _ => {}
                }
                hit
            } else {
                HoverTarget::None
            };

            match action {
                HoverTarget::Cancel => PostQuitMessage(0),
                HoverTarget::Browse => {
                    if let Some(ref st) = UI {
                        let current = get_window_string(st.h_edit);
                        if let Some(chosen) = pick_install_folder(hwnd, &current) {
                            let w = to_wide(&chosen.to_string_lossy());
                            let _ = SetWindowTextW(st.h_edit, PCWSTR(w.as_ptr()));
                        }
                    }
                }
                HoverTarget::Install => {
                    let (finished, uninstall_mode, remove_cfg, opts) = if let Some(ref st) = UI {
                        if st.finished {
                            (true, st.uninstall_mode, st.remove_config, None)
                        } else if st.uninstall_mode {
                            (false, true, st.remove_config, None)
                        } else {
                            let dir_str = get_window_string(st.h_edit);
                            let dir = if dir_str.trim().is_empty() {
                                default_install_dir()
                            } else {
                                PathBuf::from(dir_str.trim())
                            };
                            (
                                false,
                                false,
                                false,
                                Some(InstallOptions {
                                    dir,
                                    start_menu: st.chk[0],
                                    desktop: st.chk[1],
                                    autostart: Some(st.chk[2]),
                                    lang: Some(if st.lang_ru { "ru" } else { "en" }),
                                    launch_after: st.chk[3],
                                }),
                            )
                        }
                    } else {
                        (true, false, false, None)
                    };

                    if finished {
                        if let Some(ref mut st) = UI {
                            if let Some(dir) = st.pending_delete_dir.take() {
                                schedule_self_delete(&dir);
                            }
                        }
                        PostQuitMessage(0);
                    } else if uninstall_mode {
                        let dir = perform_uninstall_steps(remove_cfg);
                        if let Some(ref mut st) = UI {
                            st.finished = true;
                            st.pending_delete_dir = Some(dir);
                            let _ = InvalidateRect(hwnd, None, false);
                        }
                    } else if let Some(opts) = opts {
                        match perform_install(&opts) {
                            Ok(exe) => {
                                if opts.launch_after {
                                    PostQuitMessage(0);
                                } else if let Some(ref mut st) = UI {
                                    st.finished = true;
                                    st.installed_path = exe.display().to_string();
                                    let _ = ShowWindow(st.h_edit, SW_HIDE);
                                    let _ = InvalidateRect(hwnd, None, false);
                                }
                            }
                            Err(err) => {
                                show_msg(hwnd, "Install Error", &err, MB_OK | MB_ICONERROR);
                            }
                        }
                    }
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_PAINT => {
            if let Some(ref st) = UI {
                paint_ui(hwnd, st);
            }
            LRESULT(0)
        }
        WM_COMMAND => DefWindowProcW(hwnd, msg, wparam, lparam),
        WM_CLOSE | WM_DESTROY => {
            if let Some(ref mut st) = UI {
                if let Some(dir) = st.pending_delete_dir.take() {
                    schedule_self_delete(&dir);
                }
            }
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let silent = args.iter().any(|a| a.eq_ignore_ascii_case("--silent") || a.eq_ignore_ascii_case("/s"));
    let exe_is_uninstaller = env::current_exe()
        .ok()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()))
        .is_some_and(|n| n == UNINSTALL_EXE_NAME);
    let uninstall =
        exe_is_uninstaller || args.iter().any(|a| a.eq_ignore_ascii_case("--uninstall"));

    if uninstall && silent {
        let dir = perform_uninstall_steps(false);
        schedule_self_delete(&dir);
        return;
    }

    if uninstall {
        unsafe {
            START_UNINSTALL_MODE = true;
        }
    }

    if !uninstall && silent {
        let mut dir = default_install_dir();
        for a in &args {
            if let Some(rest) = a.strip_prefix("--dir=") {
                dir = PathBuf::from(rest.trim_matches('"'));
            }
        }
        let launch_after = args.iter().any(|a| a.eq_ignore_ascii_case("--launch"));
        let opts = InstallOptions {
            dir,
            start_menu: true,
            desktop: true,
            autostart: None, // при тихом обновлении не перезаписываем настройку автозапуска
            lang: None,
            launch_after,
        };
        let _ = perform_install(&opts);
        return;
    }

    unsafe {
        let hinst: HINSTANCE = GetModuleHandleW(None).unwrap_or_default().into();
        let class_name = w!("WinIslandSetupWnd");
        let wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wnd_proc),
            hInstance: hinst,
            hIcon: LoadIconW(hinst, PCWSTR(1 as *const u16)).unwrap_or_default(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hbrBackground: CreateSolidBrush(COL_BG),
            lpszClassName: class_name,
            ..Default::default()
        };
        RegisterClassW(&wc);

        let style = WINDOW_STYLE(WS_CAPTION.0 | WS_SYSMENU.0 | WS_MINIMIZEBOX.0 | WS_VISIBLE.0);
        let mut wr = RECT { left: 0, top: 0, right: CLIENT_W, bottom: CLIENT_H };
        let _ = AdjustWindowRectEx(&mut wr, style, false, WINDOW_EX_STYLE(0));
        let win_w = wr.right - wr.left;
        let win_h = wr.bottom - wr.top;
        let x = (GetSystemMetrics(SM_CXSCREEN) - win_w) / 2;
        let y = (GetSystemMetrics(SM_CYSCREEN) - win_h) / 2;

        let initial_title = if START_UNINSTALL_MODE {
            if read_saved_lang_ru() { w!("Удаление WinIsland") } else { w!("Uninstall WinIsland") }
        } else {
            w!("WinIsland Setup")
        };

        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class_name,
            initial_title,
            style,
            if x > 0 { x } else { CW_USEDEFAULT },
            if y > 0 { y } else { CW_USEDEFAULT },
            win_w,
            win_h,
            None,
            None,
            hinst,
            None,
        )
        .unwrap();

        let dark = BOOL::from(true);
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &dark as *const _ as *const _,
            size_of::<BOOL>() as u32,
        );
        let corner: DWM_WINDOW_CORNER_PREFERENCE = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &corner as *const _ as *const _,
            size_of::<DWM_WINDOW_CORNER_PREFERENCE>() as u32,
        );

        let _ = ShowWindow(hwnd, SW_SHOW);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}
