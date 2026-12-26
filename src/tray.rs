use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

use crate::config::{DockEdge, IslandStyle, Language};
use crate::window::MonitorBounds;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ElementKind {
    Cover,
    Title,
    Equalizer,
    MediaControls,
    DevicePicker,
    MasterVolume,
    Mic,
    Mixer,
}

#[derive(Debug, Clone, Copy)]
pub struct VisibleElements {
    pub cover: bool,
    pub title: bool,
    pub equalizer: bool,
    pub media_controls: bool,
    pub device_picker: bool,
    pub master_volume: bool,
    pub mic: bool,
    pub mixer: bool,
}

pub enum TrayAction {
    ToggleVisibility,
    SetDockEdge(DockEdge),
    SetStyle(IslandStyle),
    SetLanguage(Language),
    SetMonitor(String),
    ToggleElement(ElementKind),
    ToggleLock,
    ResetLayout,
    ToggleAutostart,
    CheckOrInstallUpdate,
    Quit,
}

pub struct TrayHandles {
    pub icon: TrayIcon,
    pub toggle_item: MenuItem,
    pub style_menu: Submenu,
    pub style_matte: CheckMenuItem,
    pub style_transparent: CheckMenuItem,
    pub dock_menu: Submenu,
    pub dock_top: CheckMenuItem,
    pub dock_bottom: CheckMenuItem,
    pub dock_left: CheckMenuItem,
    pub dock_right: CheckMenuItem,
    pub elements_menu: Submenu,
    pub el_cover: CheckMenuItem,
    pub el_title: CheckMenuItem,
    pub el_equalizer: CheckMenuItem,
    pub el_media_controls: CheckMenuItem,
    pub el_device_picker: CheckMenuItem,
    pub el_master_volume: CheckMenuItem,
    pub el_mic: CheckMenuItem,
    pub el_mixer: CheckMenuItem,
    pub monitor_menu: Option<Submenu>,
    pub monitor_items: Vec<(String, CheckMenuItem)>,
    pub lock_item: CheckMenuItem,
    pub reset_item: MenuItem,
    pub lang_menu: Submenu,
    pub lang_en: CheckMenuItem,
    pub lang_ru: CheckMenuItem,
    pub autostart_item: CheckMenuItem,
    pub update_item: MenuItem,
    pub quit_item: MenuItem,
}

impl TrayHandles {
    pub fn set_dock_edge_checked(&self, edge: DockEdge) {
        self.dock_top.set_checked(edge == DockEdge::Top);
        self.dock_bottom.set_checked(edge == DockEdge::Bottom);
        self.dock_left.set_checked(edge == DockEdge::Left);
        self.dock_right.set_checked(edge == DockEdge::Right);
    }

    pub fn set_style_checked(&self, style: IslandStyle) {
        self.style_matte.set_checked(style == IslandStyle::Matte);
        self.style_transparent
            .set_checked(style == IslandStyle::Transparent);
    }

    pub fn set_language_checked(&self, lang: Language) {
        self.lang_en.set_checked(lang == Language::En);
        self.lang_ru.set_checked(lang == Language::Ru);
    }

    pub fn set_elements_checked(&self, el: VisibleElements) {
        self.el_cover.set_checked(el.cover);
        self.el_title.set_checked(el.title);
        self.el_equalizer.set_checked(el.equalizer);
        self.el_media_controls.set_checked(el.media_controls);
        self.el_device_picker.set_checked(el.device_picker);
        self.el_master_volume.set_checked(el.master_volume);
        self.el_mic.set_checked(el.mic);
        self.el_mixer.set_checked(el.mixer);
    }

