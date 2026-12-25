use std::env;
use std::ffi::OsStr;
use std::iter::once;
use std::os::windows::ffi::OsStrExt;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY,
    HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_SZ,
};

const RUN_KEY_PATH: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const APP_VALUE_NAME: PCWSTR = w!("WinIsland");

/// Проверяет, добавлен ли текущий исполняемый файл в автозапуск пользователя.
pub fn is_enabled() -> bool {
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, RUN_KEY_PATH, 0, KEY_READ, &mut hkey) != ERROR_SUCCESS {
            return false;
        }
        let mut data_len: u32 = 0;
        let status = RegQueryValueExW(
            hkey,
            APP_VALUE_NAME,
            None,
            None,
            None,
            Some(&mut data_len),
        );
        let _ = RegCloseKey(hkey);
        status == ERROR_SUCCESS && data_len > 0
    }
}

/// Включает или выключает автозапуск через `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`.
pub fn set_enabled(enable: bool) -> Result<(), String> {
    unsafe {
        let mut hkey = HKEY::default();
        let open_res = RegOpenKeyExW(HKEY_CURRENT_USER, RUN_KEY_PATH, 0, KEY_WRITE, &mut hkey);
        if open_res != ERROR_SUCCESS {
            return Err(format!("RegOpenKeyExW failed: {:?}", open_res));
        }

        let op_res = if enable {
            let exe_path = env::current_exe().map_err(|e| e.to_string())?;
            let quoted = format!("\"{}\"", exe_path.display());
            let utf16_bytes: Vec<u8> = OsStr::new(&quoted)
                .encode_wide()
                .chain(once(0))
                .flat_map(u16::to_le_bytes)
                .collect();

            RegSetValueExW(hkey, APP_VALUE_NAME, 0, REG_SZ, Some(&utf16_bytes))
        } else {
            RegDeleteValueW(hkey, APP_VALUE_NAME)
        };

        let _ = RegCloseKey(hkey);

        if op_res == ERROR_SUCCESS || !enable {
            Ok(())
        } else {
            Err(format!("Registry update failed: {:?}", op_res))
        }
    }
}
