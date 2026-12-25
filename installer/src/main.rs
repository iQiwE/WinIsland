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
use windows::Win32::Foundation::{BOOL, COLORREF, ERROR_SUCCESS, HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE,
    DWMWCP_ROUND, DWM_WINDOW_CORNER_PREFERENCE,
};
use windows::Win32::Graphics::Gdi::{
    CreateFontW, CreateSolidBrush, GetStockObject, SetBkMode, SetTextColor, DEFAULT_CHARSET,
    DEFAULT_GUI_FONT, FW_NORMAL, FW_SEMIBOLD, HBRUSH, HFONT, OUT_DEFAULT_PRECIS, CLEARTYPE_QUALITY,
    CLIP_DEFAULT_PRECIS, DEFAULT_PITCH, FF_SWISS, TRANSPARENT,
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
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, GetSystemMetrics,
    GetWindowTextLengthW, GetWindowTextW, LoadCursorW, LoadIconW, MessageBoxW, PostQuitMessage,
    RegisterClassW, SendMessageW, SetWindowTextW, TranslateMessage, BM_GETCHECK, BM_SETCHECK,
    BS_AUTOCHECKBOX, BS_DEFPUSHBUTTON, BS_PUSHBUTTON, CS_HREDRAW, CS_VREDRAW, CW_USEDEFAULT,
    ES_AUTOHSCROLL, IDC_ARROW, MB_ICONERROR, MB_ICONINFORMATION, MB_ICONQUESTION, MB_OK, MB_YESNO,
    MSG, SM_CXSCREEN, SM_CYSCREEN, WM_CLOSE, WM_COMMAND, WM_CREATE, WM_CTLCOLORBTN,
    WM_CTLCOLOREDIT, WM_CTLCOLORSTATIC, WM_DESTROY, WM_SETFONT, WNDCLASSW, WS_BORDER, WS_CAPTION,
    WS_CHILD, WS_MINIMIZEBOX, WS_SYSMENU, WS_TABSTOP, WS_VISIBLE,
};

const APP_NAME: &str = "WinIsland";
const APP_VERSION: &str = "0.1.0";
const APP_PUBLISHER: &str = "WinIsland";
const APP_EXE_NAME: &str = "win-island.exe";
const UNINSTALL_EXE_NAME: &str = "uninstall.exe";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const RUN_KEY_PATH: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const UNINSTALL_KEY_PATH: PCWSTR =
    w!("Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\WinIsland");

const PAYLOAD_ZLIB: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/win-island.exe.zlib"));

const IDC_PATH_EDIT: usize = 101;
const IDC_CHK_STARTMENU: usize = 102;
const IDC_CHK_DESKTOP: usize = 103;
const IDC_CHK_AUTOSTART: usize = 104;
const IDC_CHK_LAUNCH: usize = 105;
const IDC_BTN_INSTALL: usize = 106;
const IDC_BTN_CANCEL: usize = 107;
const IDC_BTN_BROWSE: usize = 108;

const BST_CHECKED_VAL: usize = 1;

static mut H_PATH_EDIT: HWND = HWND(std::ptr::null_mut());
static mut H_CHK_STARTMENU: HWND = HWND(std::ptr::null_mut());
static mut H_CHK_DESKTOP: HWND = HWND(std::ptr::null_mut());
static mut H_CHK_AUTOSTART: HWND = HWND(std::ptr::null_mut());
static mut H_CHK_LAUNCH: HWND = HWND(std::ptr::null_mut());
static mut H_BG_BRUSH: HBRUSH = HBRUSH(std::ptr::null_mut());
static mut H_EDIT_BRUSH: HBRUSH = HBRUSH(std::ptr::null_mut());
static mut H_FONT_TITLE: HFONT = HFONT(std::ptr::null_mut());
static mut H_FONT_BODY: HFONT = HFONT(std::ptr::null_mut());

