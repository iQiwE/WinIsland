<div align="center">

<img src="assets/icon-preview.png" alt="WinIsland" width="112" />

# WinIsland

**Нативный Dynamic Island для Windows 10/11 — без WebView, Electron и Tauri.**

Сверхлёгкий оверлей на **Rust + Slint + windows-rs** с плавной пружинной физикой, нативным размытием DWM Acrylic, перехватом медиаданных (GSMTC), динамическим микшером громкости приложений и полным управлением микрофоном.

[![Platform](https://img.shields.io/badge/Platform-Windows%2010%20%2F%2011-0078D6?style=flat-square&logo=windows)](https://github.com/iQiwE/WinIsland/releases/latest)
[![Built with Rust](https://img.shields.io/badge/Rust-100%25%20Native-DEA584?style=flat-square&logo=rust)](https://www.rust-lang.org/)
[![UI Framework](https://img.shields.io/badge/UI-Slint%201.19-2379F4?style=flat-square)](https://slint.dev/)
[![License](https://img.shields.io/badge/License-MIT-6CE5A5?style=flat-square)](LICENSE)
[![Release](https://img.shields.io/github/v/release/iQiwE/WinIsland?style=flat-square&color=6CE5A5)](https://github.com/iQiwE/WinIsland/releases/latest)

<br />

[Скачать установщик (WinIsland-Setup.exe)](https://github.com/iQiwE/WinIsland/releases/latest/download/WinIsland-Setup.exe) · [Портативная версия (win-island.exe)](https://github.com/iQiwE/WinIsland/releases/latest/download/win-island.exe) · [Все релизы](https://github.com/iQiwE/WinIsland/releases)

</div>

---

## Зачем нужен WinIsland

- **Никакого WebView/Electron/Tauri** — один статически слинкованный нативный бинарник (`~7.9 МБ`), аппаратное ускорение и ~0% CPU в простое.
- **Не мешает играм и браузеру** — `WS_EX_NOACTIVATE` + `WM_MOUSEACTIVATE => MA_NOACTIVATE` гарантируют, что клики по кнопкам и ползункам не воруют фокус у полноэкранных игр и приложений.
- **Полностью event-driven** — работает на системных уведомлениях WinRT GSMTC и Core Audio WASAPI без тяжёлого polling в фоне.

## Возможности

### Медиа и визуал
- **Нативный Windows 11 Acrylic** (`DWMSBT_TRANSIENTWINDOW` + `DWMWCP_ROUND`) с автоматическим откатом на Windows 10 (`SetWindowCompositionAttribute`).
- **Свёрнутая «пилюля»**: мини-обложка, бесшовная бегущая строка названия трека и мини-эквалайзер (анимируется только во время воспроизведения).
- **Умная прозрачность поверх программ**: на рабочем столе островок отображается как обычно, а поверх открытой программы или вкладки браузера фон, рамка, обложка и эквалайзер становятся полностью прозрачными — остаётся только текст названия трека (при наведении всё плавно возвращается).
- **Автоскрытие при паузе**: у верхнего края через `1.8 сек` после паузы окно плавно уезжает вверх и скрывается через `ShowWindow(SW_HIDE)`, полностью освобождая клики по вкладкам браузера. Появляется обратно при `Playing`, наведении в 3 px зону у края или по `Alt + Shift + I`.
- **Развёрнутый плеер**: крупная обложка, название, исполнитель, кнопки `Prev / Play-Pause / Next` через `GlobalSystemMediaTransportControlsSessionManager`.

### Динамический микшер звука и микрофон
- **Выбор устройства вывода (источника)** — выпадающий список всех активных устройств воспроизведения (динамики, наушники, HDMI, Bluetooth) с переключением громкости на лету.
- **Общая громкость системы** + быстрый `Mute`.
- **Полный мут/анмут и громкость микрофона** (`eCapture`, `IAudioEndpointVolume`) прямо под общей громкостью — с синхронизацией в реальном времени при изменениях из Windows / Discord / хоткеев.
- **Динамический микшер приложений** (`IAudioSessionManager2` / `IAudioSessionEvents`) — автоматически обновляется при открытии/закрытии программ и изменении громкости извне; не сбрасывает перетаскивание ползунка (точечный diff `VecModel`).
- **Закрепление нескольких приложений** — нажмите `★` рядом с любыми программами, и они всегда будут сверху списка и останутся видны даже когда выпадающий список микшера свёрнут.

### Свободное размещение и размер
- **Автоматическое прилипание к любой стороне экрана** (`Top`, `Bottom`, `Left`, `Right`) — просто перетащите островок к нужному краю: сбоку он на лету превращается в вертикальную пилюлю.
- **Изменение размера** за правый нижний уголок — ширина `320–640 px`, высота **без верхнего ограничения**.
- **Закрепление позиции и размера** (кнопка-замок или пункт в трее) и сохранение всех настроек в `%APPDATA%\WinIsland\config.ini`.

### Системный трей
- Показать / Скрыть (`Alt + Shift + I`)
- Закрепить у края (`Сверху` / `Снизу` / `Слева` / `Справа`)
- Закрепить позицию и размер
- Сбросить позицию и размер
- Автозапуск вместе с Windows (`HKCU\...\Run`)
- Выход

---

## Быстрая установка

1. Скачайте **[WinIsland-Setup.exe](https://github.com/iQiwE/WinIsland/releases/latest/download/WinIsland-Setup.exe)** со страницы релизов (~4.7 МБ).
2. Запустите установщик — выберите любую папку через кнопку **«Обзор...»** (права администратора не требуются).
3. При желании отметьте ярлыки в «Пуск» / на рабочем столе и автозапуск.

> **Тихая установка и удаление:**
> ```powershell
> WinIsland-Setup.exe --silent --dir="C:\Apps\WinIsland"
> uninstall.exe --uninstall
> ```

---

## Структура проекта

```text
WinIsland/
├── assets/
│   ├── win-island.ico          # Многоразмерная иконка приложения (16–256 px)
│   ├── win-island-setup.ico    # Иконка установщика и деинсталлятора
│   └── icon-preview.png
├── ui/
│   └── island.slint            # Разметка, SVG-иконки, слайдеры, анимации
├── src/
│   ├── main.rs                 # Цикл Slint, пружинная физика, автоскрытие, drag & resize
│   ├── window.rs               # WS_EX_NOACTIVATE, DWM Acrylic, хоткей, WinEvent-хуки
│   ├── media.rs                # Event-driven WinRT GSMTC и декодирование обложек
│   ├── mixer.rs                # Event-driven Core Audio (выход, микрофон, приложения)
│   ├── config.rs               # Сохранение настроек в %APPDATA%\WinIsland\config.ini
│   ├── tray.rs                 # Иконка в трее и подменю управления
│   └── autostart.rs            # Автозапуск через реестр HKCU\...\Run
├── installer/                  # Автономный нативный Win32 установщик (flate2 + Win32)
├── build.rs                    # Компиляция Slint и вшивание .ico через Win32 .res
├── build_release.cmd           # Скрипт релизной сборки основного приложения
└── Cargo.toml
```

---

## Сборка из исходников

Требования: Windows 10/11 (x64), [Rust](https://rustup.rs/) (`x86_64-pc-windows-msvc`), Visual Studio C++ Build Tools.

```powershell
# 1. Сборка оптимизированного приложения (opt-level="z", fat LTO, strip, panic="abort")
cargo build --release
# -> target\release\win-island.exe

# 2. Сборка автономного установщика (сжимает win-island.exe и вшивает иконки)
cd installer
cargo build --release
# -> installer\target\release\win-island-setup.exe
```

---

## Горячие клавиши

| Действие | Сочетание / жест |
| --- | --- |
| Показать / скрыть островок | `Alt + Shift + I` |
| Перенести и сменить край | Перетащите пилюлю или верхнюю полосу развёрнутого окна |
| Изменить размер | Потяните правый нижний уголок развёрнутого окна |
| Вызвать скрытый островок | Наведите курсор в 3 px зону у закреплённого края |

---

## Лицензия

Распространяется под лицензией [MIT](LICENSE).
