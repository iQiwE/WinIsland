use std::env;
use std::os::windows::process::CommandExt;
use std::process::Command;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, KEY_WRITE,
};

const RUN_KEY_PATH: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const APP_VALUE_NAME: PCWSTR = w!("WinIsland");
const TASK_NAME: &str = "WinIsland";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Checks whether the elevated Task Scheduler logon task `WinIsland` exists.
pub fn is_enabled() -> bool {
    Command::new("schtasks")
        .args(["/Query", "/TN", TASK_NAME])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

/// Enables or disables elevated autostart via Windows Task Scheduler (`/RL HIGHEST /SC ONLOGON`).
/// This lets WinIsland launch as administrator at login without a UAC prompt, and removes any
/// legacy `HKCU\...\Run` entry (Windows blocks elevated apps in `Run`).
pub fn set_enabled(enable: bool) -> Result<(), String> {
    remove_legacy_run_entry();

    if enable {
        let exe_path = env::current_exe().map_err(|e| e.to_string())?;
        let tr = format!("\"{}\"", exe_path.display());
        let output = Command::new("schtasks")
            .args([
                "/Create",
                "/TN",
                TASK_NAME,
                "/TR",
                &tr,
                "/SC",
                "ONLOGON",
                "/RL",
                "HIGHEST",
                "/F",
            ])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|e| format!("schtasks failed: {e}"))?;

        if output.status.success() {
            Ok(())
        } else {
            let stderr = String::from_utf8_lossy(&output.stderr);
            Err(format!("schtasks create failed: {}", stderr.trim()))
        }
    } else {
        let _ = Command::new("schtasks")
            .args(["/Delete", "/TN", TASK_NAME, "/F"])
            .creation_flags(CREATE_NO_WINDOW)
            .output();
        Ok(())
    }
}

fn remove_legacy_run_entry() {
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, RUN_KEY_PATH, 0, KEY_WRITE, &mut hkey) == ERROR_SUCCESS {
            let _ = RegDeleteValueW(hkey, APP_VALUE_NAME);
            let _ = RegCloseKey(hkey);
        }
    }
}
