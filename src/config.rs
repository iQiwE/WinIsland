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

#[derive(Debug, Clone)]
pub struct AppConfig {
    /// Край экрана, к которому прикреплён островок.
    pub dock_edge: DockEdge,
    /// Стиль островка: матовый или прозрачный.
    pub style: IslandStyle,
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
    pub show_cover: bool,
    pub show_title: bool,
    pub show_equalizer: bool,
    pub show_media_controls: bool,
    pub show_device_picker: bool,
    pub show_master_volume: bool,
    pub show_mic: bool,
    pub show_mixer: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            dock_edge: DockEdge::Top,
            style: IslandStyle::Matte,
            lang: Language::En,
            monitor_device: None,
            custom_x: None,
            custom_y: None,
            expanded_w: DEFAULT_EXPANDED_W,
            extra_h: 0.0,
            locked: false,
            mixer_open: false,
            pinned_apps: Vec::new(),
            show_cover: true,
            show_title: true,
            show_equalizer: true,
            show_media_controls: true,
            show_device_picker: true,
            show_master_volume: true,
            show_mic: true,
            show_mixer: true,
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
                "show_cover" => cfg.show_cover = matches!(val, "1" | "true" | "yes"),
                "show_title" => cfg.show_title = matches!(val, "1" | "true" | "yes"),
                "show_equalizer" => cfg.show_equalizer = matches!(val, "1" | "true" | "yes"),
                "show_media_controls" => cfg.show_media_controls = matches!(val, "1" | "true" | "yes"),
                "show_device_picker" => cfg.show_device_picker = matches!(val, "1" | "true" | "yes"),
                "show_master_volume" => cfg.show_master_volume = matches!(val, "1" | "true" | "yes"),
                "show_mic" => cfg.show_mic = matches!(val, "1" | "true" | "yes"),
                "show_mixer" => cfg.show_mixer = matches!(val, "1" | "true" | "yes"),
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
        out.push_str(&format!("show_cover={}\n", b(self.show_cover)));
        out.push_str(&format!("show_title={}\n", b(self.show_title)));
        out.push_str(&format!("show_equalizer={}\n", b(self.show_equalizer)));
        out.push_str(&format!("show_media_controls={}\n", b(self.show_media_controls)));
        out.push_str(&format!("show_device_picker={}\n", b(self.show_device_picker)));
        out.push_str(&format!("show_master_volume={}\n", b(self.show_master_volume)));
        out.push_str(&format!("show_mic={}\n", b(self.show_mic)));
        out.push_str(&format!("show_mixer={}\n", b(self.show_mixer)));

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
