use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

use crate::config::Language;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ElementKind {
    Player,
    DevicePicker,
    MasterVolume,
    Mic,
    Mixer,
    PerfHud,
}

#[derive(Debug, Clone, Copy)]
pub struct VisibleElements {
    pub player: bool,
    pub device_picker: bool,
    pub master_volume: bool,
    pub mic: bool,
    pub mixer: bool,
    pub perf_hud: bool,
}

pub enum TrayAction {
    ToggleVisibility,
    ToggleLock,
    ToggleClickThrough,
    OpenSettings,
    CheckOrInstallUpdate,
    Quit,
}

pub struct TrayHandles {
    pub icon: TrayIcon,
    pub toggle_item: MenuItem,
    pub lock_item: CheckMenuItem,
    pub click_through_item: CheckMenuItem,
    pub settings_item: MenuItem,
    pub update_item: MenuItem,
    pub quit_item: MenuItem,
}

impl TrayHandles {
    pub fn set_click_through_checked(&self, enabled: bool) {
        self.click_through_item.set_checked(enabled);
    }

    pub fn set_click_through_label(&self, lang: Language, hotkey: &str) {
        let label = match lang {
            Language::En => format!("Click-Through ({hotkey})"),
            Language::Ru => format!("Сквозной клик ({hotkey})"),
        };
        self.click_through_item.set_text(label);
    }

    pub fn set_toggle_label(&self, lang: Language, hotkey: &str) {
        let label = match lang {
            Language::En => format!("Show / Hide ({hotkey})"),
            Language::Ru => format!("Показать / Скрыть ({hotkey})"),
        };
        self.toggle_item.set_text(label);
    }

    pub fn apply_language(
        &self,
        lang: Language,
        toggle_hotkey: &str,
        click_through_hotkey: &str,
        available_update_ver: Option<&str>,
    ) {
        self.set_toggle_label(lang, toggle_hotkey);
        self.set_click_through_label(lang, click_through_hotkey);
        match lang {
            Language::En => {
                self.lock_item.set_text("Lock Position && Size");
                self.settings_item.set_text("Settings...");
                match available_update_ver {
                    Some(v) => self.update_item.set_text(format!("Update to {v} ●")),
                    None => self.update_item.set_text("Check for Updates"),
                }
                self.quit_item.set_text("Quit");
            }
            Language::Ru => {
                self.lock_item.set_text("Закрепить позицию и размер");
                self.settings_item.set_text("Настройки...");
                match available_update_ver {
                    Some(v) => self.update_item.set_text(format!("Обновить до {v} ●")),
                    None => self.update_item.set_text("Проверить обновления"),
                }
                self.quit_item.set_text("Выход");
            }
        }
    }

    pub fn set_update_available(&self, lang: Language, version: &str) {
        let (label, tooltip) = match lang {
            Language::En => (
                format!("Update to {version} ●"),
                format!("WinIsland — Update available: {version}"),
            ),
            Language::Ru => (
                format!("Обновить до {version} ●"),
                format!("WinIsland — Доступно обновление: {version}"),
            ),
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

/// Minimal, clean system tray menu — all configuration lives in the Settings window.
pub fn init_tray<F>(
    position_locked: bool,
    lang: Language,
    toggle_hotkey: &str,
    click_through_hotkey: &str,
    on_action: F,
) -> Result<TrayHandles, String>
where
    F: Fn(TrayAction) + Send + Sync + 'static,
{
    let menu = Menu::new();
    let en = lang == Language::En;

    let toggle_item = MenuItem::new(
        if en {
            format!("Show / Hide ({toggle_hotkey})")
        } else {
            format!("Показать / Скрыть ({toggle_hotkey})")
        },
        true,
        None,
    );
    let lock_item = CheckMenuItem::new(
        if en {
            "Lock Position && Size"
        } else {
            "Закрепить позицию и размер"
        },
        true,
        position_locked,
        None,
    );
    let click_through_item = CheckMenuItem::new(
        if en {
            format!("Click-Through ({click_through_hotkey})")
        } else {
            format!("Сквозной клик ({click_through_hotkey})")
        },
        true,
        false,
        None,
    );
    let settings_item = MenuItem::new(
        if en { "Settings..." } else { "Настройки..." },
        true,
        None,
    );
    let sep_mid = PredefinedMenuItem::separator();
    let update_item = MenuItem::new(
        if en {
            "Check for Updates"
        } else {
            "Проверить обновления"
        },
        true,
        None,
    );
    let sep_bot = PredefinedMenuItem::separator();
    let quit_item = MenuItem::new(if en { "Quit" } else { "Выход" }, true, None);

    menu.append(&toggle_item).map_err(|e| e.to_string())?;
    menu.append(&lock_item).map_err(|e| e.to_string())?;
    menu.append(&click_through_item).map_err(|e| e.to_string())?;
    menu.append(&settings_item).map_err(|e| e.to_string())?;
    menu.append(&sep_mid).map_err(|e| e.to_string())?;
    menu.append(&update_item).map_err(|e| e.to_string())?;
    menu.append(&sep_bot).map_err(|e| e.to_string())?;
    menu.append(&quit_item).map_err(|e| e.to_string())?;

    let toggle_id = toggle_item.id().clone();
    let lock_id = lock_item.id().clone();
    let click_through_id = click_through_item.id().clone();
    let settings_id = settings_item.id().clone();
    let update_id = update_item.id().clone();
    let quit_id = quit_item.id().clone();

    MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |event: MenuEvent| {
        if event.id == quit_id {
            on_action(TrayAction::Quit);
        } else if event.id == update_id {
            on_action(TrayAction::CheckOrInstallUpdate);
        } else if event.id == settings_id {
            on_action(TrayAction::OpenSettings);
        } else if event.id == toggle_id {
            on_action(TrayAction::ToggleVisibility);
        } else if event.id == lock_id {
            on_action(TrayAction::ToggleLock);
        } else if event.id == click_through_id {
            on_action(TrayAction::ToggleClickThrough);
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
        lock_item,
        click_through_item,
        settings_item,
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
