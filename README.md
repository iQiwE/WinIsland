<div align="center">

<img src="assets/icon-preview.png" alt="WinIsland" width="108" />

# WinIsland

**A native, gaming-ready Dynamic Island for Windows 10 & 11.**

Built with **Rust + Slint + windows-rs** — zero WebView, Electron, or Tauri.  
Live media controls, per-app Core Audio mixer, real-time **CPU / RAM / GPU / FPS** HUD via ETW, Gaming Mode, customizable global hotkeys, and a sleek dark **Settings** window.

<br />

[![Platform](https://img.shields.io/badge/Platform-Windows%2010%20%2F%2011-0078D6?style=flat-square&logo=windows)](https://github.com/iQiwE/WinIsland/releases/latest)
[![Rust](https://img.shields.io/badge/Rust-Native-DEA584?style=flat-square&logo=rust)](https://www.rust-lang.org/)
[![UI](https://img.shields.io/badge/UI-Slint%201.19-2379F4?style=flat-square)](https://slint.dev/)
[![Release](https://img.shields.io/github/v/release/iQiwE/WinIsland?style=flat-square&color=6CE5A5)](https://github.com/iQiwE/WinIsland/releases/latest)
[![License](https://img.shields.io/badge/License-MIT-6CE5A5?style=flat-square)](LICENSE)

<br />

### [**⬇ Download WinIsland-Setup.exe**](https://github.com/iQiwE/WinIsland/releases/latest/download/WinIsland-Setup.exe) &nbsp;·&nbsp; [Releases](https://github.com/iQiwE/WinIsland/releases)

<br />

<img src="assets/promo.gif" alt="WinIsland Preview" width="760" />

</div>

---

## Highlights

| | |
|---|---|
| **Zero Bloat** | Single native binary compiled with Rust + Slint software renderer — no browser engine, no Electron, no Tauri. |
| **Game-Safe Overlay** | Uses `WS_EX_NOACTIVATE` and `MA_NOACTIVATE` so clicks and sliders never minimize or steal focus from fullscreen games. |
| **Native ETW FPS & Telemetry** | Reads live FPS via **ETW** (`DXGI` / `D3D9` `Present::Start`) — no DLL injection, anti-cheat friendly — with `RTSS` fallback. |
| **Bilingual Out of the Box** | Starts in **English** with an instant **EN \| RU** switch in both the installer and **Settings**. |

---

## Screenshots

<div align="center">

| Expanded Panel (Media, Device Switcher, Volume, Mic & Mixer) | Performance HUD (CPU / RAM / GPU / FPS) |
| :---: | :---: |
| <img src="assets/expanded.png" alt="Expanded WinIsland panel" width="320" /> | <img src="assets/hud.png" alt="Performance HUD" width="320" /> |

</div>

---

## Features

### Gaming & Performance HUD
- **2×2 Telemetry Bar** above the output device switcher (toggle in **Settings → Visible Elements → Performance HUD**):
  - **CPU %** (`GetSystemTimes`) & **RAM %** (`GlobalMemoryStatusEx`)
  - **GPU %** (native Windows PDH `engtype_3D` — works on Intel, NVIDIA & AMD)
  - **FPS** (real-time **ETW** `DXGI` / `D3D9` session, automatic fallback to `RTSSSharedMemoryV2`)
- **Zero-Idle Telemetry** — both PDH and ETW sessions automatically shut down when the HUD is turned off or the island is hidden.
- **Gaming Mode (Auto)** — detects fullscreen apps/games, automatically disables DWM Acrylic blur without overwriting your saved Lite Mode preference, and displays a subtle **`GAME`** badge.

### Media, Styles & Idle Pill
- **Island Styles** — switch between **Matte (Acrylic)**, **Fully Transparent (Clear)**, and **Lite Mode (No Blur)**.
- **Expanded Player** — album art decoded natively via **WIC** (`PNG`/`JPEG`/`BMP`/`WebP`), track title, artist, and `Prev / Play-Pause / Next` controls.
- **Playful Idle Pill** — when no media is active, displays a rotating symbol emoticon (`#_#`, `$_$`, `@_@`, `o_O`, `~_~`, `>_<`, `T_T`, etc.) that changes every time the island collapses or playback stops.
- **Smart Auto-Hide & Edge Sensor** — smoothly hides when idle so browser tabs stay clickable; stays visible while audio plays.

### Live Audio Mixer & Push-to-Mute
- **Output Device Switcher** — instant switching between speakers, headphones, HDMI, and Bluetooth devices.
- **Master Volume & Microphone** — real-time sliders and mute toggles synced with Windows & Discord.
- **Push-to-Mute & Mic Indicator** — global **Mic Mute** hotkey (`Alt+Shift+M` by default) plus a red **mic-off** icon in the collapsed pill (always visible even in **Clear** mode) and a subtle green dot when live.
- **Dynamic Per-App Mixer** — diff-based session updates with no slider jitter; pin favorite apps (`★`) to keep them on top.

### Settings Window & Custom Hotkeys
- **Minimal System Tray** — streamlined to **Show / Hide**, **Lock Position & Size**, **Settings...**, **Check for Updates**, and **Quit**.
- **Dedicated Dark Settings Window** — scrollable, created lazily only when opened, with **EN | RU** switching and all configuration in one place.
- **Custom Global Hotkeys** — click to record any combo (`Ctrl`/`Alt`/`Shift` + key, or `F1–F12`) for **Show / Hide Island** and **Mic Mute**. Saved to `%APPDATA%\WinIsland\config.ini` and re-registered immediately.

### Multi-Monitor, Docking & Auto-Updates
- **4-Edge Auto-Snap Docking** — drag to **Top, Bottom, Left, or Right** (vertical edges morph into a vertical pill).
- **Extended Multi-Monitor Support** — drag across monitors or switch displays directly inside **Settings**.
- **One-Click Auto-Updater** — checks GitHub Releases automatically, displays an orange dot on the tray icon when an update is ready, and updates in place.

---

## Controls & Default Hotkeys

| Action | Shortcut / Gesture |
| --- | --- |
| Show / Hide island | `Alt + Shift + I` *(customizable in Settings)* |
| Toggle Microphone Mute | `Alt + Shift + M` *(customizable in Settings)* |
| Move & snap to edge or monitor | Drag the pill or top handle bar |
| Resize width & height | Drag the bottom-right corner |
| Summon auto-hidden island | Hover the 3 px edge sensor |

---

## Quick Install

1. Download **[WinIsland-Setup.exe](https://github.com/iQiwE/WinIsland/releases/latest/download/WinIsland-Setup.exe)** (`~4.5 MB`).
2. Run the installer — pick **EN / RU** and choose any install folder.
3. Click **Install** — WinIsland launches immediately.

> **Admin & Autostart:** `win-island.exe` runs elevated so built-in ETW FPS tracing works automatically. Enable **Start with Windows (Admin)** in **Settings** to launch via Windows Task Scheduler at login without a UAC prompt.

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
