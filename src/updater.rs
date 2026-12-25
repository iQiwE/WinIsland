use std::env;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
const LATEST_RELEASE_API: &str = "https://api.github.com/repos/iQiwE/WinIsland/releases/latest";
const SETUP_ASSET_NAME: &str = "WinIsland-Setup.exe";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone)]
pub struct UpdateInfo {
    pub version: String,
    pub download_url: String,
    #[allow(dead_code)]
    pub release_url: String,
}

fn parse_semver(v: &str) -> (u32, u32, u32) {
    let clean = v.trim().trim_start_matches(['v', 'V']);
    let mut parts = clean.split('.').map(|s| {
        s.chars()
            .take_while(|c| c.is_ascii_digit())
            .collect::<String>()
            .parse::<u32>()
            .unwrap_or(0)
    });
    (
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
    )
}

pub fn is_newer(remote: &str, local: &str) -> bool {
    parse_semver(remote) > parse_semver(local)
}

/// Проверяет последний релиз на GitHub через системный PowerShell (без лишних TLS-зависимостей).
pub fn check_latest_release() -> Result<Option<UpdateInfo>, String> {
    let script = format!(
        "[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12; \
         $r = Invoke-RestMethod -Uri '{LATEST_RELEASE_API}' -Headers @{{'User-Agent'='WinIsland'}} -TimeoutSec 12; \
         $a = $r.assets | Where-Object {{ $_.name -eq '{SETUP_ASSET_NAME}' }} | Select-Object -First 1; \
         if ($r.tag_name) {{ Write-Output $r.tag_name; Write-Output $r.html_url; if ($a) {{ Write-Output $a.browser_download_url }} }}"
    );

    let output = Command::new("powershell")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-Command",
            &script,
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("Не удалось запустить проверку: {e}"))?;

    if !output.status.success() {
        return Err("Ошибка связи с GitHub".to_string());
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut lines = stdout.lines().map(str::trim).filter(|l| !l.is_empty());
    let Some(tag) = lines.next() else {
        return Ok(None);
    };
    let release_url = lines.next().unwrap_or_default().to_string();
    let download_url = lines
        .next()
        .filter(|s| s.starts_with("https://"))
        .map(|s| s.to_string())
        .unwrap_or_else(|| {
            format!(
                "https://github.com/iQiwE/WinIsland/releases/download/{tag}/{SETUP_ASSET_NAME}"
            )
        });

    if is_newer(tag, CURRENT_VERSION) {
        let ver = if tag.starts_with('v') || tag.starts_with('V') {
            tag.to_string()
        } else {
            format!("v{tag}")
        };
        Ok(Some(UpdateInfo {
            version: ver,
            download_url,
            release_url,
        }))
    } else {
        Ok(None)
    }
}

/// Скачивает `WinIsland-Setup.exe` в `%TEMP%` и запускает тихое обновление на месте.
pub fn download_and_launch_update(info: &UpdateInfo) -> Result<(), String> {
    let dest: PathBuf = env::temp_dir().join(SETUP_ASSET_NAME);
    let dest_str = dest.to_string_lossy().replace('\'', "''");
    let url_str = info.download_url.replace('\'', "''");

    let script = format!(
        "[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12; \
         Invoke-WebRequest -UseBasicParsing -Uri '{url_str}' -OutFile '{dest_str}' -TimeoutSec 60"
    );

    let status = Command::new("powershell")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-Command",
            &script,
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map_err(|e| format!("Ошибка загрузки обновления: {e}"))?;

    if !status.success() || !dest.exists() {
        return Err("Не удалось скачать установщик обновления".to_string());
    }

    let install_dir = env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()));

    let mut cmd = Command::new(&dest);
    cmd.arg("--silent").arg("--launch");
    if let Some(dir) = install_dir {
        cmd.arg(format!("--dir={}", dir.display()));
    }
    cmd.spawn()
        .map_err(|e| format!("Не удалось запустить установщик: {e}"))?;

    Ok(())
}
