<div align="center">

<img src="assets/icon-preview.png" alt="WinIsland" width="112" />

# WinIsland

**A native Dynamic Island for Windows 10 & 11 — zero WebView, Electron, or Tauri.**

An ultra-lightweight desktop overlay built with **Rust + Slint + windows-rs**, featuring spring physics, native DWM Acrylic blur, event-driven media controls (GSMTC), a live per-app Core Audio mixer, microphone mute, dual-monitor support, one-click auto-updates, and instant **English / Russian** switching.

[![Platform](https://img.shields.io/badge/Platform-Windows%2010%20%2F%2011-0078D6?style=flat-square&logo=windows)](https://github.com/iQiwE/WinIsland/releases/latest)
[![Rust](https://img.shields.io/badge/Rust-100%25%20Native-DEA584?style=flat-square&logo=rust)](https://www.rust-lang.org/)
[![UI](https://img.shields.io/badge/UI-Slint%201.19-2379F4?style=flat-square)](https://slint.dev/)
[![Release](https://img.shields.io/github/v/release/iQiwE/WinIsland?style=flat-square&color=6CE5A5)](https://github.com/iQiwE/WinIsland/releases/latest)
[![License](https://img.shields.io/badge/License-MIT-6CE5A5?style=flat-square)](LICENSE)

<br />

### [**⬇ Download WinIsland-Setup.exe**](https://github.com/iQiwE/WinIsland/releases/latest/download/WinIsland-Setup.exe) &nbsp;·&nbsp; [All Releases](https://github.com/iQiwE/WinIsland/releases) &nbsp;·&nbsp; [Watch HD Promo Video (MP4)](https://github.com/iQiwE/WinIsland/raw/main/assets/promo.mp4)

<br />

<a href="https://github.com/iQiwE/WinIsland/raw/main/assets/promo.mp4">
  <img src="assets/promo.gif" alt="WinIsland Promo Preview" width="760" />
</a>

</div>

---

## Why WinIsland?

- **Zero WebView / Electron / Tauri** — compiles into a single native binary (`~8 MB`) with GPU-accelerated rendering and near-0% idle CPU usage.
- **Never steals focus from games** — uses `WS_EX_NOACTIVATE` and `WM_MOUSEACTIVATE => MA_NOACTIVATE` so clicking controls or sliders never minimizes or interrupts fullscreen games and apps.
- **Fully event-driven** — reacts instantly to Windows WinRT GSMTC and Core Audio WASAPI notifications without heavy background polling.
- **Bilingual out of the box** — starts in **English** with an instant **EN | RU** toggle in both the installer and the system tray menu.

---

## Features

### Media & Visuals
- **Two Island Styles** — switch directly inside the expanded panel or from the system tray:
  - **Matte (Acrylic):** frosted dark translucent glass with native Windows 11 Acrylic (`DWMSBT_TRANSIENTWINDOW` + `DWMWCP_ROUND`) and automatic Windows 10 fallback (`SetWindowCompositionAttribute`).
  - **Fully Transparent:** collapses to floating track title text only — no background, border, or blur; smoothly restores readable glass on hover or expand.
- **Collapsed Pill:** mini cover art, seamless scrolling marquee title, and animated mini equalizer (animates only while playing).
- **Expanded Player:** full cover art, track title, artist, and `Prev / Play-Pause / Next` controls via `GlobalSystemMediaTransportControlsSessionManager`.
- **Smart Auto-Hide & Edge Indicator Strip:**
  - When idle at the top edge, smoothly slides offscreen (`ShowWindow(SW_HIDE)`) so browser tabs stay 100% clickable.
  - Never hides completely while media or any WASAPI audio app is playing — even when unlocked.
  - A subtle click-through mint indicator bar shows exactly where the island lives (and flashes brightly for 5 seconds right after installation).

### Live Audio Mixer & Microphone
- **Output Device Switcher:** dropdown list of active playback devices (speakers, headphones, HDMI, Bluetooth) with live switching.
- **Master Volume & Mute:** system-wide slider with instant mute toggle synced with hardware volume keys.
- **Microphone Control:** dedicated mic volume slider and full mute/unmute (`eCapture`, `IAudioEndpointVolume`) synced in real time with Windows & Discord.
- **Dynamic Per-App Mixer:** powered by `IAudioSessionManager2` / `IAudioSessionEvents` with in-place `VecModel` diffing so dragging sliders never jitters or resets.
- **Pin Multiple Apps:** click `★` next to your favorite apps (e.g., Spotify, Discord) to keep them pinned at the top even when the mixer dropdown is collapsed.

### Dual Monitors, Docking & Resize
- **Extended Multi-Monitor Support:** enumerates all connected displays (`EnumDisplayMonitors`). Switch screens via the **Display 1/2** chip in the panel, the tray submenu, or simply drag the island across monitors.
- **4-Edge Auto-Snap Docking:** drag to **Top, Bottom, Left, or Right** — on vertical edges it automatically morphs into a sleek vertical pill.
- **Unlimited Height Resize:** grab the bottom-right corner to adjust width (`320–640 px`) and height without an upper cap.
- **Position Lock & Persistence:** lock position/size with one click; all preferences save to `%APPDATA%\WinIsland\config.ini`.

### One-Click Auto-Updater
- Silently checks GitHub Releases (`releases/latest`) 4 seconds after launch and every 6 hours.
- When a new version is published, a **small orange dot badge** appears on the system tray icon and the menu item changes to **`Update to vX.Y.Z ●`**.
- Clicking it downloads the latest installer, updates in place silently (`--silent --launch`), preserves your autostart setting, and restarts automatically.

### System Tray Menu
- **Show / Hide** (`Alt + Shift + I`)
- **Island Style** (`Matte (Acrylic)` / `Fully Transparent`)
- **Dock Edge** (`Top` / `Bottom` / `Left` / `Right`)
- **Display (Extended)** *(shown when 2+ monitors are connected)*
- **Lock Position & Size**
- **Reset Position & Size**
- **Language / Язык** (`English` / `Русский`)
- **Start with Windows** (`HKCU\...\Run`)
- **Check for Updates / Update to vX.Y.Z ●**
- **Quit**

---

## Quick Install

1. Download **[WinIsland-Setup.exe](https://github.com/iQiwE/WinIsland/releases/latest/download/WinIsland-Setup.exe)** (~4.8 MB).
2. Run the native installer — pick **EN / RU** in the top-right corner, choose any install folder via **Browse...** (no admin rights required), and optionally enable shortcuts or autostart.
3. Click **Install** — WinIsland launches immediately and highlights its position with a glowing edge strip.

> **Silent install & uninstall:**
> ```powershell
> WinIsland-Setup.exe --silent --dir="C:\Apps\WinIsland" --launch
> uninstall.exe --uninstall
> ```

---

## Controls & Hotkeys

| Action | Shortcut / Gesture |
| --- | --- |
| Show / Hide island | `Alt + Shift + I` |
| Move & snap to any edge or monitor | Drag the pill or top handle bar |
| Resize width & height | Drag the bottom-right corner |
| Summon auto-hidden island | Hover the 3 px sensor at the docked edge |

---

## Project Structure

```text
WinIsland/
├── assets/
│   ├── promo.mp4               # Full HD-ready 1280×720 English promo video
│   ├── promo.gif               # Looping README preview animation
│   ├── win-island.ico          # Multi-size app icon (16–256 px)
│   ├── win-island-setup.ico    # Installer / uninstaller icon
│   └── icon-preview.png
├── ui/
│   └── island.slint            # Slint UI layout, SVG icons, sliders, EN/RU strings
├── src/
│   ├── main.rs                 # Slint loop, spring physics, auto-hide, multi-monitor drag
│   ├── window.rs               # WS_POPUP, WS_EX_NOACTIVATE, DWM Acrylic, indicator bar
│   ├── media.rs                # Event-driven WinRT GSMTC & album art loader
│   ├── mixer.rs                # Event-driven Core Audio (outputs, mic, per-app sessions)
│   ├── config.rs               # %APPDATA%\WinIsland\config.ini persistence (incl. lang/style)
│   ├── tray.rs                 # Tray icon, orange update dot badge, live i18n menus
│   ├── updater.rs              # GitHub Releases auto-checker & silent in-place updater
│   └── autostart.rs            # HKCU\...\Run registry helper
├── installer/                  # Self-contained native Win32 installer (flate2 + GDI)
├── build.rs                    # Compiles Slint & embeds .ico via pure-Rust Win32 .res
├── build_release.cmd           # Release build script for the main app
└── Cargo.toml
```

---

## Building from Source

Requirements: Windows 10/11 (x64), [Rust](https://rustup.rs/) (`x86_64-pc-windows-msvc`), Visual Studio C++ Build Tools.

```powershell
# 1. Build optimized app (opt-level="z", fat LTO, strip, panic="abort")
cargo build --release
# -> target\release\win-island.exe

# 2. Build self-contained installer (embeds compressed exe + icons)
cd installer
cargo build --release
# -> installer\target\release\win-island-setup.exe
```

---

## License

Released under the [MIT License](LICENSE).
