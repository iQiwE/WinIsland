<div align="center">

<img src="assets/icon-preview.png" alt="WinIsland" width="112" />

# WinIsland

**A native Dynamic Island for Windows 10 & 11 — zero WebView, Electron, or Tauri.**

An ultra-lightweight desktop overlay built with **Rust + Slint + windows-rs**, featuring spring physics, native DWM Acrylic blur (plus optional Lite Mode), event-driven media controls (GSMTC), a live per-app Core Audio mixer, microphone mute, multi-monitor support, one-click auto-updates, and instant **English / Russian** switching.

[![Platform](https://img.shields.io/badge/Platform-Windows%2010%20%2F%2011-0078D6?style=flat-square&logo=windows)](https://github.com/iQiwE/WinIsland/releases/latest)
[![Rust](https://img.shields.io/badge/Rust-100%25%20Native-DEA584?style=flat-square&logo=rust)](https://www.rust-lang.org/)
[![UI](https://img.shields.io/badge/UI-Slint%201.19-2379F4?style=flat-square)](https://slint.dev/)
[![Release](https://img.shields.io/github/v/release/iQiwE/WinIsland?style=flat-square&color=6CE5A5)](https://github.com/iQiwE/WinIsland/releases/latest)
[![License](https://img.shields.io/badge/License-MIT-6CE5A5?style=flat-square)](LICENSE)

<br />

### [**⬇ Download WinIsland-Setup.exe**](https://github.com/iQiwE/WinIsland/releases/latest/download/WinIsland-Setup.exe) &nbsp;·&nbsp; [All Releases](https://github.com/iQiwE/WinIsland/releases)

<br />

<img src="assets/promo.gif" alt="WinIsland Preview" width="760" />

</div>

---

## Why WinIsland?

- **Zero WebView / Electron / Tauri** — compiles into a single native binary (`~7 MB`) using Slint's lightweight software renderer: **`~4–5 MB` Private RAM**, **0% idle CPU**, and **0% GPU load**.
- **Never steals focus from games** — uses `WS_EX_NOACTIVATE` and `WM_MOUSEACTIVATE => MA_NOACTIVATE` so clicking controls or sliders never minimizes or interrupts fullscreen games and apps.
- **Fully event-driven** — reacts instantly to Windows WinRT GSMTC and Core Audio WASAPI notifications without heavy background polling.
- **Native cover art decoding** — decodes and scales album art (`PNG`/`JPEG`/`BMP`/`WebP`) directly via Windows Imaging Component (WIC) without large intermediate buffers.
- **Bilingual out of the box** — starts in **English** with an instant **EN | RU** toggle in both the installer and the system tray menu.

---

## Features

### Media & Visuals
- **Island Styles** — switch directly inside the expanded panel or from the system tray:
  - **Matte (Acrylic):** frosted dark translucent glass with native Windows 11 Acrylic (`DWMSBT_TRANSIENTWINDOW` + `DWMWCP_ROUND`) and automatic Windows 10 fallback.
  - **Fully Transparent:** collapses to floating track title text only — smoothly restores glass on hover or expand.
  - **Lite Mode (No Blur):** disables DWM Acrylic blur for maximum lightness.
- **Collapsed Pill:** mini cover art, seamless scrolling marquee title, and animated mini equalizer (pauses when idle or hidden).
- **Expanded Player:** full cover art, track title, artist, and `Prev / Play-Pause / Next` controls.
- **Smart Auto-Hide & Edge Indicator:**
  - Smoothly hides when idle so browser tabs stay 100% clickable.
  - Stays visible while media or any audio app is playing.
  - Click-through mint edge bar marks where the island sits (and highlights briefly after installation).

### Live Audio Mixer & Microphone
- **Output Device Switcher:** switch active playback devices (speakers, headphones, HDMI, Bluetooth) on the fly.
- **Master Volume & Mute:** system-wide slider synced with hardware volume keys.
- **Microphone Control:** dedicated mic volume slider and mute toggle synced with Windows & Discord.
- **Dynamic Per-App Mixer:** live session list with diff-based updates so dragging sliders never jitters or resets.
- **Pin Multiple Apps:** click `★` next to favorite apps to keep them pinned even when the mixer dropdown is collapsed.
- **Visible Elements:** toggle individual UI sections (player, device picker, master volume, microphone, mixer) from the tray menu.

### Multi-Monitor, Docking & Resize
- **Extended Multi-Monitor Support:** switch screens via the tray submenu or simply drag the island across monitors.
- **4-Edge Auto-Snap Docking:** drag to **Top, Bottom, Left, or Right** — on vertical edges it morphs into a vertical pill.
- **Custom Resize:** grab the bottom-right corner to adjust width (`320–640 px`) and height.
- **Position Lock & Persistence:** all settings save to `%APPDATA%\WinIsland\config.ini`.

### Auto-Updater
- Silently checks GitHub Releases 4 seconds after launch and every 6 hours.
- When an update is available, an orange dot appears on the tray icon and clicking **`Update to vX.Y.Z ●`** downloads and installs it in place.

---

## Quick Install

1. Download **[WinIsland-Setup.exe](https://github.com/iQiwE/WinIsland/releases/latest/download/WinIsland-Setup.exe)** (`~4.3 MB`).
2. Run the installer — choose **EN / RU**, pick any install folder (no admin rights required), and optionally enable shortcuts or autostart.
3. Click **Install** — WinIsland launches immediately.

---

## Controls & Hotkeys

| Action | Shortcut / Gesture |
| --- | --- |
| Show / Hide island | `Alt + Shift + I` |
| Move & snap to any edge or monitor | Drag the pill or top handle bar |
| Resize width & height | Drag the bottom-right corner |
| Summon auto-hidden island | Hover the 3 px edge sensor |

---

## Project Structure

```text
WinIsland/
├── ui/
│   └── island.slint       # UI layout, icons, sliders, EN/RU localization
├── src/
│   ├── main.rs            # Event loop, spring physics, auto-hide, multi-monitor drag
│   ├── window.rs          # Win32 overlay window, DWM Acrylic, edge indicator
│   ├── media.rs           # Event-driven WinRT GSMTC & WIC cover art decoding
│   ├── mixer.rs           # Event-driven Core Audio (outputs, mic, per-app sessions)
│   ├── config.rs          # Config persistence (%APPDATA%\WinIsland\config.ini)
│   ├── tray.rs            # System tray icon & live localized menu
│   ├── updater.rs         # GitHub Releases update checker & in-place updater
│   └── autostart.rs       # Windows startup registration
├── installer/             # Native Win32 installer & uninstaller
└── Cargo.toml
```

---

## Building from Source

Requirements: Windows 10/11 (x64), [Rust](https://rustup.rs/) (`x86_64-pc-windows-msvc`), Visual Studio C++ Build Tools.

```powershell
# Main app
cargo build --release
# -> target\release\win-island.exe

# Installer
cd installer
cargo build --release
# -> installer\target\release\win-island-setup.exe
```

---

## License

Released under the [MIT License](LICENSE).