#[derive(Debug, Clone)]
struct InstallOptions {
    dir: PathBuf,
    start_menu: bool,
    desktop: bool,
    autostart: bool,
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
        let _ = RegSetValueExW(
            hkey,
            w!("NoModify"),
            0,
            REG_DWORD,
            Some(&no_modify.to_le_bytes()),
        );
        let _ = RegSetValueExW(
            hkey,
            w!("NoRepair"),
            0,
            REG_DWORD,
            Some(&no_modify.to_le_bytes()),
        );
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

fn perform_install(opts: &InstallOptions) -> Result<PathBuf, String> {
    stop_running_app();
    fs::create_dir_all(&opts.dir).map_err(|e| format!("Не удалось создать папку: {e}"))?;

    // Распаковываем встроенный win-island.exe
    let mut decoder = ZlibDecoder::new(PAYLOAD_ZLIB);
    let mut exe_bytes = Vec::new();
    decoder
        .read_to_end(&mut exe_bytes)
        .map_err(|e| format!("Ошибка распаковки: {e}"))?;

    let target_exe = opts.dir.join(APP_EXE_NAME);
    fs::write(&target_exe, &exe_bytes).map_err(|e| format!("Не удалось записать файл: {e}"))?;

    // Копируем сам установщик как деинсталлятор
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

    set_autostart(opts.autostart, &target_exe);
    register_uninstaller(
        &opts.dir,
        &target_exe,
        &uninstall_exe,
        (exe_bytes.len() / 1024) as u32,
    );

    if opts.launch_after {
        let _ = Command::new(&target_exe)
            .current_dir(&opts.dir)
            .spawn();
    }

    Ok(target_exe)
}

fn show_msg(parent: HWND, title: &str, text: &str, flags: windows::Win32::UI::WindowsAndMessaging::MESSAGEBOX_STYLE) -> i32 {
    let t = to_wide(title);
    let m = to_wide(text);
    unsafe { MessageBoxW(parent, PCWSTR(m.as_ptr()), PCWSTR(t.as_ptr()), flags).0 }
}

fn perform_uninstall(silent: bool) {
    if !silent {
        let ans = show_msg(
            HWND(std::ptr::null_mut()),
            "Удаление WinIsland",
            "Удалить WinIsland с этого компьютера?",
            MB_YESNO | MB_ICONQUESTION,
        );
        if ans != 6 {
            // IDYES = 6
            return;
        }
    }

    let remove_config = if !silent {
        show_msg(
            HWND(std::ptr::null_mut()),
            "Удаление WinIsland",
            "Удалить также сохранённые настройки позиции и размера?",
            MB_YESNO | MB_ICONQUESTION,
        ) == 6
    } else {
        false
    };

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

    let install_dir = env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(default_install_dir);

    let _ = fs::remove_file(install_dir.join(APP_EXE_NAME));

    // Отложенное удаление папки с самим uninstall.exe после выхода процесса
    let cmd_str = format!(
        "ping 127.0.0.1 -n 2 >nul & rmdir /s /q \"{}\"",
        install_dir.display()
    );
    let _ = Command::new("cmd")
        .args(["/C", &cmd_str])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();

    if !silent {
        show_msg(
            HWND(std::ptr::null_mut()),
            "Удаление WinIsland",
            "WinIsland успешно удалён.",
            MB_OK | MB_ICONINFORMATION,
        );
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

unsafe fn is_checked(hwnd: HWND) -> bool {
    SendMessageW(hwnd, BM_GETCHECK, WPARAM(0), LPARAM(0)).0 as usize == BST_CHECKED_VAL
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

unsafe fn set_font(hwnd: HWND, font: HFONT) {
    SendMessageW(hwnd, WM_SETFONT, WPARAM(font.0 as usize), LPARAM(1));
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_CREATE => {
            H_BG_BRUSH = CreateSolidBrush(COLORREF(0x001E_1816));
            H_EDIT_BRUSH = CreateSolidBrush(COLORREF(0x002B_2422));

            let font_name = to_wide("Segoe UI");
            H_FONT_TITLE = CreateFontW(
                -20, 0, 0, 0, FW_SEMIBOLD.0 as i32, 0, 0, 0,
                DEFAULT_CHARSET.0 as u32, OUT_DEFAULT_PRECIS.0 as u32,
                CLIP_DEFAULT_PRECIS.0 as u32, CLEARTYPE_QUALITY.0 as u32,
                (DEFAULT_PITCH.0 | FF_SWISS.0) as u32, PCWSTR(font_name.as_ptr()),
            );
            H_FONT_BODY = CreateFontW(
                -13, 0, 0, 0, FW_NORMAL.0 as i32, 0, 0, 0,
                DEFAULT_CHARSET.0 as u32, OUT_DEFAULT_PRECIS.0 as u32,
                CLIP_DEFAULT_PRECIS.0 as u32, CLEARTYPE_QUALITY.0 as u32,
                (DEFAULT_PITCH.0 | FF_SWISS.0) as u32, PCWSTR(font_name.as_ptr()),
            );
            if H_FONT_BODY.0.is_null() {
                H_FONT_BODY = HFONT(GetStockObject(DEFAULT_GUI_FONT).0);
            }

            let hinst = GetModuleHandleW(None).unwrap_or_default();

            let title = CreateWindowExW(
                Default::default(), w!("STATIC"),
                w!("Установка WinIsland v0.1.0"),
                WS_CHILD | WS_VISIBLE,
                24, 20, 456, 28, hwnd, None, hinst, None,
            ).unwrap();
            set_font(title, H_FONT_TITLE);

            let sub = CreateWindowExW(
                Default::default(), w!("STATIC"),
                w!("Нативный Dynamic Island для Windows (медиа и микшер громкости)"),
                WS_CHILD | WS_VISIBLE,
                24, 50, 456, 20, hwnd, None, hinst, None,
            ).unwrap();
            set_font(sub, H_FONT_BODY);

            let lbl = CreateWindowExW(
                Default::default(), w!("STATIC"),
                w!("Папка установки:"),
                WS_CHILD | WS_VISIBLE,
                24, 84, 200, 18, hwnd, None, hinst, None,
            ).unwrap();
            set_font(lbl, H_FONT_BODY);

            let def_dir = to_wide(&default_install_dir().to_string_lossy());
            H_PATH_EDIT = CreateWindowExW(
                Default::default(), w!("EDIT"),
                PCWSTR(def_dir.as_ptr()),
                WS_CHILD | WS_VISIBLE | WS_BORDER | WS_TABSTOP | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(ES_AUTOHSCROLL as u32),
                24, 106, 354, 26, hwnd,
                windows::Win32::UI::WindowsAndMessaging::HMENU(IDC_PATH_EDIT as *mut _),
                hinst, None,
            ).unwrap();
            set_font(H_PATH_EDIT, H_FONT_BODY);

            let btn_browse = CreateWindowExW(
                Default::default(), w!("BUTTON"), w!("Обзор..."),
                WS_CHILD | WS_VISIBLE | WS_TABSTOP | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(BS_PUSHBUTTON as u32),
                386, 105, 86, 28, hwnd,
                windows::Win32::UI::WindowsAndMessaging::HMENU(IDC_BTN_BROWSE as *mut _),
                hinst, None,
            ).unwrap();
            set_font(btn_browse, H_FONT_BODY);

            let make_chk = |text: PCWSTR, y: i32, id: usize, checked: bool| -> HWND {
                let h = CreateWindowExW(
                    Default::default(), w!("BUTTON"), text,
                    WS_CHILD | WS_VISIBLE | WS_TABSTOP | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(BS_AUTOCHECKBOX as u32),
                    24, y, 400, 22, hwnd,
                    windows::Win32::UI::WindowsAndMessaging::HMENU(id as *mut _),
                    hinst, None,
                ).unwrap();
                set_font(h, H_FONT_BODY);
                if checked {
                    SendMessageW(h, BM_SETCHECK, WPARAM(BST_CHECKED_VAL), LPARAM(0));
                }
                h
            };

            H_CHK_STARTMENU = make_chk(w!("Создать ярлык в меню «Пуск»"), 148, IDC_CHK_STARTMENU, true);
            H_CHK_DESKTOP = make_chk(w!("Создать ярлык на рабочем столе"), 174, IDC_CHK_DESKTOP, true);
            H_CHK_AUTOSTART = make_chk(w!("Запускать вместе с Windows"), 200, IDC_CHK_AUTOSTART, false);
            H_CHK_LAUNCH = make_chk(w!("Запустить WinIsland после установки"), 226, IDC_CHK_LAUNCH, true);

            let btn_install = CreateWindowExW(
                Default::default(), w!("BUTTON"), w!("Установить"),
                WS_CHILD | WS_VISIBLE | WS_TABSTOP | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(BS_DEFPUSHBUTTON as u32),
                272, 268, 106, 30, hwnd,
                windows::Win32::UI::WindowsAndMessaging::HMENU(IDC_BTN_INSTALL as *mut _),
                hinst, None,
            ).unwrap();
            set_font(btn_install, H_FONT_BODY);

            let btn_cancel = CreateWindowExW(
                Default::default(), w!("BUTTON"), w!("Отмена"),
                WS_CHILD | WS_VISIBLE | WS_TABSTOP | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(BS_PUSHBUTTON as u32),
                386, 268, 86, 30, hwnd,
                windows::Win32::UI::WindowsAndMessaging::HMENU(IDC_BTN_CANCEL as *mut _),
                hinst, None,
            ).unwrap();
            set_font(btn_cancel, H_FONT_BODY);

            LRESULT(0)
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
            let hdc = windows::Win32::Graphics::Gdi::HDC(wparam.0 as *mut _);
            SetBkMode(hdc, TRANSPARENT);
            SetTextColor(hdc, COLORREF(0x00F4_F0EE));
            LRESULT(H_BG_BRUSH.0 as isize)
        }
        WM_CTLCOLOREDIT => {
            let hdc = windows::Win32::Graphics::Gdi::HDC(wparam.0 as *mut _);
            SetBkMode(hdc, TRANSPARENT);
            SetTextColor(hdc, COLORREF(0x00FF_FFFF));
            LRESULT(H_EDIT_BRUSH.0 as isize)
        }
        WM_COMMAND => {
            let id = wparam.0 & 0xFFFF;
            if id == IDC_BTN_CANCEL {
                PostQuitMessage(0);
                return LRESULT(0);
            }
            if id == IDC_BTN_BROWSE {
                let current = get_window_string(H_PATH_EDIT);
                if let Some(chosen) = pick_install_folder(hwnd, &current) {
                    let chosen_w = to_wide(&chosen.to_string_lossy());
                    let _ = SetWindowTextW(H_PATH_EDIT, PCWSTR(chosen_w.as_ptr()));
                }
                return LRESULT(0);
            }
            if id == IDC_BTN_INSTALL {
                let dir_str = get_window_string(H_PATH_EDIT);
                let dir = if dir_str.trim().is_empty() {
                    default_install_dir()
                } else {
                    PathBuf::from(dir_str.trim())
                };
                let opts = InstallOptions {
                    dir,
                    start_menu: is_checked(H_CHK_STARTMENU),
                    desktop: is_checked(H_CHK_DESKTOP),
                    autostart: is_checked(H_CHK_AUTOSTART),
                    launch_after: is_checked(H_CHK_LAUNCH),
                };

                match perform_install(&opts) {
                    Ok(exe) => {
                        if !opts.launch_after {
                            show_msg(
                                hwnd,
                                "Установка завершена",
                                &format!("WinIsland установлен в:\n{}", exe.display()),
                                MB_OK | MB_ICONINFORMATION,
                            );
                        }
                        PostQuitMessage(0);
                    }
                    Err(err) => {
                        show_msg(hwnd, "Ошибка установки", &err, MB_OK | MB_ICONERROR);
                    }
                }
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_CLOSE | WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let silent = args.iter().any(|a| a.eq_ignore_ascii_case("--silent") || a.eq_ignore_ascii_case("/s"));
    let uninstall = args.iter().any(|a| a.eq_ignore_ascii_case("--uninstall"));

    if uninstall {
        perform_uninstall(silent);
        return;
    }

    if silent {
        let mut dir = default_install_dir();
        for a in &args {
            if let Some(rest) = a.strip_prefix("--dir=") {
                dir = PathBuf::from(rest.trim_matches('"'));
            }
        }
        let opts = InstallOptions {
            dir,
            start_menu: true,
            desktop: true,
            autostart: false,
            launch_after: false,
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
            hbrBackground: CreateSolidBrush(COLORREF(0x001E_1816)),
            lpszClassName: class_name,
            ..Default::default()
        };
        RegisterClassW(&wc);

        let w = 508;
        let h = 352;
        let x = (GetSystemMetrics(SM_CXSCREEN) - w) / 2;
        let y = (GetSystemMetrics(SM_CYSCREEN) - h) / 2;

        let hwnd = CreateWindowExW(
            Default::default(),
            class_name,
            w!("Установка WinIsland"),
            WS_OVERLAPPED_SETUP,
            if x > 0 { x } else { CW_USEDEFAULT },
            if y > 0 { y } else { CW_USEDEFAULT },
            w,
            h,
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

        let _ = windows::Win32::UI::WindowsAndMessaging::ShowWindow(
            hwnd,
            windows::Win32::UI::WindowsAndMessaging::SW_SHOW,
        );

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

const WS_OVERLAPPED_SETUP: windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE =
    windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(
        WS_CAPTION.0 | WS_SYSMENU.0 | WS_MINIMIZEBOX.0 | WS_VISIBLE.0,
    );
