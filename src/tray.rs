use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

use crate::config::{DockEdge, IslandStyle};
use crate::window::MonitorBounds;

pub enum TrayAction {
    ToggleVisibility,
    SetDockEdge(DockEdge),
    SetStyle(IslandStyle),
    SetMonitor(String),
    ToggleLock,
    ResetLayout,
    ToggleAutostart,
    CheckOrInstallUpdate,
    Quit,
}

pub struct TrayHandles {
    pub icon: TrayIcon,
    pub autostart_item: CheckMenuItem,
    pub update_item: MenuItem,
    pub lock_item: CheckMenuItem,
    pub dock_top: CheckMenuItem,
    pub dock_bottom: CheckMenuItem,
    pub dock_left: CheckMenuItem,
    pub dock_right: CheckMenuItem,
    pub style_matte: CheckMenuItem,
    pub style_transparent: CheckMenuItem,
    pub monitor_items: Vec<(String, CheckMenuItem)>,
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

    pub fn set_monitor_checked(&self, device_name: &str) {
        for (dev, item) in &self.monitor_items {
            item.set_checked(dev.eq_ignore_ascii_case(device_name));
        }
    }

    pub fn set_update_available(&self, version: &str) {
        self.update_item
            .set_text(format!("Обновить до {version} ●"));
        if let Ok(badge_icon) = build_pill_icon(true) {
            let _ = self.icon.set_icon(Some(badge_icon));
        }
        let _ = self
            .icon
            .set_tooltip(Some(format!("WinIsland — доступно обновление {version}")));
    }

    pub fn set_update_text(&self, text: &str) {
        self.update_item.set_text(text);
    }
}

/// Создаёт иконку в системном трее с подменю выбора края экрана, стиля, монитора и пунктов управления.
pub fn init_tray<F>(
    autostart_enabled: bool,
    position_locked: bool,
    dock_edge: DockEdge,
    style: IslandStyle,
    monitors: &[MonitorBounds],
    active_monitor_device: &str,
    on_action: F,
) -> Result<TrayHandles, String>
where
    F: Fn(TrayAction) + Send + Sync + 'static,
{
    let menu = Menu::new();

    let toggle_item = MenuItem::new("Показать / Скрыть (Alt+Shift+I)", true, None);

    let style_menu = Submenu::new("Стиль островка", true);
    let style_matte = CheckMenuItem::new("Матовый (Acrylic)", true, style == IslandStyle::Matte, None);
    let style_transparent = CheckMenuItem::new(
        "Полностью прозрачный",
        true,
        style == IslandStyle::Transparent,
        None,
    );
    style_menu.append(&style_matte).map_err(|e| e.to_string())?;
    style_menu
        .append(&style_transparent)
        .map_err(|e| e.to_string())?;

    let dock_menu = Submenu::new("Закрепить у края", true);
    let dock_top = CheckMenuItem::new("Сверху", true, dock_edge == DockEdge::Top, None);
    let dock_bottom = CheckMenuItem::new("Снизу", true, dock_edge == DockEdge::Bottom, None);
    let dock_left = CheckMenuItem::new("Слева", true, dock_edge == DockEdge::Left, None);
    let dock_right = CheckMenuItem::new("Справа", true, dock_edge == DockEdge::Right, None);
    dock_menu.append(&dock_top).map_err(|e| e.to_string())?;
    dock_menu.append(&dock_bottom).map_err(|e| e.to_string())?;
    dock_menu.append(&dock_left).map_err(|e| e.to_string())?;
    dock_menu.append(&dock_right).map_err(|e| e.to_string())?;

    let mut monitor_items: Vec<(String, CheckMenuItem)> = Vec::new();
    let mut monitor_ids: Vec<(tray_icon::menu::MenuId, String)> = Vec::new();
    let monitor_menu = if monitors.len() > 1 {
        let sub = Submenu::new("Монитор (расширенный)", true);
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

    let lock_item = CheckMenuItem::new("Закрепить позицию и размер", true, position_locked, None);
    let reset_item = MenuItem::new("Сбросить позицию и размер", true, None);
    let separator_top = PredefinedMenuItem::separator();
    let autostart_item = CheckMenuItem::new("Автозапуск", true, autostart_enabled, None);
    let update_item = MenuItem::new("Проверить обновления", true, None);
    let separator = PredefinedMenuItem::separator();
    let quit_item = MenuItem::new("Выход", true, None);

    menu.append(&toggle_item).map_err(|e| e.to_string())?;
    menu.append(&style_menu).map_err(|e| e.to_string())?;
    menu.append(&dock_menu).map_err(|e| e.to_string())?;
    if let Some(ref sub) = monitor_menu {
        menu.append(sub).map_err(|e| e.to_string())?;
    }
    menu.append(&lock_item).map_err(|e| e.to_string())?;
    menu.append(&reset_item).map_err(|e| e.to_string())?;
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
        autostart_item,
        update_item,
        lock_item,
        dock_top,
        dock_bottom,
        dock_left,
        dock_right,
        style_matte,
        style_transparent,
        monitor_items,
    })
}

/// Процедурно генерирует аккуратную 32×32 RGBA-иконку «островка» без внешних файлов.
/// При `has_update == true` добавляет маленькую оранжевую точку в правом верхнем углу.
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

            // Маленькая оранжевая точка-бейдж о доступном обновлении в правом верхнем углу
            if has_update {
                let badge_dist = (fx - 25.5).hypot(fy - 6.5);
                if badge_dist <= 5.5 {
                    let (r, g, b, a) = if badge_dist <= 4.1 {
                        (255, 149, 0, 255u8) // яркий оранжевый
                    } else {
                        let outline_a = ((5.5 - badge_dist) / 1.4).clamp(0.0, 1.0);
                        (18, 18, 24, (outline_a * 255.0).round() as u8) // тёмный контур для контраста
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