    pub fn apply_language(&self, lang: Language, available_update_ver: Option<&str>) {
        self.set_language_checked(lang);
        match lang {
            Language::En => {
                self.toggle_item.set_text("Show / Hide (Alt+Shift+I)");
                self.style_menu.set_text("Island Style");
                self.style_matte.set_text("Matte (Acrylic)");
                self.style_transparent.set_text("Fully Transparent");
                self.dock_menu.set_text("Dock Edge");
                self.dock_top.set_text("Top");
                self.dock_bottom.set_text("Bottom");
                self.dock_left.set_text("Left");
                self.dock_right.set_text("Right");
                self.elements_menu.set_text("Visible Elements");
                self.el_cover.set_text("Cover Art");
                self.el_title.set_text("Track Title");
                self.el_equalizer.set_text("Mini Equalizer");
                self.el_media_controls.set_text("Media Controls");
                self.el_device_picker.set_text("Output Device Switcher");
                self.el_master_volume.set_text("Master Volume");
                self.el_mic.set_text("Microphone");
                self.el_mixer.set_text("App Mixer");
                if let Some(ref m) = self.monitor_menu {
                    m.set_text("Display (Extended)");
                }
                self.lock_item.set_text("Lock Position & Size");
                self.reset_item.set_text("Reset Position & Size");
                self.lang_menu.set_text("Language / Язык");
                self.autostart_item.set_text("Start with Windows");
                match available_update_ver {
                    Some(v) => self.update_item.set_text(format!("Update to {v} ●")),
                    None => self.update_item.set_text("Check for Updates"),
                }
                self.quit_item.set_text("Quit");
            }
            Language::Ru => {
                self.toggle_item.set_text("Показать / Скрыть (Alt+Shift+I)");
                self.style_menu.set_text("Стиль островка");
                self.style_matte.set_text("Матовый (Acrylic)");
                self.style_transparent.set_text("Полностью прозрачный");
                self.dock_menu.set_text("Закрепить у края");
                self.dock_top.set_text("Сверху");
                self.dock_bottom.set_text("Снизу");
                self.dock_left.set_text("Слева");
                self.dock_right.set_text("Справа");
                self.elements_menu.set_text("Элементы на островке");
                self.el_cover.set_text("Обложка трека");
                self.el_title.set_text("Название трека");
                self.el_equalizer.set_text("Мини-эквалайзер");
                self.el_media_controls.set_text("Кнопки плеера");
                self.el_device_picker.set_text("Выбор устройства вывода");
                self.el_master_volume.set_text("Общая громкость");
                self.el_mic.set_text("Микрофон");
                self.el_mixer.set_text("Микшер приложений");
                if let Some(ref m) = self.monitor_menu {
                    m.set_text("Монитор (расширенный)");
                }
                self.lock_item.set_text("Закрепить позицию и размер");
                self.reset_item.set_text("Сбросить позицию и размер");
                self.lang_menu.set_text("Язык / Language");
                self.autostart_item.set_text("Автозапуск");
                match available_update_ver {
                    Some(v) => self.update_item.set_text(format!("Обновить до {v} ●")),
                    None => self.update_item.set_text("Проверить обновления"),
                }
                self.quit_item.set_text("Выход");
            }
        }
    }

    pub fn set_monitor_checked(&self, device_name: &str) {
        for (dev, item) in &self.monitor_items {
            item.set_checked(dev.eq_ignore_ascii_case(device_name));
        }
    }

    pub fn set_update_available(&self, version: &str, lang: Language) {
        let label = match lang {
            Language::En => format!("Update to {version} ●"),
            Language::Ru => format!("Обновить до {version} ●"),
        };
        let tooltip = match lang {
            Language::En => format!("WinIsland — update {version} available"),
            Language::Ru => format!("WinIsland — доступно обновление {version}"),
        };
        self.update_item.set_text(label);
        if let Ok(badge_icon) = build_pill_icon(true) {
            let _ = self.icon.set_icon(Some(badge_icon));
        }
        let _ = self.icon.set_tooltip(Some(tooltip));
    }

    pub fn set_update_text(&self, text: &str) {
        self.update_item.set_text(text);
    }
}

