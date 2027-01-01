use std::env;
use std::fs;
use std::path::PathBuf;

pub const DEFAULT_EXPANDED_W: f32 = 396.0;
pub const MIN_EXPANDED_W: f32 = 320.0;
pub const MAX_EXPANDED_W: f32 = 640.0;
pub const MIN_EXTRA_H: f32 = 0.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DockEdge {
    Top,
    Bottom,
    Left,
    Right,
}

impl DockEdge {
    pub fn as_str(self) -> &'static str {
        match self {
            DockEdge::Top => "top",
            DockEdge::Bottom => "bottom",
            DockEdge::Left => "left",
            DockEdge::Right => "right",
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "bottom" | "1" => DockEdge::Bottom,
            "left" | "2" => DockEdge::Left,
            "right" | "3" => DockEdge::Right,
            _ => DockEdge::Top,
        }
    }

    pub fn to_index(self) -> i32 {
        match self {
            DockEdge::Top => 0,
            DockEdge::Bottom => 1,
            DockEdge::Left => 2,
            DockEdge::Right => 3,
        }
    }

    pub fn from_index(idx: i32) -> Self {
        match idx {
            1 => DockEdge::Bottom,
            2 => DockEdge::Left,
            3 => DockEdge::Right,
            _ => DockEdge::Top,
        }
    }

    pub fn is_vertical(self) -> bool {
        matches!(self, DockEdge::Left | DockEdge::Right)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Language {
    En,
    Ru,
}

impl Language {
    pub fn as_str(self) -> &'static str {
        match self {
            Language::En => "en",
            Language::Ru => "ru",
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "ru" | "1" | "russian" => Language::Ru,
            _ => Language::En,
        }
    }

    pub fn to_index(self) -> i32 {
        match self {
            Language::En => 0,
            Language::Ru => 1,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IslandStyle {
    /// Полностью матовый (полупрозрачный тёмный фон + размытие Acrylic всегда).
    Matte,
    /// Полностью прозрачный в свёрнутом состоянии (остаётся только текст).
    Transparent,
}

impl IslandStyle {
    pub fn as_str(self) -> &'static str {
        match self {
            IslandStyle::Matte => "matte",
            IslandStyle::Transparent => "transparent",
        }
    }

    pub fn from_str(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "transparent" | "1" | "clear" => IslandStyle::Transparent,
            _ => IslandStyle::Matte,
        }
    }

    pub fn to_index(self) -> i32 {
        match self {
            IslandStyle::Matte => 0,
            IslandStyle::Transparent => 1,
        }
    }

    pub fn from_index(idx: i32) -> Self {
        match idx {
            1 => IslandStyle::Transparent,
            _ => IslandStyle::Matte,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hotkey {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub vk: u32,
}

impl Hotkey {
    pub const fn default_toggle() -> Self {
        Self {
            ctrl: false,
            alt: true,
            shift: true,
            vk: b'I' as u32,
        }
    }

    pub const fn default_mic_mute() -> Self {
        Self {
            ctrl: false,
            alt: true,
            shift: true,
            vk: b'M' as u32,
        }
    }

    pub const fn default_click_through() -> Self {
        Self {
            ctrl: false,
            alt: true,
            shift: true,
            vk: b'C' as u32,
        }
    }

    pub fn format(&self) -> String {
        let mut parts: Vec<&str> = Vec::with_capacity(4);
        if self.ctrl {
            parts.push("Ctrl");
        }
        if self.alt {
            parts.push("Alt");
        }
        if self.shift {
            parts.push("Shift");
        }
        let key_name = vk_to_name(self.vk);
        if parts.is_empty() {
            key_name
        } else {
            format!("{}+{}", parts.join("+"), key_name)
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        let mut ctrl = false;
        let mut alt = false;
        let mut shift = false;
        let mut vk: Option<u32> = None;

        for raw in s.split('+') {
            let tok = raw.trim();
            if tok.is_empty() {
                continue;
            }
            match tok.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => ctrl = true,
                "alt" => alt = true,
                "shift" => shift = true,
                other => {
                    vk = name_to_vk(other);
                }
            }
        }

        let vk = vk?;
        // Require at least one modifier for safety (except F1-F12).
        let is_fn = (0x70..=0x7B).contains(&vk);
        if !ctrl && !alt && !shift && !is_fn {
            return None;
        }

        Some(Self {
            ctrl,
            alt,
            shift,
            vk,
        })
    }
}

pub fn name_to_vk(name: &str) -> Option<u32> {
    let lower = name.trim().to_ascii_lowercase();
    if lower.len() == 1 {
        let ch = lower.as_bytes()[0];
        if ch.is_ascii_lowercase() {
            return Some(ch.to_ascii_uppercase() as u32);
        }
        if ch.is_ascii_digit() {
            return Some(ch as u32);
        }
        return match ch {
            b'-' => Some(0xBD),
            b'=' => Some(0xBB),
            b'[' => Some(0xDB),
            b']' => Some(0xDD),
            b'\\' => Some(0xDC),
            b';' => Some(0xBA),
            b'\'' => Some(0xDE),
            b',' => Some(0xBC),
            b'.' => Some(0xBE),
            b'/' => Some(0xBF),
            b'`' => Some(0xC0),
            b' ' => Some(0x20),
            _ => None,
        };
    }
    match lower.as_str() {
        "space" => Some(0x20),
        "tab" => Some(0x09),
        "home" => Some(0x24),
        "end" => Some(0x23),
        "insert" | "ins" => Some(0x2D),
        "delete" | "del" => Some(0x2E),
        "pageup" | "pgup" => Some(0x21),
        "pagedown" | "pgdn" => Some(0x22),
        "up" => Some(0x26),
        "down" => Some(0x28),
        "left" => Some(0x25),
        "right" => Some(0x27),
        "f1" => Some(0x70),
        "f2" => Some(0x71),
        "f3" => Some(0x72),
        "f4" => Some(0x73),
        "f5" => Some(0x74),
        "f6" => Some(0x75),
        "f7" => Some(0x76),
        "f8" => Some(0x77),
        "f9" => Some(0x78),
        "f10" => Some(0x79),
        "f11" => Some(0x7A),
        "f12" => Some(0x7B),
        _ => None,
    }
}

fn vk_to_name(vk: u32) -> String {
    if (b'A' as u32..=b'Z' as u32).contains(&vk) || (b'0' as u32..=b'9' as u32).contains(&vk) {
        return (vk as u8 as char).to_string();
    }
    if (0x70..=0x7B).contains(&vk) {
        return format!("F{}", vk - 0x70 + 1);
    }
    match vk {
        0x20 => "Space",
        0x09 => "Tab",
        0x24 => "Home",
        0x23 => "End",
        0x2D => "Insert",
        0x2E => "Delete",
        0x21 => "PgUp",
        0x22 => "PgDn",
        0x26 => "Up",
        0x28 => "Down",
        0x25 => "Left",
        0x27 => "Right",
        0xBD => "-",
        0xBB => "=",
        0xDB => "[",
        0xDD => "]",
        0xDC => "\\",
        0xBA => ";",
        0xDE => "'",
        0xBC => ",",
        0xBE => ".",
        0xBF => "/",
        0xC0 => "`",
        _ => "?",
    }
    .to_string()
}

#[derive(Debug, Clone)]
pub struct AppConfig {
    /// Край экрана, к которому прикреплён островок.
    pub dock_edge: DockEdge,
    /// Стиль островка: матовый или прозрачный.
    pub style: IslandStyle,
    /// Лайт-режим: отключает системное размытие DWM Acrylic (для слабых встроек и игр).
    pub lite_mode: bool,
    /// Автоматический игровой режим: отключает размытие при полноэкранном приложении/игре.
    pub gaming_mode: bool,
    /// Язык интерфейса: английский или русский.
    pub lang: Language,
    /// Выбранный монитор (имя устройства Win32, например `\\.\DISPLAY2`). `None` = основной.
    pub monitor_device: Option<String>,
    /// Логическая позиция левого края (относительно `mon.left`). `None` = по умолчанию для края.
    pub custom_x: Option<f32>,
    /// Логическая позиция верхнего края (относительно `mon.top`). `None` = по умолчанию для края.
    pub custom_y: Option<f32>,
    /// Пользовательская ширина развёрнутого островка (свёрнутый масштабируется пропорционально).
    pub expanded_w: f32,
    /// Дополнительная высота развёрнутой панели (для списка микшера).
    pub extra_h: f32,
    /// Если `true`, перетаскивание и изменение размера заблокированы.
    pub locked: bool,
    /// Раскрыт ли выпадающий список микшера приложений.
    pub mixer_open: bool,
    /// Список закреплённых приложений (в нижнем регистре), которые всегда видны сверху.
    pub pinned_apps: Vec<String>,
    /// Видимость отдельных элементов на островке (переключаются из трея).
    pub show_player: bool,
    pub show_device_picker: bool,
    pub show_master_volume: bool,
    pub show_mic: bool,
    pub show_mixer: bool,
    pub show_perf_hud: bool,
    /// Настраиваемые глобальные горячие клавиши.
    pub hotkey_toggle: Hotkey,
    pub hotkey_mic_mute: Hotkey,
    pub hotkey_click_through: Hotkey,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            dock_edge: DockEdge::Top,
            style: IslandStyle::Matte,
            lite_mode: false,
            gaming_mode: false,
            lang: Language::En,
            monitor_device: None,
            custom_x: None,
            custom_y: None,
            expanded_w: DEFAULT_EXPANDED_W,
            extra_h: 0.0,
            locked: false,
            mixer_open: false,
            pinned_apps: Vec::new(),
            show_player: true,
            show_device_picker: true,
            show_master_volume: true,
            show_mic: true,
            show_mixer: true,
            show_perf_hud: false,
            hotkey_toggle: Hotkey::default_toggle(),
            hotkey_mic_mute: Hotkey::default_mic_mute(),
            hotkey_click_through: Hotkey::default_click_through(),
        }
    }
}

impl AppConfig {
    pub fn load() -> Self {
        let mut cfg = Self::default();
        let Some(path) = config_path() else {
            return cfg;
        };
        let Ok(content) = fs::read_to_string(path) else {
            return cfg;
        };

        for line in content.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((key, val)) = line.split_once('=') else {
                continue;
            };
            let key = key.trim();
            let val = val.trim();
            match key {
                "dock_edge" => {
                    cfg.dock_edge = DockEdge::from_str(val);
                }
                "style" => {
                    cfg.style = IslandStyle::from_str(val);
                }
                "lite_mode" => {
                    cfg.lite_mode = matches!(val, "1" | "true" | "yes");
                }
                "gaming_mode" => {
                    cfg.gaming_mode = matches!(val, "1" | "true" | "yes");
                }
                "lang" => {
                    cfg.lang = Language::from_str(val);
                }
                "monitor" => {
                    if !val.is_empty() {
                        cfg.monitor_device = Some(val.to_string());
                    }
                }
                "custom_x" => {
                    cfg.custom_x = val.parse::<f32>().ok().filter(|v| v.is_finite());
                }
                "custom_y" => {
                    cfg.custom_y = val.parse::<f32>().ok().filter(|v| v.is_finite());
                }
                "expanded_w" => {
                    if let Ok(v) = val.parse::<f32>() {
                        if v.is_finite() {
                            cfg.expanded_w = v.clamp(MIN_EXPANDED_W, MAX_EXPANDED_W);
                        }
                    }
                }
                "extra_h" => {
                    if let Ok(v) = val.parse::<f32>() {
                        if v.is_finite() {
                            cfg.extra_h = v.max(MIN_EXTRA_H);
                        }
                    }
                }
                "locked" => {
                    cfg.locked = matches!(val, "1" | "true" | "yes");
                }
                "mixer_open" => {
                    cfg.mixer_open = matches!(val, "1" | "true" | "yes");
                }
                "pinned_apps" => {
                    cfg.pinned_apps = val
                        .split(',')
                        .map(|s| s.trim().to_lowercase())
                        .filter(|s| !s.is_empty())
                        .collect();
                }
                "show_player" => cfg.show_player = matches!(val, "1" | "true" | "yes"),
                "show_device_picker" => cfg.show_device_picker = matches!(val, "1" | "true" | "yes"),
                "show_master_volume" => cfg.show_master_volume = matches!(val, "1" | "true" | "yes"),
                "show_mic" => cfg.show_mic = matches!(val, "1" | "true" | "yes"),
                "show_mixer" => cfg.show_mixer = matches!(val, "1" | "true" | "yes"),
                "show_perf_hud" => cfg.show_perf_hud = matches!(val, "1" | "true" | "yes"),
                "hotkey_toggle" => {
                    if let Some(hk) = Hotkey::parse(val) {
                        cfg.hotkey_toggle = hk;
                    }
                }
                "hotkey_mic_mute" => {
                    if let Some(hk) = Hotkey::parse(val) {
                        cfg.hotkey_mic_mute = hk;
                    }
                }
                "hotkey_click_through" => {
                    if let Some(hk) = Hotkey::parse(val) {
                        cfg.hotkey_click_through = hk;
                    }
                }
                _ => {}
            }
        }
        cfg
    }

    pub fn save(&self) {
        let Some(path) = config_path() else {
            return;
        };
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }

        let mut out = String::new();
        out.push_str(&format!("dock_edge={}\n", self.dock_edge.as_str()));
        out.push_str(&format!("style={}\n", self.style.as_str()));
        out.push_str(&format!(
            "lite_mode={}\n",
            if self.lite_mode { "true" } else { "false" }
        ));
        out.push_str(&format!(
            "gaming_mode={}\n",
            if self.gaming_mode { "true" } else { "false" }
        ));
        out.push_str(&format!("lang={}\n", self.lang.as_str()));
        if let Some(ref mon) = self.monitor_device {
            out.push_str(&format!("monitor={mon}\n"));
        }
        if let Some(x) = self.custom_x {
            out.push_str(&format!("custom_x={x:.1}\n"));
        }
        if let Some(y) = self.custom_y {
            out.push_str(&format!("custom_y={y:.1}\n"));
        }
        out.push_str(&format!("expanded_w={:.1}\n", self.expanded_w));
        out.push_str(&format!("extra_h={:.1}\n", self.extra_h));
        out.push_str(&format!("locked={}\n", if self.locked { "true" } else { "false" }));
        out.push_str(&format!(
            "mixer_open={}\n",
            if self.mixer_open { "true" } else { "false" }
        ));
        if !self.pinned_apps.is_empty() {
            out.push_str(&format!("pinned_apps={}\n", self.pinned_apps.join(",")));
        }
        let b = |v: bool| if v { "true" } else { "false" };
        out.push_str(&format!("show_player={}\n", b(self.show_player)));
        out.push_str(&format!("show_device_picker={}\n", b(self.show_device_picker)));
        out.push_str(&format!("show_master_volume={}\n", b(self.show_master_volume)));
        out.push_str(&format!("show_mic={}\n", b(self.show_mic)));
        out.push_str(&format!("show_mixer={}\n", b(self.show_mixer)));
        out.push_str(&format!("show_perf_hud={}\n", b(self.show_perf_hud)));
        out.push_str(&format!("hotkey_toggle={}\n", self.hotkey_toggle.format()));
        out.push_str(&format!("hotkey_mic_mute={}\n", self.hotkey_mic_mute.format()));
        out.push_str(&format!(
            "hotkey_click_through={}\n",
            self.hotkey_click_through.format()
        ));

        let _ = fs::write(path, out);
    }

    pub fn is_app_pinned(&self, name: &str) -> bool {
        let key = name.trim().to_lowercase();
        self.pinned_apps.iter().any(|p| p == &key)
    }

    /// Переключает закрепление приложения и возвращает новое состояние (`true` = закреплено).
    pub fn toggle_app_pin(&mut self, name: &str) -> bool {
        let key = name.trim().to_lowercase();
        if key.is_empty() {
            return false;
        }
        if let Some(pos) = self.pinned_apps.iter().position(|p| p == &key) {
            self.pinned_apps.remove(pos);
            self.save();
            false
        } else {
            self.pinned_apps.push(key);
            self.save();
            true
        }
    }

    pub fn reset(&mut self) {
        let pinned = std::mem::take(&mut self.pinned_apps);
        let lang = self.lang;
        *self = Self::default();
        self.pinned_apps = pinned;
        self.lang = lang;
        self.save();
    }
}

fn config_path() -> Option<PathBuf> {
    if let Ok(appdata) = env::var("APPDATA") {
        let mut p = PathBuf::from(appdata);
        p.push("WinIsland");
        p.push("config.ini");
        return Some(p);
    }
    let mut exe_dir = env::current_exe().ok()?;
    exe_dir.pop();
    exe_dir.push("win-island.ini");
    Some(exe_dir)
}