/// Creates the system tray icon with submenus for style, dock edge, monitor, language, and updates.
pub fn init_tray<F>(
    autostart_enabled: bool,
    position_locked: bool,
    dock_edge: DockEdge,
    style: IslandStyle,
    lang: Language,
    elements: VisibleElements,
    monitors: &[MonitorBounds],
    active_monitor_device: &str,
    on_action: F,
) -> Result<TrayHandles, String>
where
    F: Fn(TrayAction) + Send + Sync + 'static,
{
    let menu = Menu::new();
    let en = lang == Language::En;

    let toggle_item = MenuItem::new(
        if en { "Show / Hide (Alt+Shift+I)" } else { "Показать / Скрыть (Alt+Shift+I)" },
        true,
        None,
    );

    let style_menu = Submenu::new(if en { "Island Style" } else { "Стиль островка" }, true);
    let style_matte = CheckMenuItem::new(
        if en { "Matte (Acrylic)" } else { "Матовый (Acrylic)" },
        true,
        style == IslandStyle::Matte,
        None,
    );
    let style_transparent = CheckMenuItem::new(
        if en { "Fully Transparent" } else { "Полностью прозрачный" },
        true,
        style == IslandStyle::Transparent,
        None,
    );
    style_menu.append(&style_matte).map_err(|e| e.to_string())?;
    style_menu
        .append(&style_transparent)
        .map_err(|e| e.to_string())?;

    let dock_menu = Submenu::new(if en { "Dock Edge" } else { "Закрепить у края" }, true);
    let dock_top = CheckMenuItem::new(if en { "Top" } else { "Сверху" }, true, dock_edge == DockEdge::Top, None);
    let dock_bottom = CheckMenuItem::new(if en { "Bottom" } else { "Снизу" }, true, dock_edge == DockEdge::Bottom, None);
    let dock_left = CheckMenuItem::new(if en { "Left" } else { "Слева" }, true, dock_edge == DockEdge::Left, None);
    let dock_right = CheckMenuItem::new(if en { "Right" } else { "Справа" }, true, dock_edge == DockEdge::Right, None);
    dock_menu.append(&dock_top).map_err(|e| e.to_string())?;
    dock_menu.append(&dock_bottom).map_err(|e| e.to_string())?;
    dock_menu.append(&dock_left).map_err(|e| e.to_string())?;
    dock_menu.append(&dock_right).map_err(|e| e.to_string())?;

    let elements_menu = Submenu::new(if en { "Visible Elements" } else { "Элементы на островке" }, true);
    let el_cover = CheckMenuItem::new(if en { "Cover Art" } else { "Обложка трека" }, true, elements.cover, None);
    let el_title = CheckMenuItem::new(if en { "Track Title" } else { "Название трека" }, true, elements.title, None);
    let el_equalizer = CheckMenuItem::new(if en { "Mini Equalizer" } else { "Мини-эквалайзер" }, true, elements.equalizer, None);
    let el_media_controls = CheckMenuItem::new(if en { "Media Controls" } else { "Кнопки плеера" }, true, elements.media_controls, None);
    let el_device_picker = CheckMenuItem::new(if en { "Output Device Switcher" } else { "Выбор устройства вывода" }, true, elements.device_picker, None);
    let el_master_volume = CheckMenuItem::new(if en { "Master Volume" } else { "Общая громкость" }, true, elements.master_volume, None);
    let el_mic = CheckMenuItem::new(if en { "Microphone" } else { "Микрофон" }, true, elements.mic, None);
    let el_mixer = CheckMenuItem::new(if en { "App Mixer" } else { "Микшер приложений" }, true, elements.mixer, None);
    elements_menu.append(&el_cover).map_err(|e| e.to_string())?;
    elements_menu.append(&el_title).map_err(|e| e.to_string())?;
    elements_menu.append(&el_equalizer).map_err(|e| e.to_string())?;
    elements_menu.append(&el_media_controls).map_err(|e| e.to_string())?;
    elements_menu.append(&PredefinedMenuItem::separator()).map_err(|e| e.to_string())?;
    elements_menu.append(&el_device_picker).map_err(|e| e.to_string())?;
    elements_menu.append(&el_master_volume).map_err(|e| e.to_string())?;
    elements_menu.append(&el_mic).map_err(|e| e.to_string())?;
    elements_menu.append(&el_mixer).map_err(|e| e.to_string())?;

    let mut monitor_items: Vec<(String, CheckMenuItem)> = Vec::new();
    let mut monitor_ids: Vec<(tray_icon::menu::MenuId, String)> = Vec::new();
    let monitor_menu = if monitors.len() > 1 {
        let sub = Submenu::new(
            if en { "Display (Extended)" } else { "Монитор (расширенный)" },
            true,
        );
        for m in monitors {
            let checked = m.device_name.eq_ignore_ascii_case(active_monitor_device);
            let item = CheckMenuItem::new(&m.label, true, checked, None);
            sub.append(&item).map_err(|e| e.to_string())?;
            monitor_ids.push((item.id().clone(), m.device_name.clone()));
            monitor_items.push((m.device_name.clone(), item));
        }
        Some(sub)
    } else {
        None
    };

    let lock_item = CheckMenuItem::new(
        if en { "Lock Position & Size" } else { "Закрепить позицию и размер" },
        true,
        position_locked,
        None,
    );
    let reset_item = MenuItem::new(
        if en { "Reset Position & Size" } else { "Сбросить позицию и размер" },
        true,
        None,
    );

    let lang_menu = Submenu::new(if en { "Language / Язык" } else { "Язык / Language" }, true);
    let lang_en = CheckMenuItem::new("English", true, lang == Language::En, None);
    let lang_ru = CheckMenuItem::new("Русский", true, lang == Language::Ru, None);
    lang_menu.append(&lang_en).map_err(|e| e.to_string())?;
    lang_menu.append(&lang_ru).map_err(|e| e.to_string())?;

    let separator_top = PredefinedMenuItem::separator();
    let autostart_item = CheckMenuItem::new(
        if en { "Start with Windows" } else { "Автозапуск" },
        true,
        autostart_enabled,
        None,
    );
    let update_item = MenuItem::new(
        if en { "Check for Updates" } else { "Проверить обновления" },
        true,
        None,
    );
    let separator = PredefinedMenuItem::separator();
    let quit_item = MenuItem::new(if en { "Quit" } else { "Выход" }, true, None);

    menu.append(&toggle_item).map_err(|e| e.to_string())?;
    menu.append(&style_menu).map_err(|e| e.to_string())?;
    menu.append(&elements_menu).map_err(|e| e.to_string())?;
    menu.append(&dock_menu).map_err(|e| e.to_string())?;
    if let Some(ref sub) = monitor_menu {
        menu.append(sub).map_err(|e| e.to_string())?;
    }
    menu.append(&lock_item).map_err(|e| e.to_string())?;
    menu.append(&reset_item).map_err(|e| e.to_string())?;
    menu.append(&lang_menu).map_err(|e| e.to_string())?;
    menu.append(&separator_top).map_err(|e| e.to_string())?;
    menu.append(&autostart_item).map_err(|e| e.to_string())?;
    menu.append(&update_item).map_err(|e| e.to_string())?;
    menu.append(&separator).map_err(|e| e.to_string())?;
    menu.append(&quit_item).map_err(|e| e.to_string())?;

    let toggle_id = toggle_item.id().clone();
    let matte_id = style_matte.id().clone();
    let trans_id = style_transparent.id().clone();
    let top_id = dock_top.id().clone();
    let bottom_id = dock_bottom.id().clone();
    let left_id = dock_left.id().clone();
    let right_id = dock_right.id().clone();
    let lock_id = lock_item.id().clone();
    let reset_id = reset_item.id().clone();
    let lang_en_id = lang_en.id().clone();
    let lang_ru_id = lang_ru.id().clone();
    let el_cover_id = el_cover.id().clone();
    let el_title_id = el_title.id().clone();
    let el_eq_id = el_equalizer.id().clone();
    let el_media_id = el_media_controls.id().clone();
    let el_dev_id = el_device_picker.id().clone();
    let el_master_id = el_master_volume.id().clone();
    let el_mic_id = el_mic.id().clone();
    let el_mixer_id = el_mixer.id().clone();
    let autostart_id = autostart_item.id().clone();
    let update_id = update_item.id().clone();
    let quit_id = quit_item.id().clone();

    MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |event: MenuEvent| {
        if event.id == quit_id {
            on_action(TrayAction::Quit);
        } else if event.id == autostart_id {
            on_action(TrayAction::ToggleAutostart);
        } else if event.id == update_id {
            on_action(TrayAction::CheckOrInstallUpdate);
        } else if event.id == lang_en_id {
            on_action(TrayAction::SetLanguage(Language::En));
        } else if event.id == lang_ru_id {
            on_action(TrayAction::SetLanguage(Language::Ru));
        } else if event.id == el_cover_id {
            on_action(TrayAction::ToggleElement(ElementKind::Cover));
        } else if event.id == el_title_id {
            on_action(TrayAction::ToggleElement(ElementKind::Title));
        } else if event.id == el_eq_id {
            on_action(TrayAction::ToggleElement(ElementKind::Equalizer));
        } else if event.id == el_media_id {
            on_action(TrayAction::ToggleElement(ElementKind::MediaControls));
        } else if event.id == el_dev_id {
            on_action(TrayAction::ToggleElement(ElementKind::DevicePicker));
        } else if event.id == el_master_id {
            on_action(TrayAction::ToggleElement(ElementKind::MasterVolume));
        } else if event.id == el_mic_id {
            on_action(TrayAction::ToggleElement(ElementKind::Mic));
        } else if event.id == el_mixer_id {
            on_action(TrayAction::ToggleElement(ElementKind::Mixer));
        } else if event.id == toggle_id {
            on_action(TrayAction::ToggleVisibility);
        } else if event.id == matte_id {
            on_action(TrayAction::SetStyle(IslandStyle::Matte));
        } else if event.id == trans_id {
            on_action(TrayAction::SetStyle(IslandStyle::Transparent));
        } else if event.id == top_id {
            on_action(TrayAction::SetDockEdge(DockEdge::Top));
        } else if event.id == bottom_id {
            on_action(TrayAction::SetDockEdge(DockEdge::Bottom));
        } else if event.id == left_id {
            on_action(TrayAction::SetDockEdge(DockEdge::Left));
        } else if event.id == right_id {
            on_action(TrayAction::SetDockEdge(DockEdge::Right));
        } else if event.id == lock_id {
            on_action(TrayAction::ToggleLock);
        } else if event.id == reset_id {
            on_action(TrayAction::ResetLayout);
        } else if let Some((_, dev)) = monitor_ids.iter().find(|(id, _)| *id == event.id) {
            on_action(TrayAction::SetMonitor(dev.clone()));
        }
    })));

    let icon = build_pill_icon(false)?;

    let tray = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_tooltip("WinIsland — Dynamic Island")
        .with_icon(icon)
        .build()
        .map_err(|e| e.to_string())?;

    Ok(TrayHandles {
        icon: tray,
        toggle_item,
        style_menu,
        style_matte,
        style_transparent,
        dock_menu,
        dock_top,
        dock_bottom,
        dock_left,
        dock_right,
        elements_menu,
        el_cover,
        el_title,
        el_equalizer,
        el_media_controls,
        el_device_picker,
        el_master_volume,
        el_mic,
        el_mixer,
        monitor_menu,
        monitor_items,
        lock_item,
        reset_item,
        lang_menu,
        lang_en,
        lang_ru,
        autostart_item,
        update_item,
        quit_item,
    })
}

/// Generates a crisp 32x32 RGBA pill icon. When `has_update == true`, draws a small orange dot badge.
fn build_pill_icon(has_update: bool) -> Result<Icon, String> {
    const SIZE: u32 = 32;
    let mut rgba = vec![0u8; (SIZE * SIZE * 4) as usize];

    for y in 0..SIZE {
        for x in 0..SIZE {
            let fx = x as f32 + 0.5;
            let fy = y as f32 + 0.5;

            let dx = (fx - 16.0).abs() - 7.0;
            let dy = (fy - 16.0).abs();
            let dist = dx.max(0.0).hypot(dy) + dx.min(0.0) - 7.0;

            let idx = ((y * SIZE + x) * 4) as usize;
            if dist <= 0.5 {
                let edge_alpha = (0.5 - dist).clamp(0.0, 1.0);
                let is_border = dist > -1.3;

                let dot_dist = (fx - 22.0).hypot(fy - 16.0) - 2.3;
                let art_dist = (fx - 10.0).hypot(fy - 16.0) - 2.6;

                let (r, g, b) = if dot_dist <= 0.0 {
                    (108, 229, 165)
                } else if art_dist <= 0.0 {
                    (235, 235, 245)
                } else if is_border {
                    (96, 96, 110)
                } else {
                    (22, 22, 28)
                };

                rgba[idx] = r;
                rgba[idx + 1] = g;
                rgba[idx + 2] = b;
                rgba[idx + 3] = (edge_alpha * 255.0).round() as u8;
            }

            if has_update {
                let badge_dist = (fx - 25.5).hypot(fy - 6.5);
                if badge_dist <= 5.5 {
                    let (r, g, b, a) = if badge_dist <= 4.1 {
                        (255, 149, 0, 255u8)
                    } else {
                        let outline_a = ((5.5 - badge_dist) / 1.4).clamp(0.0, 1.0);
                        (18, 18, 24, (outline_a * 255.0).round() as u8)
                    };
                    let sa = a as f32 / 255.0;
                    let da = rgba[idx + 3] as f32 / 255.0;
                    let out_a = sa + da * (1.0 - sa);
                    if out_a > 0.001 {
                        rgba[idx] = ((r as f32 * sa + rgba[idx] as f32 * da * (1.0 - sa)) / out_a)
                            .round() as u8;
                        rgba[idx + 1] =
                            ((g as f32 * sa + rgba[idx + 1] as f32 * da * (1.0 - sa)) / out_a)
                                .round() as u8;
                        rgba[idx + 2] =
                            ((b as f32 * sa + rgba[idx + 2] as f32 * da * (1.0 - sa)) / out_a)
                                .round() as u8;
                        rgba[idx + 3] = (out_a * 255.0).round() as u8;
                    }
                }
            }
        }
    }

    Icon::from_rgba(rgba, SIZE, SIZE).map_err(|e| e.to_string())
}
