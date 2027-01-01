#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod autostart;
mod config;
mod media;
mod mixer;
mod sysmon;
mod tray;
mod updater;
mod window;

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use config::{
    AppConfig, DockEdge, Hotkey, IslandStyle, Language, DEFAULT_EXPANDED_W, MAX_EXPANDED_W,
    MIN_EXPANDED_W, MIN_EXTRA_H,
};
use media::{CoverUpdate, MediaController, MediaUpdate};
use mixer::{AppSessionSnapshot, MixerController, MixerSnapshot};
use slint::winit_030::winit::event::WindowEvent;
use slint::winit_030::{EventResult, WinitWindowAccessor};
use slint::{
    ComponentHandle, Image, Model, Rgba8Pixel, SharedPixelBuffer, Timer, TimerMode, VecModel, Weak,
};
use tray::{ElementKind, TrayAction, TrayHandles, VisibleElements};
use updater::UpdateInfo;
use window::{BackdropKind, MonitorBounds};
use windows::Win32::Foundation::HWND;

slint::include_modules!();

const COLLAPSED_BASE_W: f32 = 248.0;
const COLLAPSED_H: f32 = 40.0;
const VPILL_W: f32 = 40.0;
const VPILL_H: f32 = 120.0;
const EDGE_MARGIN_LOGICAL: f32 = 8.0;

const APP_ACTIVE_OPACITY: f32 = 0.0;
const DESKTOP_OPACITY: f32 = 1.0;

const DRAG_THRESHOLD_PX: f32 = 4.0;
const SNAP_EDGE_THRESHOLD_PX: f32 = 100.0;

fn detect_nearest_edge(cx: f32, cy: f32, mon_w: f32, mon_h: f32, threshold: f32) -> Option<DockEdge> {
    let candidates = [
        (DockEdge::Top, cy.max(0.0)),
        (DockEdge::Bottom, (mon_h - cy).max(0.0)),
        (DockEdge::Left, cx.max(0.0)),
        (DockEdge::Right, (mon_w - cx).max(0.0)),
    ];
    candidates
        .into_iter()
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .filter(|(_, dist)| *dist <= threshold)
        .map(|(edge, _)| edge)
}

const SPRING_STIFFNESS: f32 = 320.0;
const SPRING_DAMPING: f32 = 26.0;
const FRAME_DT: f32 = 1.0 / 60.0;

const COLLAPSE_GRACE_MS: u64 = 280;
const PAUSE_HIDE_DELAY_MS: u64 = 1800;
const IDLE_FACES: &[&str] = &[
    "#_#", "$_$", "@_@", "*_*", "-_-", "^_^", "o_O", "x_x", "~_~", ">_<", "0_0", "=_=", "._.",
    "T_T", "U_U", "O_O", "+_+", "%_%",
];

fn next_idle_face_idx(prev: usize) -> usize {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos() as usize)
        .unwrap_or(1);
    let len = IDLE_FACES.len();
    let candidate = nanos % len;
    if candidate == prev {
        (candidate + 1) % len
    } else {
        candidate
    }
}
const INDICATOR_HIGHLIGHT_MS: u64 = 5000;
const MIXER_POLL_MS: u64 = 1000;
const PERF_HUD_POLL_MS: u64 = 2000;
const EDGE_SENSOR_MS: u64 = 120;
const EDGE_HALF_SPAN_LOGICAL: f32 = 110.0;
const EDGE_THICKNESS_PX: i32 = 3;
const EDGE_DWELL_TICKS: u8 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Visibility {
    Hidden,
    Showing,
    Visible,
    Hiding,
}

#[derive(Debug, Clone, Copy)]
struct DragSession {
    start_cursor_x: f32,
    start_cursor_y: f32,
    start_win_x: f32,
    start_win_y: f32,
    moved: bool,
}

#[derive(Debug, Clone, Copy)]
struct ResizeSession {
    start_cursor_x: f32,
    start_cursor_y: f32,
    start_expanded_w: f32,
    start_extra_h: f32,
}

struct SpringValue {
    value: f32,
    velocity: f32,
    target: f32,
}

impl SpringValue {
    fn new(initial: f32) -> Self {
        Self {
            value: initial,
            velocity: 0.0,
            target: initial,
        }
    }

    fn snap(&mut self, val: f32) {
        self.value = val;
        self.target = val;
        self.velocity = 0.0;
    }

    fn step(&mut self, dt: f32, eps_pos: f32, eps_vel: f32) -> bool {
        let force = (self.target - self.value) * SPRING_STIFFNESS;
        let damping = self.velocity * SPRING_DAMPING;
        let accel = force - damping;
        self.velocity += accel * dt;
        self.value += self.velocity * dt;

        if (self.target - self.value).abs() < eps_pos && self.velocity.abs() < eps_vel {
            self.value = self.target;
            self.velocity = 0.0;
            true
        } else {
            false
        }
    }
}

struct IslandState {
    hwnd: Option<HWND>,
    indicator_hwnd: Option<HWND>,
    indicator_highlight: bool,
    backdrop: BackdropKind,
    backdrop_enabled: bool,
    last_anim_tick: Option<Instant>,
    scale_factor: f32,
    use_pill_region: bool,
    corner_radius: f32,

    monitors: Vec<MonitorBounds>,
    active_monitor: MonitorBounds,

    cfg: AppConfig,
    visibility: Visibility,
    is_playing: bool,
    has_active_audio: bool,
    app_in_foreground: bool,
    fullscreen_active: bool,
    click_through: bool,
    hud_pair_idx: i32,
    hud_tick_count: u8,
    idle_face_idx: usize,
    expanded: bool,
    pinned: bool,
    hovered: bool,
    device_menu_open: bool,
    selected_device_id: String,
    device_count: usize,
    app_count: usize,
    pinned_count: usize,
    last_apps: Vec<AppSessionSnapshot>,
    edge_dwell_ticks: u8,

    drag: Option<DragSession>,
    resize: Option<ResizeSession>,

    available_update: Option<UpdateInfo>,
    update_busy: bool,

    progress: SpringValue,
    width: SpringValue,
    height: SpringValue,
    x_pos: SpringValue,
    y_pos: SpringValue,
    opacity: SpringValue,
    chrome_opacity: SpringValue,

    anim_timer: Timer,
    collapse_timer: Timer,
    pause_hide_timer: Timer,
    mixer_poll_timer: Timer,
    perf_hud_timer: Timer,
    edge_sensor_timer: Timer,
    indicator_timer: Timer,
    update_init_timer: Timer,
    update_poll_timer: Timer,
    sysmon: sysmon::SysMonitor,
    update_reset_timer: Timer,
}

impl IslandState {
    fn new(cfg: AppConfig, monitors: Vec<MonitorBounds>, active_monitor: MonitorBounds) -> Self {
        let (cw, ch) = Self::collapsed_size(&cfg);
        Self {
            hwnd: None,
            indicator_hwnd: None,
            indicator_highlight: false,
            backdrop: BackdropKind::Win11Acrylic,
            backdrop_enabled: true,
            last_anim_tick: None,
            scale_factor: 1.0,
            use_pill_region: false,
            corner_radius: 8.0,

            monitors,
            active_monitor,

            cfg,
            visibility: Visibility::Hidden,
            is_playing: false,
            has_active_audio: false,
            app_in_foreground: false,
            fullscreen_active: false,
            click_through: false,
            hud_pair_idx: 0,
            hud_tick_count: 0,
            idle_face_idx: next_idle_face_idx(usize::MAX),
            expanded: false,
            pinned: false,
            hovered: false,
            device_menu_open: false,
            selected_device_id: String::new(),
            device_count: 0,
            app_count: 0,
            pinned_count: 0,
            last_apps: Vec::new(),
            edge_dwell_ticks: 0,

            drag: None,
            resize: None,

            available_update: None,
            update_busy: false,

            progress: SpringValue::new(0.0),
            width: SpringValue::new(cw),
            height: SpringValue::new(ch),
            x_pos: SpringValue::new(0.0),
            y_pos: SpringValue::new(EDGE_MARGIN_LOGICAL),
            opacity: SpringValue::new(0.0),
            chrome_opacity: SpringValue::new(1.0),

            anim_timer: Timer::default(),
            collapse_timer: Timer::default(),
            pause_hide_timer: Timer::default(),
            mixer_poll_timer: Timer::default(),
            perf_hud_timer: Timer::default(),
            edge_sensor_timer: Timer::default(),
            indicator_timer: Timer::default(),
            update_init_timer: Timer::default(),
            update_poll_timer: Timer::default(),
            sysmon: sysmon::SysMonitor::new(),
            update_reset_timer: Timer::default(),
        }
    }

    fn collapsed_size(cfg: &AppConfig) -> (f32, f32) {
        if cfg.dock_edge.is_vertical() {
            (VPILL_W, VPILL_H)
        } else {
            let ratio = cfg.expanded_w / DEFAULT_EXPANDED_W;
            ((COLLAPSED_BASE_W * ratio).clamp(190.0, 360.0), COLLAPSED_H)
        }
    }

    fn visible_elements(&self) -> VisibleElements {
        VisibleElements {
            player: self.cfg.show_player,
            device_picker: self.cfg.show_device_picker,
            master_volume: self.cfg.show_master_volume,
            mic: self.cfg.show_mic,
            mixer: self.cfg.show_mixer,
            perf_hud: self.cfg.show_perf_hud,
        }
    }

    fn target_expanded_h(&self) -> f32 {
        let mut h = 92.0; // style/monitor row + mixer/dock header + paddings
        if self.cfg.show_perf_hud {
            h += 52.0;
        }
        if self.cfg.show_player {
            h += 70.0; // cover/title/controls + divider
        }
        if self.cfg.show_device_picker {
            h += 32.0;
            if self.device_menu_open {
                h += (self.device_count.min(5) as f32) * 26.0;
            }
        }
        if self.cfg.show_master_volume {
            h += 34.0;
        }
        if self.cfg.show_mic {
            h += 34.0;
        }
        if self.cfg.show_mixer {
            if self.cfg.mixer_open {
                h += if self.app_count == 0 {
                    36.0
                } else {
                    (self.app_count.min(6) as f32) * 32.0 + 4.0
                };
            } else if self.pinned_count > 0 {
                h += (self.pinned_count.min(6) as f32) * 32.0;
            }
        }
        (h + self.cfg.extra_h).max(104.0)
    }

    fn target_size(&self) -> (f32, f32) {
        if self.expanded {
            (self.cfg.expanded_w, self.target_expanded_h())
        } else {
            Self::collapsed_size(&self.cfg)
        }
    }

    fn visible_anchor(&self, target_w: f32, target_h: f32) -> (f32, f32) {
        let (mon_w, mon_h) = self.active_monitor.logical_size(self.scale_factor);
        let default_x = match self.cfg.dock_edge {
            DockEdge::Top | DockEdge::Bottom => (mon_w - target_w) / 2.0,
            DockEdge::Left => EDGE_MARGIN_LOGICAL,
            DockEdge::Right => (mon_w - target_w - EDGE_MARGIN_LOGICAL).max(0.0),
        };
        let default_y = match self.cfg.dock_edge {
            DockEdge::Top => EDGE_MARGIN_LOGICAL,
            DockEdge::Bottom => (mon_h - target_h - EDGE_MARGIN_LOGICAL).max(0.0),
            DockEdge::Left | DockEdge::Right => (mon_h - target_h) / 2.0,
        };

        // Для вертикального дока (Left/Right) всегда прижимаем к боковому краю;
        // для горизонтального (Top/Bottom) всегда прижимаем к верхнему/нижнему краю.
        match self.cfg.dock_edge {
            DockEdge::Top | DockEdge::Bottom => {
                let x = self
                    .cfg
                    .custom_x
                    .unwrap_or(default_x)
                    .clamp(0.0, (mon_w - target_w).max(0.0));
                (x, default_y)
            }
            DockEdge::Left | DockEdge::Right => {
                let y = self
                    .cfg
                    .custom_y
                    .unwrap_or(default_y)
                    .clamp(0.0, (mon_h - target_h).max(0.0));
                (default_x, y)
            }
        }
    }

    fn hidden_pos(&self, w: f32, h: f32) -> (f32, f32) {
        let (mon_w, mon_h) = self.active_monitor.logical_size(self.scale_factor);
        let (ax, ay) = self.visible_anchor(w, h);
        match self.cfg.dock_edge {
            DockEdge::Top => (ax, -h - 12.0),
            DockEdge::Bottom => (ax, mon_h + 12.0),
            DockEdge::Left => (-w - 12.0, ay),
            DockEdge::Right => (mon_w + 12.0, ay),
        }
    }

    fn edge_center_along(&self) -> Option<f32> {
        let (cw, ch) = Self::collapsed_size(&self.cfg);
        match self.cfg.dock_edge {
            DockEdge::Top | DockEdge::Bottom => self.cfg.custom_x.map(|x| x + cw / 2.0),
            DockEdge::Left | DockEdge::Right => self.cfg.custom_y.map(|y| y + ch / 2.0),
        }
    }

    fn sync_indicator(&self) {
        let Some(ind) = self.indicator_hwnd else {
            return;
        };
        if self.indicator_highlight || self.visibility == Visibility::Hidden {
            window::show_indicator_bar(
                ind,
                &self.active_monitor,
                self.cfg.dock_edge,
                self.edge_center_along(),
                self.scale_factor,
                self.indicator_highlight,
            );
        } else {
            window::hide_indicator_bar(ind);
        }
    }

    fn target_chrome_opacity(&self) -> f32 {
        match self.cfg.style {
            // Полностью матовый: фон и Acrylic всегда видны.
            IslandStyle::Matte => DESKTOP_OPACITY,
            // Полностью прозрачный: в свёрнутом состоянии остаётся только текст;
            // при раскрытии/наведении/перетаскивании — читаемое стекло.
            IslandStyle::Transparent => {
                if !self.hovered
                    && !self.expanded
                    && self.drag.is_none()
                    && self.resize.is_none()
                {
                    APP_ACTIVE_OPACITY
                } else {
                    DESKTOP_OPACITY
                }
            }
        }
    }

    fn apply_geometry(&mut self, ui: &IslandWindow) {
        let clamped_w = self.width.value.max(VPILL_W * 0.9);
        let clamped_h = self.height.value.max(COLLAPSED_H * 0.9);
        let clamped_progress = self.progress.value.clamp(0.0, 1.0);
        let clamped_opacity = self.opacity.value.clamp(0.0, 1.0);
        let clamped_chrome = self.chrome_opacity.value.clamp(0.0, 1.0);

        ui.set_island_width(clamped_w);
        ui.set_island_height(clamped_h);
        ui.set_expand_progress(clamped_progress);
        ui.set_corner_radius(self.corner_radius);
        ui.set_island_opacity(clamped_opacity);
        ui.set_chrome_opacity(clamped_chrome);
        ui.set_position_locked(self.cfg.locked);
        ui.set_is_vertical_pill(self.cfg.dock_edge.is_vertical());
        ui.set_dock_edge_idx(self.cfg.dock_edge.to_index());
        ui.set_island_style_idx(self.cfg.style.to_index());
        let gaming_active = self.cfg.gaming_mode && self.fullscreen_active;
        let effective_lite = self.cfg.lite_mode || gaming_active;
        ui.set_lite_mode(effective_lite);
        ui.set_gaming_active(gaming_active);
        ui.set_click_through(self.click_through);
        ui.set_hud_pair_idx(self.hud_pair_idx);
        ui.set_island_visible(self.visibility != Visibility::Hidden);
        ui.set_lang_idx(self.cfg.lang.to_index());
        ui.set_monitor_count(self.monitors.len() as i32);
        ui.set_active_monitor_idx(self.active_monitor.index as i32);
        ui.set_mixer_open(self.cfg.mixer_open);
        ui.set_device_menu_open(self.device_menu_open);
        ui.set_show_player(self.cfg.show_player);
        ui.set_show_device_picker(self.cfg.show_device_picker);
        ui.set_show_master_volume(self.cfg.show_master_volume);
        ui.set_show_mic(self.cfg.show_mic);
        ui.set_show_mixer(self.cfg.show_mixer);
        ui.set_show_perf_hud(self.cfg.show_perf_hud);

        if let Some(hwnd) = self.hwnd {
            let want_backdrop =
                !effective_lite && clamped_opacity > 0.02 && clamped_chrome > 0.02;
            if want_backdrop != self.backdrop_enabled {
                self.backdrop_enabled = want_backdrop;
                window::set_backdrop_enabled(hwnd, self.backdrop, want_backdrop);
            }

            window::position_and_resize_on_monitor(
                hwnd,
                &self.active_monitor,
                Some(self.x_pos.value),
                self.y_pos.value,
                clamped_w,
                clamped_h,
                self.scale_factor,
                self.use_pill_region,
                self.corner_radius,
            );
        }
    }

    fn update_targets(&mut self) {
        let (tw, th) = self.target_size();
        self.progress.target = if self.expanded { 1.0 } else { 0.0 };
        self.width.target = tw;
        self.height.target = th;

        match self.visibility {
            Visibility::Hidden | Visibility::Hiding => {
                let (hx, hy) = self.hidden_pos(tw, th);
                self.x_pos.target = hx;
                self.y_pos.target = hy;
                self.opacity.target = 0.0;
                self.chrome_opacity.target = 0.0;
            }
            Visibility::Showing | Visibility::Visible => {
                let (ax, ay) = self.visible_anchor(tw, th);
                self.x_pos.target = ax;
                self.y_pos.target = ay;
                self.opacity.target = DESKTOP_OPACITY;
                self.chrome_opacity.target = self.target_chrome_opacity();
            }
        }
    }
}

struct UiHandles {
    state: Rc<RefCell<IslandState>>,
    apps_model: Rc<VecModel<AudioAppItem>>,
    pinned_apps_model: Rc<VecModel<AudioAppItem>>,
    devices_model: Rc<VecModel<AudioDeviceItem>>,
    mixer_ctrl: Arc<MixerController>,
    tray: Option<TrayHandles>,
}

thread_local! {
    static UI_HANDLES: RefCell<Option<UiHandles>> = const { RefCell::new(None) };
}

fn sync_mixer_poll_timer(state: &Rc<RefCell<IslandState>>) {
    let should_poll = {
        let st = state.borrow();
        st.expanded && matches!(st.visibility, Visibility::Visible | Visibility::Showing)
    };

    if should_poll {
        if let Some(mx) =
            UI_HANDLES.with(|cell| cell.borrow().as_ref().map(|h| Arc::clone(&h.mixer_ctrl)))
        {
            mx.refresh_now();
        }
        state
            .borrow()
            .mixer_poll_timer
            .start(TimerMode::Repeated, Duration::from_millis(MIXER_POLL_MS), || {
                if let Some(mx) = UI_HANDLES
                    .with(|cell| cell.borrow().as_ref().map(|h| Arc::clone(&h.mixer_ctrl)))
                {
                    mx.refresh_now();
                }
            });
    } else {
        state.borrow().mixer_poll_timer.stop();
    }
}

fn start_edge_sensor(state: &Rc<RefCell<IslandState>>, ui_weak: &Weak<IslandWindow>) {
    let state_cb = Rc::clone(state);
    let ui_cb = ui_weak.clone();

    state.borrow().edge_sensor_timer.start(
        TimerMode::Repeated,
        Duration::from_millis(EDGE_SENSOR_MS),
        move || {
            let trigger = {
                let mut st = state_cb.borrow_mut();
                if st.visibility != Visibility::Hidden || st.hwnd.is_none() {
                    st.edge_dwell_ticks = 0;
                    st.edge_sensor_timer.stop();
                    return;
                }

                if window::is_cursor_in_dock_edge(
                    &st.active_monitor,
                    st.cfg.dock_edge,
                    st.edge_center_along(),
                    EDGE_HALF_SPAN_LOGICAL,
                    EDGE_THICKNESS_PX,
                    st.scale_factor,
                ) {
                    st.edge_dwell_ticks = st.edge_dwell_ticks.saturating_add(1);
                    if st.edge_dwell_ticks >= EDGE_DWELL_TICKS {
                        st.edge_dwell_ticks = 0;
                        st.edge_sensor_timer.stop();
                        true
                    } else {
                        false
                    }
                } else {
                    st.edge_dwell_ticks = 0;
                    false
                }
            };

            if trigger {
                reveal_island(&state_cb, &ui_cb, true, false);
            }
        },
    );
}

fn ensure_spring_running(state: &Rc<RefCell<IslandState>>, ui_weak: &Weak<IslandWindow>) {
    let state_cb = Rc::clone(state);
    let ui_cb = ui_weak.clone();

    state.borrow_mut().last_anim_tick = Some(Instant::now());

    state
        .borrow()
        .anim_timer
        .start(TimerMode::Repeated, Duration::from_millis(16), move || {
            let Some(ui) = ui_cb.upgrade() else {
                return;
            };

            let became_hidden = {
                let mut st = state_cb.borrow_mut();

                // Реальный прошедший dt (мягкий clamp без 5-кратных телепортов).
                let now = Instant::now();
                let dt = st
                    .last_anim_tick
                    .replace(now)
                    .map(|prev| now.duration_since(prev).as_secs_f32())
                    .unwrap_or(FRAME_DT)
                    .clamp(0.008, 0.033);

                let p_done = st.progress.step(dt, 0.004, 0.015);
                let w_done = st.width.step(dt, 0.25, 0.5);
                let h_done = st.height.step(dt, 0.25, 0.5);
                let x_done = st.x_pos.step(dt, 0.25, 0.5);
                let y_done = st.y_pos.step(dt, 0.25, 0.5);
                let o_done = st.opacity.step(dt, 0.008, 0.02);
                let c_done = st.chrome_opacity.step(dt, 0.008, 0.02);

                st.apply_geometry(&ui);

                if p_done && w_done && h_done && x_done && y_done && o_done && c_done {
                    st.last_anim_tick = None;
                    st.anim_timer.stop();
                    match st.visibility {
                        Visibility::Showing => {
                            st.visibility = Visibility::Visible;
                            false
                        }
                        Visibility::Hiding => {
                            st.visibility = Visibility::Hidden;
                            st.mixer_poll_timer.stop();
                            st.perf_hud_timer.stop();
                            ui.set_island_visible(false);
                            if let Some(hwnd) = st.hwnd {
                                window::hide_window(hwnd);
                            }
                            st.sync_indicator();
                            true
                        }
                        _ => false,
                    }
                } else {
                    false
                }
            };

            if became_hidden {
                start_edge_sensor(&state_cb, &ui_cb);
            }
        });
}

fn sync_perf_hud_timer(state: &Rc<RefCell<IslandState>>, ui_weak: &Weak<IslandWindow>) {
    let should_poll = {
        let st = state.borrow();
        st.cfg.show_perf_hud
            && matches!(st.visibility, Visibility::Visible | Visibility::Showing)
    };
    if should_poll {
        // Immediate sample so UI doesn't wait for the first 2s tick.
        if let Some(ui) = ui_weak.upgrade() {
            let snap = state.borrow_mut().sysmon.sample();
            ui.set_cpu_percent(snap.cpu_pct as i32);
            ui.set_ram_percent(snap.ram_pct as i32);
            ui.set_gpu_percent(snap.gpu_pct as i32);
            ui.set_fps_value(snap.fps.map(|f| f as i32).unwrap_or(-1));
        }
        let st_cb = Rc::clone(state);
        let ui_cb = ui_weak.clone();
        state.borrow().perf_hud_timer.start(
            TimerMode::Repeated,
            Duration::from_millis(PERF_HUD_POLL_MS),
            move || {
                if let Some(ui) = ui_cb.upgrade() {
                    let (snap, pair_idx) = {
                        let mut st = st_cb.borrow_mut();
                        let snap = st.sysmon.sample();
                        st.hud_tick_count = st.hud_tick_count.wrapping_add(1);
                        if st.hud_tick_count % 2 == 0 {
                            st.hud_pair_idx = if st.hud_pair_idx == 0 { 1 } else { 0 };
                        }
                        (snap, st.hud_pair_idx)
                    };
                    ui.set_cpu_percent(snap.cpu_pct as i32);
                    ui.set_ram_percent(snap.ram_pct as i32);
                    ui.set_gpu_percent(snap.gpu_pct as i32);
                    ui.set_fps_value(snap.fps.map(|f| f as i32).unwrap_or(-1));
                    ui.set_hud_pair_idx(pair_idx);
                }
            },
        );
    } else {
        let mut st = state.borrow_mut();
        st.perf_hud_timer.stop();
        st.sysmon.release_gpu();
    }
}

fn refresh_foreground_state(state: &Rc<RefCell<IslandState>>, ui_weak: &Weak<IslandWindow>) {
    let (changed, gaming_changed) = {
        let mut st = state.borrow_mut();
        let Some(hwnd) = st.hwnd else {
            return;
        };
        let active = window::is_foreground_app_active(hwnd);
        let fs = window::is_fullscreen_app_active(hwnd);
        let fg_changed = st.app_in_foreground != active;
        let fs_changed = st.fullscreen_active != fs;
        if !fg_changed && !fs_changed {
            return;
        }
        st.app_in_foreground = active;
        st.fullscreen_active = fs;
        if fs_changed && st.cfg.gaming_mode {
            if let Some(ui) = ui_weak.upgrade() {
                st.apply_geometry(&ui);
            }
        }
        if fg_changed && matches!(st.visibility, Visibility::Visible | Visibility::Showing) {
            st.update_targets();
            (true, fs_changed)
        } else {
            (false, fs_changed)
        }
    };

    if changed || (gaming_changed && state.borrow().cfg.gaming_mode) {
        ensure_spring_running(state, ui_weak);
    }
}

fn reveal_island(
    state: &Rc<RefCell<IslandState>>,
    ui_weak: &Weak<IslandWindow>,
    expand_on_show: bool,
    pin: bool,
) {
    {
        let mut st = state.borrow_mut();
        st.pause_hide_timer.stop();
        st.collapse_timer.stop();
        st.edge_sensor_timer.stop();
        st.edge_dwell_ticks = 0;

        if let Some(hwnd) = st.hwnd {
            st.app_in_foreground = window::is_foreground_app_active(hwnd);
        }

        let ui_opt = ui_weak.upgrade();
        if st.visibility == Visibility::Hidden {
            let (cw, ch) = IslandState::collapsed_size(&st.cfg);
            let (hx, hy) = st.hidden_pos(cw, ch);
            st.width.snap(cw);
            st.height.snap(ch);
            st.x_pos.snap(hx);
            st.y_pos.snap(hy);
            st.opacity.snap(0.0);
            st.chrome_opacity.snap(0.0);
            if let Some(ui) = ui_opt.as_ref() {
                st.apply_geometry(ui);
            }
            if let Some(hwnd) = st.hwnd {
                window::show_window_no_activate(hwnd);
            }
        }

        st.visibility = Visibility::Showing;
        if expand_on_show {
            st.expanded = true;
            if let Some(ui) = ui_opt.as_ref() {
                ui.set_expanded(true);
            }
        }
        if pin {
            st.pinned = true;
        }
        st.update_targets();
        st.sync_indicator();
    }

    sync_mixer_poll_timer(state);
    sync_perf_hud_timer(state, ui_weak);
    ensure_spring_running(state, ui_weak);
}

fn start_hiding(state: &Rc<RefCell<IslandState>>, ui_weak: &Weak<IslandWindow>) {
    let should_animate = {
        let mut st = state.borrow_mut();
        st.pause_hide_timer.stop();
        st.collapse_timer.stop();
        st.mixer_poll_timer.stop();

        if st.drag.is_some()
            || st.resize.is_some()
            || matches!(st.visibility, Visibility::Hidden | Visibility::Hiding)
        {
            return;
        }

        st.pinned = false;
        st.hovered = false;
        st.expanded = false;
        st.device_menu_open = false;
        if let Some(ui) = ui_weak.upgrade() {
            ui.set_expanded(false);
            ui.set_device_menu_open(false);
        }
        st.visibility = Visibility::Hiding;
        st.update_targets();
        true
    };

    if should_animate {
        ensure_spring_running(state, ui_weak);
    }
}

fn schedule_pause_hide(state: &Rc<RefCell<IslandState>>, ui_weak: &Weak<IslandWindow>) {
    let state_cb = Rc::clone(state);
    let ui_cb = ui_weak.clone();

    let st = state.borrow();
    // Автоскрытие при паузе работает только у верхнего края (чтобы не перекрывать вкладки браузера)
    // и не срабатывает, когда позиция закреплена пользователем, вынесена на боковой/нижний край
    // ИЛИ когда сейчас играет любое приложение (медиа или активный аудиопоток WASAPI).
    if st.is_playing
        || st.has_active_audio
        || st.hovered
        || st.pinned
        || st.expanded
        || st.cfg.locked
        || st.cfg.dock_edge != DockEdge::Top
        || st.drag.is_some()
        || st.resize.is_some()
        || matches!(st.visibility, Visibility::Hidden | Visibility::Hiding)
    {
        return;
    }

    st.pause_hide_timer.start(
        TimerMode::SingleShot,
        Duration::from_millis(PAUSE_HIDE_DELAY_MS),
        move || {
            let should_hide = {
                let st = state_cb.borrow();
                !st.is_playing
                    && !st.has_active_audio
                    && !st.hovered
                    && !st.pinned
                    && !st.expanded
                    && !st.cfg.locked
                    && st.cfg.dock_edge == DockEdge::Top
                    && st.drag.is_none()
                    && st.resize.is_none()
                    && matches!(st.visibility, Visibility::Visible | Visibility::Showing)
            };
            if should_hide {
                start_hiding(&state_cb, &ui_cb);
            }
        },
    );
}

fn set_expanded(
    state: &Rc<RefCell<IslandState>>,
    ui_weak: &Weak<IslandWindow>,
    expanded: bool,
) {
    let should_animate = {
        let mut st = state.borrow_mut();
        st.collapse_timer.stop();
        if expanded {
            st.pause_hide_timer.stop();
        }
        if st.expanded == expanded {
            return;
        }
        st.expanded = expanded;
        if !expanded {
            st.device_menu_open = false;
            st.idle_face_idx = next_idle_face_idx(st.idle_face_idx);
        }
        st.update_targets();
        if let Some(ui) = ui_weak.upgrade() {
            ui.set_expanded(expanded);
            if !expanded {
                ui.set_device_menu_open(false);
                ui.set_idle_face(IDLE_FACES[st.idle_face_idx].into());
            }
        }
        true
    };

    if should_animate {
        sync_mixer_poll_timer(state);
        ensure_spring_running(state, ui_weak);
    }
}

fn toggle_manual_visibility(state: &Rc<RefCell<IslandState>>, ui_weak: &Weak<IslandWindow>) {
    enum Action {
        RevealExpandedPinned,
        ExpandPinned,
        Hide,
        Collapse,
    }

    let action = {
        let st = state.borrow();
        match st.visibility {
            Visibility::Hidden | Visibility::Hiding => Action::RevealExpandedPinned,
            Visibility::Visible | Visibility::Showing if !st.expanded => Action::ExpandPinned,
            Visibility::Visible | Visibility::Showing if !st.is_playing => Action::Hide,
            Visibility::Visible | Visibility::Showing => Action::Collapse,
        }
    };

    match action {
        Action::RevealExpandedPinned => reveal_island(state, ui_weak, true, true),
        Action::ExpandPinned => {
            state.borrow_mut().pinned = true;
            set_expanded(state, ui_weak, true);
        }
        Action::Hide => start_hiding(state, ui_weak),
        Action::Collapse => {
            state.borrow_mut().pinned = false;
            set_expanded(state, ui_weak, false);
        }
    }
}

fn toggle_element(
    state: &Rc<RefCell<IslandState>>,
    ui_weak: &Weak<IslandWindow>,
    kind: ElementKind,
) {
    let (el, should_animate) = {
        let mut st = state.borrow_mut();
        match kind {
            ElementKind::Player => st.cfg.show_player = !st.cfg.show_player,
            ElementKind::DevicePicker => {
                st.cfg.show_device_picker = !st.cfg.show_device_picker;
                if !st.cfg.show_device_picker {
                    st.device_menu_open = false;
                }
            }
            ElementKind::MasterVolume => st.cfg.show_master_volume = !st.cfg.show_master_volume,
            ElementKind::Mic => st.cfg.show_mic = !st.cfg.show_mic,
            ElementKind::Mixer => st.cfg.show_mixer = !st.cfg.show_mixer,
            ElementKind::PerfHud => st.cfg.show_perf_hud = !st.cfg.show_perf_hud,
        }
        st.cfg.save();
        st.update_targets();
        if let Some(ui) = ui_weak.upgrade() {
            st.apply_geometry(&ui);
        }
        (
            st.visible_elements(),
            matches!(st.visibility, Visibility::Visible | Visibility::Showing),
        )
    };
    let _ = el;
    if kind == ElementKind::PerfHud {
        sync_perf_hud_timer(state, ui_weak);
    }
    sync_settings_ui(state);
    if should_animate {
        ensure_spring_running(state, ui_weak);
    }
}

fn toggle_gaming_mode(state: &Rc<RefCell<IslandState>>, ui_weak: &Weak<IslandWindow>) {
    {
        let mut st = state.borrow_mut();
        st.cfg.gaming_mode = !st.cfg.gaming_mode;
        if let Some(hwnd) = st.hwnd {
            st.fullscreen_active = window::is_fullscreen_app_active(hwnd);
        }
        st.cfg.save();
        if let Some(ui) = ui_weak.upgrade() {
            st.apply_geometry(&ui);
        }
    }
    sync_settings_ui(state);
}

fn toggle_click_through(state: &Rc<RefCell<IslandState>>, ui_weak: &Weak<IslandWindow>) {
    let enabled = {
        let mut st = state.borrow_mut();
        st.click_through = !st.click_through;
        if let Some(hwnd) = st.hwnd {
            window::set_click_through(hwnd, st.click_through);
        }
        if let Some(ui) = ui_weak.upgrade() {
            ui.set_click_through(st.click_through);
        }
        st.click_through
    };
    UI_HANDLES.with(|cell| {
        if let Some(tray) = cell.borrow().as_ref().and_then(|h| h.tray.as_ref()) {
            tray.set_click_through_checked(enabled);
        }
    });
    sync_settings_ui(state);
}

fn toggle_lite_mode(state: &Rc<RefCell<IslandState>>, ui_weak: &Weak<IslandWindow>) {
    {
        let mut st = state.borrow_mut();
        st.cfg.lite_mode = !st.cfg.lite_mode;
        st.cfg.save();
        if let Some(ui) = ui_weak.upgrade() {
            st.apply_geometry(&ui);
        }
    }
    sync_settings_ui(state);
}

fn set_language(state: &Rc<RefCell<IslandState>>, ui_weak: &Weak<IslandWindow>, lang: Language) {
    let (avail_ver, toggle_hk, ct_hk) = {
        let mut st = state.borrow_mut();
        st.cfg.lang = lang;
        st.cfg.save();
        if let Some(ui) = ui_weak.upgrade() {
            ui.set_lang_idx(lang.to_index());
        }
        (
            st.available_update.as_ref().map(|u| u.version.clone()),
            st.cfg.hotkey_toggle.format(),
            st.cfg.hotkey_click_through.format(),
        )
    };
    UI_HANDLES.with(|cell| {
        if let Some(tray) = cell.borrow().as_ref().and_then(|h| h.tray.as_ref()) {
            tray.apply_language(lang, &toggle_hk, &ct_hk, avail_ver.as_deref());
        }
    });
    sync_settings_ui(state);
}

fn trigger_update_check(state: &Rc<RefCell<IslandState>>, manual: bool) {
    let lang = {
        let mut st = state.borrow_mut();
        if st.update_busy {
            return;
        }
        st.update_busy = true;
        st.cfg.lang
    };

    if manual {
        UI_HANDLES.with(|cell| {
            if let Some(tray) = cell.borrow().as_ref().and_then(|h| h.tray.as_ref()) {
                tray.set_update_text(match lang {
                    Language::En => "Checking for updates...",
                    Language::Ru => "Проверка обновлений...",
                });
            }
        });
    }

    std::thread::spawn(move || {
        let result = updater::check_latest_release();
        let _ = slint::invoke_from_event_loop(move || {
            let Some(state_rc) =
                UI_HANDLES.with(|cell| cell.borrow().as_ref().map(|h| Rc::clone(&h.state)))
            else {
                return;
            };
            let cur_lang = {
                let mut s = state_rc.borrow_mut();
                s.update_busy = false;
                s.cfg.lang
            };
            match result {
                Ok(Some(info)) => {
                    let ver = info.version.clone();
                    state_rc.borrow_mut().available_update = Some(info);
                    UI_HANDLES.with(|cell| {
                        if let Some(tray) = cell.borrow().as_ref().and_then(|h| h.tray.as_ref()) {
                            tray.set_update_available(cur_lang, &ver);
                        }
                    });
                }
                Ok(None) if manual => {
                    UI_HANDLES.with(|cell| {
                        if let Some(tray) = cell.borrow().as_ref().and_then(|h| h.tray.as_ref()) {
                            tray.set_update_text(match cur_lang {
                                Language::En => "Up to date",
                                Language::Ru => "Установлена последняя версия",
                            });
                        }
                    });
                    state_rc.borrow().update_reset_timer.start(
                        TimerMode::SingleShot,
                        Duration::from_secs(4),
                        || {
                            UI_HANDLES.with(|cell| {
                                if let Some(h) = cell.borrow().as_ref() {
                                    let st = h.state.borrow();
                                    if st.available_update.is_none() {
                                        let txt = match st.cfg.lang {
                                            Language::En => "Check for Updates",
                                            Language::Ru => "Проверить обновления",
                                        };
                                        if let Some(tray) = h.tray.as_ref() {
                                            tray.set_update_text(txt);
                                        }
                                    }
                                }
                            });
                        },
                    );
                }
                Err(_) if manual => {
                    UI_HANDLES.with(|cell| {
                        if let Some(tray) = cell.borrow().as_ref().and_then(|h| h.tray.as_ref()) {
                            tray.set_update_text(match cur_lang {
                                Language::En => "Check failed (retry)",
                                Language::Ru => "Ошибка проверки (нажмите снова)",
                            });
                        }
                    });
                }
                _ => {}
            }
        });
    });
}

fn handle_update_menu_click(state: &Rc<RefCell<IslandState>>) {
    let (maybe_info, lang) = {
        let mut st = state.borrow_mut();
        if st.update_busy {
            return;
        }
        let info = st.available_update.clone();
        if info.is_some() {
            st.update_busy = true;
        }
        (info, st.cfg.lang)
    };

    if let Some(info) = maybe_info {
        let ver = info.version.clone();
        UI_HANDLES.with(|cell| {
            if let Some(tray) = cell.borrow().as_ref().and_then(|h| h.tray.as_ref()) {
                let txt = match lang {
                    Language::En => format!("Downloading {ver}..."),
                    Language::Ru => format!("Загрузка {ver}..."),
                };
                tray.set_update_text(&txt);
            }
        });
        std::thread::spawn(move || {
            let res = updater::download_and_launch_update(&info);
            let _ = slint::invoke_from_event_loop(move || match res {
                Ok(()) => {
                    let _ = slint::quit_event_loop();
                }
                Err(_) => {
                    let cur_lang = if let Some(state_rc) =
                        UI_HANDLES.with(|cell| cell.borrow().as_ref().map(|h| Rc::clone(&h.state)))
                    {
                        let mut s = state_rc.borrow_mut();
                        s.update_busy = false;
                        s.cfg.lang
                    } else {
                        Language::En
                    };
                    UI_HANDLES.with(|cell| {
                        if let Some(tray) = cell.borrow().as_ref().and_then(|h| h.tray.as_ref()) {
                            let txt = match cur_lang {
                                Language::En => format!("Retry update ({ver})"),
                                Language::Ru => format!("Повторить обновление ({ver})"),
                            };
                            tray.set_update_text(&txt);
                        }
                    });
                }
            });
        });
    } else {
        trigger_update_check(state, true);
    }
}

fn flash_indicator(state: &Rc<RefCell<IslandState>>, duration_ms: u64) {
    {
        let mut st = state.borrow_mut();
        st.indicator_highlight = true;
        st.sync_indicator();
    }
    let state_cb = Rc::clone(state);
    state.borrow().indicator_timer.start(
        TimerMode::SingleShot,
        Duration::from_millis(duration_ms),
        move || {
            let mut st = state_cb.borrow_mut();
            st.indicator_highlight = false;
            st.sync_indicator();
        },
    );
}

fn set_island_style(
    state: &Rc<RefCell<IslandState>>,
    ui_weak: &Weak<IslandWindow>,
    style: IslandStyle,
) {
    let should_animate = {
        let mut st = state.borrow_mut();
        st.cfg.style = style;
        st.cfg.save();
        if let Some(ui) = ui_weak.upgrade() {
            ui.set_island_style_idx(style.to_index());
        }
        st.update_targets();
        matches!(st.visibility, Visibility::Visible | Visibility::Showing)
    };

    sync_settings_ui(state);

    if should_animate {
        ensure_spring_running(state, ui_weak);
    }
}

fn set_monitor_by_device(
    state: &Rc<RefCell<IslandState>>,
    ui_weak: &Weak<IslandWindow>,
    device_name: &str,
) {
    let (active_dev, active_idx, count, was_hidden) = {
        let mut st = state.borrow_mut();
        st.monitors = window::enumerate_monitors();
        let target = st
            .monitors
            .iter()
            .find(|m| m.device_name.eq_ignore_ascii_case(device_name))
            .cloned()
            .unwrap_or_else(|| st.monitors[0].clone());
        st.active_monitor = target.clone();
        st.cfg.monitor_device = if target.is_primary {
            None
        } else {
            Some(target.device_name.clone())
        };
        st.cfg.custom_x = None;
        st.cfg.custom_y = None;
        st.cfg.save();
        st.update_targets();
        let (ax, ay) = st.visible_anchor(st.width.target, st.height.target);
        if matches!(st.visibility, Visibility::Visible | Visibility::Showing) {
            st.x_pos.snap(ax);
            st.y_pos.snap(ay);
            if let Some(ui) = ui_weak.upgrade() {
                st.apply_geometry(&ui);
            }
        }
        (
            target.device_name,
            target.index,
            st.monitors.len(),
            st.visibility == Visibility::Hidden,
        )
    };

    if let Some(ui) = ui_weak.upgrade() {
        ui.set_monitor_count(count as i32);
        ui.set_active_monitor_idx(active_idx as i32);
    }
    let _ = active_dev;
    sync_settings_ui(state);

    flash_indicator(state, 2200);
    if was_hidden {
        start_edge_sensor(state, ui_weak);
    } else {
        ensure_spring_running(state, ui_weak);
    }
}

fn cycle_monitor(state: &Rc<RefCell<IslandState>>, ui_weak: &Weak<IslandWindow>) {
    let next_dev = {
        let mut st = state.borrow_mut();
        st.monitors = window::enumerate_monitors();
        if st.monitors.len() < 2 {
            return;
        }
        let next_idx = (st.active_monitor.index + 1) % st.monitors.len();
        st.monitors[next_idx].device_name.clone()
    };
    set_monitor_by_device(state, ui_weak, &next_dev);
}

fn set_dock_edge(state: &Rc<RefCell<IslandState>>, ui_weak: &Weak<IslandWindow>, edge: DockEdge) {
    let was_hidden = {
        let mut st = state.borrow_mut();
        st.cfg.dock_edge = edge;
        st.cfg.custom_x = None;
        st.cfg.custom_y = None;
        st.cfg.save();
        st.update_targets();
        st.sync_indicator();
        if let Some(ui) = ui_weak.upgrade() {
            ui.set_dock_edge_idx(edge.to_index());
            ui.set_is_vertical_pill(edge.is_vertical());
        }
        st.visibility == Visibility::Hidden
    };

    sync_settings_ui(state);

    if was_hidden {
        start_edge_sensor(state, ui_weak);
    } else {
        ensure_spring_running(state, ui_weak);
    }
}

fn set_position_locked(state: &Rc<RefCell<IslandState>>, ui_weak: &Weak<IslandWindow>, locked: bool) {
    {
        let mut st = state.borrow_mut();
        st.cfg.locked = locked;
        if locked {
            st.drag = None;
            st.resize = None;
        }
        st.cfg.save();
    }

    if let Some(ui) = ui_weak.upgrade() {
        ui.set_position_locked(locked);
    }
    UI_HANDLES.with(|cell| {
        if let Some(tray) = cell.borrow().as_ref().and_then(|h| h.tray.as_ref()) {
            tray.lock_item.set_checked(locked);
        }
    });
    sync_settings_ui(state);
}

fn reset_layout(state: &Rc<RefCell<IslandState>>, ui_weak: &Weak<IslandWindow>) {
    let primary_dev = {
        let mut st = state.borrow_mut();
        st.drag = None;
        st.resize = None;
        st.cfg.reset();
        st.monitors = window::enumerate_monitors();
        st.active_monitor = st.monitors[0].clone();
        st.update_targets();
        if let Some(ui) = ui_weak.upgrade() {
            ui.set_position_locked(false);
            ui.set_dock_edge_idx(DockEdge::Top.to_index());
            ui.set_is_vertical_pill(false);
            ui.set_island_style_idx(IslandStyle::Matte.to_index());
            ui.set_monitor_count(st.monitors.len() as i32);
            ui.set_active_monitor_idx(0);
            ui.set_mixer_open(false);
        }
        st.active_monitor.device_name.clone()
    };
    let _ = primary_dev;
    UI_HANDLES.with(|cell| {
        if let Some(tray) = cell.borrow().as_ref().and_then(|h| h.tray.as_ref()) {
            tray.lock_item.set_checked(false);
        }
    });
    sync_settings_ui(state);
    reveal_island(state, ui_weak, true, true);
    flash_indicator(state, 2200);
}

fn sync_apps_model(model: &Rc<VecModel<AudioAppItem>>, items: Vec<AudioAppItem>) {
    let valid_pids: HashSet<i32> = items.iter().map(|i| i.pid).collect();

    let mut i = model.row_count();
    while i > 0 {
        i -= 1;
        if let Some(existing) = model.row_data(i) {
            if !valid_pids.contains(&existing.pid) {
                model.remove(i);
            }
        }
    }

    let expected_len = items.len();
    for (target_idx, next) in items.into_iter().enumerate() {
        let found_idx = (target_idx..model.row_count()).find(|&idx| {
            model
                .row_data(idx)
                .is_some_and(|existing| existing.pid == next.pid)
        });

        match found_idx {
            Some(cur_idx) if cur_idx == target_idx => {
                if let Some(existing) = model.row_data(cur_idx) {
                    let changed = existing.name != next.name
                        || existing.muted != next.muted
                        || existing.active != next.active
                        || existing.pinned != next.pinned
                        || (existing.volume - next.volume).abs() >= 0.002;
                    if changed {
                        model.set_row_data(cur_idx, next);
                    }
                }
            }
            Some(cur_idx) => {
                model.remove(cur_idx);
                model.insert(target_idx, next);
            }
            None => {
                model.insert(target_idx, next);
            }
        }
    }

    while model.row_count() > expected_len {
        model.remove(model.row_count() - 1);
    }
}

fn sync_devices_model(model: &Rc<VecModel<AudioDeviceItem>>, items: Vec<AudioDeviceItem>) {
    let expected = items.len();
    for (idx, next) in items.into_iter().enumerate() {
        if idx < model.row_count() {
            if let Some(existing) = model.row_data(idx) {
                if existing.id != next.id
                    || existing.name != next.name
                    || existing.is_default != next.is_default
                    || existing.selected != next.selected
                {
                    model.set_row_data(idx, next);
                }
            }
        } else {
            model.insert(idx, next);
        }
    }
    while model.row_count() > expected {
        model.remove(model.row_count() - 1);
    }
}

fn rebuild_app_models(
    state: &Rc<RefCell<IslandState>>,
    apps_model: &Rc<VecModel<AudioAppItem>>,
    pinned_model: &Rc<VecModel<AudioAppItem>>,
    ui_weak: &Weak<IslandWindow>,
) {
    let (all_items, pinned_items, need_resize) = {
        let mut st = state.borrow_mut();
        let mut all: Vec<AudioAppItem> = st
            .last_apps
            .iter()
            .map(|app| AudioAppItem {
                pid: app.pid as i32,
                name: app.name.clone().into(),
                volume: app.volume,
                muted: app.muted,
                active: app.active,
                pinned: st.cfg.is_app_pinned(&app.name),
            })
            .collect();

        // Закреплённые приложения всегда сверху, затем активные, затем по имени.
        all.sort_by_cached_key(|a| {
            (
                !a.pinned,
                !a.active,
                a.name.to_lowercase(),
                a.pid,
            )
        });

        let pinned: Vec<AudioAppItem> = all.iter().filter(|a| a.pinned).cloned().collect();

        let prev_count = st.app_count;
        let prev_pinned = st.pinned_count;
        st.app_count = all.len();
        st.pinned_count = pinned.len();

        let resize = if prev_count != st.app_count || prev_pinned != st.pinned_count {
            st.update_targets();
            st.expanded
                && st.resize.is_none()
                && matches!(st.visibility, Visibility::Visible | Visibility::Showing)
        } else {
            false
        };

        (all, pinned, resize)
    };

    sync_apps_model(apps_model, all_items);
    sync_apps_model(pinned_model, pinned_items);

    if need_resize {
        ensure_spring_running(state, ui_weak);
    }
}

fn apply_media_update(
    ui: &IslandWindow,
    state: &Rc<RefCell<IslandState>>,
    ui_weak: &Weak<IslandWindow>,
    update: MediaUpdate,
) {
    ui.set_has_media(update.has_media);
    ui.set_track_title(update.title.into());
    ui.set_track_artist(update.artist.into());
    ui.set_is_playing(update.is_playing);

    match update.cover {
        CoverUpdate::Keep => {}
        CoverUpdate::Clear => {
            ui.set_has_cover(false);
            ui.set_cover_art(Image::default());
        }
        CoverUpdate::Set(art) => {
            let buf = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(
                &art.rgba,
                art.width,
                art.height,
            );
            ui.set_cover_art(Image::from_rgba8(buf));
            ui.set_has_cover(true);
        }
    }

    let (became_playing, should_schedule_hide) = {
        let mut st = state.borrow_mut();
        if !update.has_media {
            st.idle_face_idx = next_idle_face_idx(st.idle_face_idx);
            ui.set_idle_face(IDLE_FACES[st.idle_face_idx].into());
        }
        st.is_playing = update.is_playing;
        if update.is_playing {
            st.pause_hide_timer.stop();
            (
                matches!(st.visibility, Visibility::Hidden | Visibility::Hiding),
                false,
            )
        } else {
            (false, true)
        }
    };

    if became_playing {
        reveal_island(state, ui_weak, false, false);
    } else if should_schedule_hide {
        schedule_pause_hide(state, ui_weak);
    }
}

fn apply_mixer_update(
    ui: &IslandWindow,
    apps_model: &Rc<VecModel<AudioAppItem>>,
    pinned_model: &Rc<VecModel<AudioAppItem>>,
    devices_model: &Rc<VecModel<AudioDeviceItem>>,
    state: &Rc<RefCell<IslandState>>,
    ui_weak: &Weak<IslandWindow>,
    snap: MixerSnapshot,
) {
    ui.set_master_volume(snap.master_volume);
    ui.set_master_muted(snap.master_muted);
    ui.set_has_mic(snap.has_mic);
    ui.set_mic_volume(snap.mic_volume);
    ui.set_mic_muted(snap.mic_muted);
    ui.set_selected_device_name(snap.selected_device_name.clone().into());

    let dev_items: Vec<AudioDeviceItem> = snap
        .devices
        .iter()
        .map(|d| AudioDeviceItem {
            id: d.id.clone().into(),
            name: d.name.clone().into(),
            is_default: d.is_default,
            selected: d.id == snap.selected_device_id,
        })
        .collect();
    sync_devices_model(devices_model, dev_items);

    let (became_active, should_maybe_hide) = {
        let mut st = state.borrow_mut();
        let active_now = snap.apps.iter().any(|a| a.active && !a.muted);
        let prev_active = st.has_active_audio;
        st.has_active_audio = active_now;
        st.selected_device_id = snap.selected_device_id;
        st.device_count = snap.devices.len();
        st.last_apps = snap.apps;

        if active_now && !prev_active {
            st.pause_hide_timer.stop();
            (
                matches!(st.visibility, Visibility::Hidden | Visibility::Hiding),
                false,
            )
        } else if !active_now && prev_active && !st.is_playing {
            (false, true)
        } else {
            (false, false)
        }
    };

    rebuild_app_models(state, apps_model, pinned_model, ui_weak);

    if became_active {
        reveal_island(state, ui_weak, false, false);
    } else if should_maybe_hide {
        schedule_pause_hide(state, ui_weak);
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Используем лёгкий software-рендерер Slint поверх winit:
    // - в 3–5× меньше потребления ОЗУ (решает #8),
    // - ноль конфликтов с RTX 2050 / Optimus и играми на 100% GPU (решает #3),
    // - полностью сохраняет плавную пружинную анимацию.
    slint::BackendSelector::new()
        .backend_name("winit".into())
        .renderer_name("software".into())
        .select()?;

    let ui = IslandWindow::new()?;
    let ui_weak = ui.as_weak();

    let apps_model = Rc::new(VecModel::<AudioAppItem>::default());
    let pinned_apps_model = Rc::new(VecModel::<AudioAppItem>::default());
    let devices_model = Rc::new(VecModel::<AudioDeviceItem>::default());
    ui.set_audio_apps(apps_model.clone().into());
    ui.set_pinned_apps(pinned_apps_model.clone().into());
    ui.set_audio_devices(devices_model.clone().into());

    let just_installed = std::env::args()
        .skip(1)
        .any(|a| a.eq_ignore_ascii_case("--installed"));

    let loaded_cfg = AppConfig::load();
    let monitors = window::enumerate_monitors();
    let active_monitor = window::resolve_monitor(loaded_cfg.monitor_device.as_deref());
    let initial_locked = loaded_cfg.locked;
    let initial_edge = loaded_cfg.dock_edge;
    let initial_style = loaded_cfg.style;
    let initial_lite = loaded_cfg.lite_mode;
    let initial_lang = loaded_cfg.lang;
    ui.set_position_locked(initial_locked);
    ui.set_dock_edge_idx(initial_edge.to_index());
    ui.set_is_vertical_pill(initial_edge.is_vertical());
    ui.set_island_style_idx(initial_style.to_index());
    ui.set_lite_mode(initial_lite);
    ui.set_lang_idx(initial_lang.to_index());
    ui.set_monitor_count(monitors.len() as i32);
    ui.set_active_monitor_idx(active_monitor.index as i32);
    ui.set_mixer_open(loaded_cfg.mixer_open);

    let initial_elements = VisibleElements {
        player: loaded_cfg.show_player,
        device_picker: loaded_cfg.show_device_picker,
        master_volume: loaded_cfg.show_master_volume,
        mic: loaded_cfg.show_mic,
        mixer: loaded_cfg.show_mixer,
        perf_hud: loaded_cfg.show_perf_hud,
    };
    ui.set_show_player(initial_elements.player);
    ui.set_show_device_picker(initial_elements.device_picker);
    ui.set_show_master_volume(initial_elements.master_volume);
    ui.set_show_mic(initial_elements.mic);
    ui.set_show_mixer(initial_elements.mixer);
    ui.set_show_perf_hud(initial_elements.perf_hud);

    let state = Rc::new(RefCell::new(IslandState::new(
        loaded_cfg,
        monitors.clone(),
        active_monitor,
    )));

    let initial_face_idx = state.borrow().idle_face_idx;
    ui.set_idle_face(IDLE_FACES[initial_face_idx].into());

    // --- Системный трей (минималистичный; все настройки вынесены в окно Settings) ---
    let (initial_toggle_hk, initial_ct_hk) = {
        let st = state.borrow();
        (
            st.cfg.hotkey_toggle.format(),
            st.cfg.hotkey_click_through.format(),
        )
    };
    let ui_tray = ui_weak.clone();
    let tray_handles = tray::init_tray(
        initial_locked,
        initial_lang,
        &initial_toggle_hk,
        &initial_ct_hk,
        move |action| match action {
            TrayAction::ToggleVisibility => {
                let ui_cb = ui_tray.clone();
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(st) =
                        UI_HANDLES.with(|cell| cell.borrow().as_ref().map(|h| Rc::clone(&h.state)))
                    {
                        toggle_manual_visibility(&st, &ui_cb);
                    }
                });
            }
            TrayAction::ToggleLock => {
                let ui_cb = ui_tray.clone();
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(st) =
                        UI_HANDLES.with(|cell| cell.borrow().as_ref().map(|h| Rc::clone(&h.state)))
                    {
                        let next = !st.borrow().cfg.locked;
                        set_position_locked(&st, &ui_cb, next);
                    }
                });
            }
            TrayAction::ToggleClickThrough => {
                let ui_cb = ui_tray.clone();
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(st) =
                        UI_HANDLES.with(|cell| cell.borrow().as_ref().map(|h| Rc::clone(&h.state)))
                    {
                        toggle_click_through(&st, &ui_cb);
                    }
                });
            }
            TrayAction::OpenSettings => {
                let ui_cb = ui_tray.clone();
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(st) =
                        UI_HANDLES.with(|cell| cell.borrow().as_ref().map(|h| Rc::clone(&h.state)))
                    {
                        open_settings_window(&st, &ui_cb);
                    }
                });
            }
            TrayAction::CheckOrInstallUpdate => {
                let _ = slint::invoke_from_event_loop(|| {
                    if let Some(st) =
                        UI_HANDLES.with(|cell| cell.borrow().as_ref().map(|h| Rc::clone(&h.state)))
                    {
                        handle_update_menu_click(&st);
                    }
                });
            }
            TrayAction::Quit => {
                let _ = slint::invoke_from_event_loop(|| {
                    let _ = slint::quit_event_loop();
                });
            }
        },
    )
    .ok();

    // --- Event-driven GSMTC медиаконтроллер ---
    let ui_media = ui_weak.clone();
    let media_ctrl = Arc::new(MediaController::start(move |update| {
        let ui_cb = ui_media.clone();
        let _ = slint::invoke_from_event_loop(move || {
            let Some(ui) = ui_cb.upgrade() else {
                return;
            };
            if let Some(st) =
                UI_HANDLES.with(|cell| cell.borrow().as_ref().map(|h| Rc::clone(&h.state)))
            {
                apply_media_update(&ui, &st, &ui_cb, update);
            }
        });
    }));

    // --- Динамический event-driven Core Audio микшер ---
    let ui_mixer = ui_weak.clone();
    let mixer_ctrl = Arc::new(MixerController::start(move |snap| {
        let ui_cb = ui_mixer.clone();
        let _ = slint::invoke_from_event_loop(move || {
            let Some(ui) = ui_cb.upgrade() else {
                return;
            };
            let handles = UI_HANDLES.with(|cell| {
                cell.borrow().as_ref().map(|h| {
                    (
                        Rc::clone(&h.apps_model),
                        Rc::clone(&h.pinned_apps_model),
                        Rc::clone(&h.devices_model),
                        Rc::clone(&h.state),
                    )
                })
            });
            if let Some((apps_m, pinned_m, dev_m, state_cb)) = handles {
                apply_mixer_update(&ui, &apps_m, &pinned_m, &dev_m, &state_cb, &ui_cb, snap);
            }
        });
    }));

    UI_HANDLES.with(|cell| {
        *cell.borrow_mut() = Some(UiHandles {
            state: Rc::clone(&state),
            apps_model: Rc::clone(&apps_model),
            pinned_apps_model: Rc::clone(&pinned_apps_model),
            devices_model: Rc::clone(&devices_model),
            mixer_ctrl: Arc::clone(&mixer_ctrl),
            tray: tray_handles,
        });
    });

    // --- Колбэки UI ---
    {
        let st = Rc::clone(&state);
        let ui_cb = ui_weak.clone();
        ui.on_toggle_expand(move || {
            let (is_expanded, keep_visible) = {
                let s = st.borrow();
                (s.expanded, s.is_playing || s.has_active_audio)
            };
            if is_expanded {
                st.borrow_mut().pinned = false;
                if keep_visible {
                    set_expanded(&st, &ui_cb, false);
                } else {
                    start_hiding(&st, &ui_cb);
                }
            } else {
                st.borrow_mut().pinned = true;
                set_expanded(&st, &ui_cb, true);
            }
        });
    }

    {
        let st = Rc::clone(&state);
        let ui_cb = ui_weak.clone();
        ui.on_toggle_lock(move || {
            let next = !st.borrow().cfg.locked;
            set_position_locked(&st, &ui_cb, next);
        });
    }

    {
        let st = Rc::clone(&state);
        let ui_cb = ui_weak.clone();
        ui.on_set_dock_edge(move |idx| {
            set_dock_edge(&st, &ui_cb, DockEdge::from_index(idx));
        });
    }

    {
        let st = Rc::clone(&state);
        let ui_cb = ui_weak.clone();
        ui.on_set_island_style(move |idx| {
            set_island_style(&st, &ui_cb, IslandStyle::from_index(idx));
        });
    }

    {
        let st = Rc::clone(&state);
        let ui_cb = ui_weak.clone();
        ui.on_cycle_monitor(move || {
            cycle_monitor(&st, &ui_cb);
        });
    }

    {
        let st = Rc::clone(&state);
        let ui_cb = ui_weak.clone();
        ui.on_toggle_device_menu(move || {
            let open = {
                let mut s = st.borrow_mut();
                s.device_menu_open = !s.device_menu_open;
                s.update_targets();
                s.device_menu_open
            };
            if let Some(ui) = ui_cb.upgrade() {
                ui.set_device_menu_open(open);
            }
            ensure_spring_running(&st, &ui_cb);
        });
    }

    {
        let st = Rc::clone(&state);
        let ui_cb = ui_weak.clone();
        let mx = Arc::clone(&mixer_ctrl);
        ui.on_select_audio_device(move |dev_id| {
            {
                let mut s = st.borrow_mut();
                s.device_menu_open = false;
                s.update_targets();
            }
            if let Some(ui) = ui_cb.upgrade() {
                ui.set_device_menu_open(false);
            }
            mx.select_device(dev_id.to_string());
            ensure_spring_running(&st, &ui_cb);
        });
    }

    {
        let st = Rc::clone(&state);
        let ui_cb = ui_weak.clone();
        ui.on_toggle_mixer_open(move || {
            let open = {
                let mut s = st.borrow_mut();
                s.cfg.mixer_open = !s.cfg.mixer_open;
                s.cfg.save();
                s.update_targets();
                s.cfg.mixer_open
            };
            if let Some(ui) = ui_cb.upgrade() {
                ui.set_mixer_open(open);
            }
            ensure_spring_running(&st, &ui_cb);
        });
    }

    {
        let st = Rc::clone(&state);
        let ui_cb = ui_weak.clone();
        let apps_m = Rc::clone(&apps_model);
        let pinned_m = Rc::clone(&pinned_apps_model);
        ui.on_app_pin_toggled(move |name| {
            st.borrow_mut().cfg.toggle_app_pin(&name);
            rebuild_app_models(&st, &apps_m, &pinned_m, &ui_cb);
        });
    }

    // --- Перетаскивание (в т.ч. между мониторами в расширенном режиме) ---
    {
        let st = Rc::clone(&state);
        ui.on_drag_started(move || {
            let mut s = st.borrow_mut();
            if s.cfg.locked {
                if let Some((cx, cy)) =
                    window::current_cursor_logical_on(&s.active_monitor, s.scale_factor)
                {
                    s.drag = Some(DragSession {
                        start_cursor_x: cx,
                        start_cursor_y: cy,
                        start_win_x: s.x_pos.value,
                        start_win_y: s.y_pos.value,
                        moved: false,
                    });
                }
                return;
            }
            s.pause_hide_timer.stop();
            s.collapse_timer.stop();
            s.anim_timer.stop();
            s.monitors = window::enumerate_monitors();

            let Some((cx, cy)) =
                window::current_cursor_logical_on(&s.active_monitor, s.scale_factor)
            else {
                return;
            };
            s.drag = Some(DragSession {
                start_cursor_x: cx,
                start_cursor_y: cy,
                start_win_x: s.x_pos.value,
                start_win_y: s.y_pos.value,
                moved: false,
            });
        });
    }

    {
        let st = Rc::clone(&state);
        let ui_cb = ui_weak.clone();
        ui.on_drag_moved(move || {
            let Some(ui) = ui_cb.upgrade() else {
                return;
            };
            let mut s = st.borrow_mut();
            if s.cfg.locked {
                return;
            }
            let Some(mut drag) = s.drag else {
                return;
            };
            let Some((px, py)) = window::current_cursor_physical() else {
                return;
            };

            // Если курсор переехал на другой монитор — сразу переносим островок на него.
            let mut switched_monitor: Option<String> = None;
            if !s.active_monitor.contains_px(px, py) {
                if let Some(target_mon) =
                    s.monitors.iter().find(|m| m.contains_px(px, py)).cloned()
                {
                    s.active_monitor = target_mon.clone();
                    s.cfg.monitor_device = if target_mon.is_primary {
                        None
                    } else {
                        Some(target_mon.device_name.clone())
                    };
                    switched_monitor = Some(target_mon.device_name.clone());
                    let scale = s.scale_factor.max(1.0);
                    let ncx = (px - target_mon.left) as f32 / scale;
                    let ncy = (py - target_mon.top) as f32 / scale;
                    drag.start_cursor_x = ncx;
                    drag.start_cursor_y = ncy;
                    drag.start_win_x = ncx - s.width.value / 2.0;
                    drag.start_win_y = ncy - s.height.value / 2.0;
                    drag.moved = true;
                    s.drag = Some(drag);
                }
            }

            let Some((cx, cy)) =
                window::current_cursor_logical_on(&s.active_monitor, s.scale_factor)
            else {
                return;
            };

            let dx = cx - drag.start_cursor_x;
            let dy = cy - drag.start_cursor_y;
            if !drag.moved && dx.hypot(dy) < DRAG_THRESHOLD_PX {
                return;
            }
            drag.moved = true;
            s.drag = Some(drag);

            let (mon_w, mon_h) = s.active_monitor.logical_size(s.scale_factor);

            // Автоматически определяем и сразу переключаем сторону экрана во время перетаскивания.
            let mut switched_edge = None;
            if let Some(near_edge) = detect_nearest_edge(cx, cy, mon_w, mon_h, SNAP_EDGE_THRESHOLD_PX) {
                if near_edge != s.cfg.dock_edge {
                    let was_vert = s.cfg.dock_edge.is_vertical();
                    s.cfg.dock_edge = near_edge;
                    switched_edge = Some(near_edge);

                    if !s.expanded && was_vert != near_edge.is_vertical() {
                        let (nw, nh) = IslandState::collapsed_size(&s.cfg);
                        s.width.snap(nw);
                        s.height.snap(nh);
                        drag.start_win_x = cx - nw / 2.0 - dx;
                        drag.start_win_y = cy - nh / 2.0 - dy;
                        s.drag = Some(drag);
                    }
                }
            }

            let new_x = (drag.start_win_x + dx).clamp(0.0, (mon_w - s.width.value).max(0.0));
            let new_y = (drag.start_win_y + dy).clamp(0.0, (mon_h - s.height.value).max(0.0));

            s.cfg.custom_x = Some(new_x);
            s.cfg.custom_y = Some(new_y);
            s.x_pos.snap(new_x);
            s.y_pos.snap(new_y);
            s.opacity.snap(DESKTOP_OPACITY);
            s.chrome_opacity.snap(DESKTOP_OPACITY);
            s.apply_geometry(&ui);
            drop(s);

            if switched_edge.is_some() || switched_monitor.is_some() {
                sync_settings_ui(&st);
            }
        });
    }

    {
        let st = Rc::clone(&state);
        let ui_cb = ui_weak.clone();
        ui.on_drag_ended(move || {
            let (was_moved, is_expanded, is_locked, snapped_edge) = {
                let mut s = st.borrow_mut();
                let moved = s.drag.take().is_some_and(|d| d.moved);
                let mut edge_to_sync = None;
                if moved && !s.cfg.locked {
                    let (mon_w, mon_h) = s.active_monitor.logical_size(s.scale_factor);
                    let cur_x = s.x_pos.value;
                    let cur_y = s.y_pos.value;
                    let center_x = cur_x + s.width.value / 2.0;
                    let center_y = cur_y + s.height.value / 2.0;

                    if let Some(near_edge) =
                        detect_nearest_edge(center_x, center_y, mon_w, mon_h, 220.0)
                    {
                        s.cfg.dock_edge = near_edge;
                        edge_to_sync = Some(near_edge);
                        match near_edge {
                            DockEdge::Top | DockEdge::Bottom => {
                                s.cfg.custom_x = Some(cur_x);
                                s.cfg.custom_y = None;
                            }
                            DockEdge::Left | DockEdge::Right => {
                                s.cfg.custom_x = None;
                                s.cfg.custom_y = Some(cur_y);
                            }
                        }
                    } else {
                        match s.cfg.dock_edge {
                            DockEdge::Top | DockEdge::Bottom => {
                                s.cfg.custom_x = Some(cur_x);
                                s.cfg.custom_y = None;
                            }
                            DockEdge::Left | DockEdge::Right => {
                                s.cfg.custom_x = None;
                                s.cfg.custom_y = Some(cur_y);
                            }
                        }
                    }
                    s.update_targets();
                    s.cfg.save();
                }
                (moved, s.expanded, s.cfg.locked, edge_to_sync)
            };

            if snapped_edge.is_some() {
                sync_settings_ui(&st);
            }

            if !was_moved && !is_expanded {
                st.borrow_mut().pinned = true;
                set_expanded(&st, &ui_cb, true);
            } else if was_moved && !is_locked {
                ensure_spring_running(&st, &ui_cb);
            }
        });
    }

    // --- Изменение размера (без ограничения по высоте) ---
    {
        let st = Rc::clone(&state);
        ui.on_resize_started(move || {
            let mut s = st.borrow_mut();
            if s.cfg.locked || !s.expanded {
                return;
            }
            s.pause_hide_timer.stop();
            s.collapse_timer.stop();
            s.anim_timer.stop();

            let Some((cx, cy)) =
                window::current_cursor_logical_on(&s.active_monitor, s.scale_factor)
            else {
                return;
            };
            s.resize = Some(ResizeSession {
                start_cursor_x: cx,
                start_cursor_y: cy,
                start_expanded_w: s.cfg.expanded_w,
                start_extra_h: s.cfg.extra_h,
            });
        });
    }

    {
        let st = Rc::clone(&state);
        let ui_cb = ui_weak.clone();
        ui.on_resize_moved(move || {
            let Some(ui) = ui_cb.upgrade() else {
                return;
            };
            let mut s = st.borrow_mut();
            let Some(resize) = s.resize else {
                return;
            };
            let Some((cx, cy)) =
                window::current_cursor_logical_on(&s.active_monitor, s.scale_factor)
            else {
                return;
            };

            let dx = cx - resize.start_cursor_x;
            let dy = cy - resize.start_cursor_y;

            let new_w = (resize.start_expanded_w + dx).clamp(MIN_EXPANDED_W, MAX_EXPANDED_W);
            let new_extra_h = (resize.start_extra_h + dy).max(MIN_EXTRA_H);

            s.cfg.expanded_w = new_w;
            s.cfg.extra_h = new_extra_h;
            s.width.snap(new_w);
            let target_h = s.target_expanded_h();
            s.height.snap(target_h);
            s.opacity.snap(DESKTOP_OPACITY);
            s.chrome_opacity.snap(DESKTOP_OPACITY);
            s.apply_geometry(&ui);
        });
    }

    {
        let st = Rc::clone(&state);
        ui.on_resize_ended(move || {
            let mut s = st.borrow_mut();
            if s.resize.take().is_some() {
                s.cfg.save();
                s.update_targets();
            }
        });
    }

    // --- Транспорт медиа и громкость ---
    {
        let m = Arc::clone(&media_ctrl);
        ui.on_media_prev(move || m.previous());
    }
    {
        let m = Arc::clone(&media_ctrl);
        ui.on_media_play_pause(move || m.toggle_play_pause());
    }
    {
        let m = Arc::clone(&media_ctrl);
        ui.on_media_next(move || m.next());
    }

    {
        let mx = Arc::clone(&mixer_ctrl);
        ui.on_master_volume_changed(move |vol| mx.set_master_volume(vol));
    }
    {
        let mx = Arc::clone(&mixer_ctrl);
        ui.on_master_mute_toggled(move || mx.toggle_master_mute());
    }
    {
        let mx = Arc::clone(&mixer_ctrl);
        ui.on_mic_volume_changed(move |vol| mx.set_mic_volume(vol));
    }
    {
        let mx = Arc::clone(&mixer_ctrl);
        ui.on_mic_mute_toggled(move || mx.toggle_mic_mute());
    }
    {
        let mx = Arc::clone(&mixer_ctrl);
        ui.on_app_volume_changed(move |pid, vol| {
            if pid > 0 {
                mx.set_app_volume(pid as u32, vol);
            }
        });
    }
    {
        let mx = Arc::clone(&mixer_ctrl);
        ui.on_app_mute_toggled(move |pid| {
            if pid > 0 {
                mx.toggle_app_mute(pid as u32);
            }
        });
    }

    // --- Настройка HWND и хуков ---
    let ui_init = ui_weak.clone();
    let state_init = Rc::clone(&state);
    let fg_hooks_cell = Rc::new(RefCell::new(Vec::new()));
    let fg_hooks_init = Rc::clone(&fg_hooks_cell);
    let mixer_hotkey = Arc::clone(&mixer_ctrl);

    slint::spawn_local(async move {
        let Some(ui) = ui_init.upgrade() else {
            return;
        };

        let mut start_hidden = false;
        if let Ok(winit_win) = ui.window().winit_window().await {
            if let Some(hwnd) = window::hwnd_from_winit(&winit_win) {
                // Скрываем окно на время снятия системной рамки и настройки DWM,
                // чтобы не мигал стандартный заголовок "WinIsland" при первом запуске.
                window::hide_window(hwnd);

                let (init_toggle_hk, init_mic_hk, init_ct_hk) = {
                    let st = state_init.borrow();
                    (
                        st.cfg.hotkey_toggle,
                        st.cfg.hotkey_mic_mute,
                        st.cfg.hotkey_click_through,
                    )
                };
                let ui_hotkey = ui_init.clone();
                let ui_ct = ui_init.clone();
                let mx_hotkey = Arc::clone(&mixer_hotkey);
                let backdrop = window::configure_island_window(
                    hwnd,
                    init_toggle_hk,
                    init_mic_hk,
                    init_ct_hk,
                    move || {
                        let ui_cb = ui_hotkey.clone();
                        let _ = slint::invoke_from_event_loop(move || {
                            if let Some(st) = UI_HANDLES
                                .with(|cell| cell.borrow().as_ref().map(|h| Rc::clone(&h.state)))
                            {
                                toggle_manual_visibility(&st, &ui_cb);
                            }
                        });
                    },
                    move || {
                        mx_hotkey.toggle_mic_mute();
                    },
                    move || {
                        let ui_cb = ui_ct.clone();
                        let _ = slint::invoke_from_event_loop(move || {
                            if let Some(st) = UI_HANDLES
                                .with(|cell| cell.borrow().as_ref().map(|h| Rc::clone(&h.state)))
                            {
                                toggle_click_through(&st, &ui_cb);
                            }
                        });
                    },
                );

                let ui_fg = ui_init.clone();
                let hooks = window::install_foreground_hooks(move || {
                    let ui_cb = ui_fg.clone();
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(st) = UI_HANDLES
                            .with(|cell| cell.borrow().as_ref().map(|h| Rc::clone(&h.state)))
                        {
                            refresh_foreground_state(&st, &ui_cb);
                        }
                    });
                });
                *fg_hooks_init.borrow_mut() = hooks;

                let (use_pill_region, corner_radius) = match backdrop {
                    BackdropKind::Win11Acrylic => (false, 8.0),
                    BackdropKind::LegacyAcrylic => (true, 18.0),
                };

                let ind_hwnd = window::create_indicator_window();
                let scale = winit_win.scale_factor() as f32;
                let fg_active = window::is_foreground_app_active(hwnd);
                {
                    let mut st = state_init.borrow_mut();
                    st.hwnd = Some(hwnd);
                    st.indicator_hwnd = ind_hwnd;
                    st.backdrop = backdrop;
                    st.backdrop_enabled = true;
                    st.scale_factor = scale;
                    st.use_pill_region = use_pill_region;
                    st.corner_radius = corner_radius;
                    st.app_in_foreground = fg_active;

                    let (cw, ch) = IslandState::collapsed_size(&st.cfg);
                    let (hx, hy) = st.hidden_pos(cw, ch);
                    st.width.snap(cw);
                    st.height.snap(ch);
                    st.x_pos.snap(hx);
                    st.y_pos.snap(hy);
                    st.opacity.snap(0.0);
                    st.chrome_opacity.snap(0.0);

                    if just_installed
                        || st.is_playing
                        || st.has_active_audio
                        || st.cfg.locked
                        || st.cfg.dock_edge != DockEdge::Top
                    {
                        st.visibility = Visibility::Showing;
                        st.update_targets();
                        st.apply_geometry(&ui);
                        window::force_frame_redraw(hwnd);
                        winit_win.request_redraw();
                        window::show_window_no_activate(hwnd);
                    } else {
                        st.visibility = Visibility::Hidden;
                        st.apply_geometry(&ui);
                        window::hide_window(hwnd);
                        start_hidden = true;
                    }
                    st.sync_indicator();
                }
            }
        }

        if just_installed {
            flash_indicator(&state_init, INDICATOR_HIGHLIGHT_MS);
        }

        if start_hidden {
            start_edge_sensor(&state_init, &ui_init);
        } else {
            sync_perf_hud_timer(&state_init, &ui_init);
            ensure_spring_running(&state_init, &ui_init);
        }

        let state_ev = Rc::clone(&state_init);
        let ui_ev = ui_init.clone();
        ui.window().on_winit_window_event(move |_win, event| {
            match event {
                WindowEvent::CursorEntered { .. } => {
                    let should_expand = {
                        let mut st = state_ev.borrow_mut();
                        st.hovered = true;
                        st.collapse_timer.stop();
                        st.pause_hide_timer.stop();
                        if matches!(st.visibility, Visibility::Visible | Visibility::Showing) {
                            st.update_targets();
                            true
                        } else {
                            false
                        }
                    };
                    if should_expand {
                        set_expanded(&state_ev, &ui_ev, true);
                        ensure_spring_running(&state_ev, &ui_ev);
                    }
                }
                WindowEvent::CursorLeft { .. } => {
                    let (should_schedule, should_fade) = {
                        let mut st = state_ev.borrow_mut();
                        st.hovered = false;
                        if st.drag.is_some() || st.resize.is_some() {
                            (false, false)
                        } else {
                            let visible =
                                matches!(st.visibility, Visibility::Visible | Visibility::Showing);
                            if visible {
                                st.update_targets();
                            }
                            (!st.pinned && visible, visible)
                        }
                    };
                    if should_fade {
                        ensure_spring_running(&state_ev, &ui_ev);
                    }
                    if should_schedule {
                        let st_timer = Rc::clone(&state_ev);
                        let ui_timer = ui_ev.clone();
                        state_ev.borrow().collapse_timer.start(
                            TimerMode::SingleShot,
                            Duration::from_millis(COLLAPSE_GRACE_MS),
                            move || {
                                let (collapse, keep_visible) = {
                                    let st = st_timer.borrow();
                                    (
                                        !st.hovered
                                            && !st.pinned
                                            && st.drag.is_none()
                                            && st.resize.is_none(),
                                        st.is_playing || st.has_active_audio,
                                    )
                                };
                                if collapse {
                                    set_expanded(&st_timer, &ui_timer, false);
                                    if !keep_visible {
                                        schedule_pause_hide(&st_timer, &ui_timer);
                                    }
                                }
                            },
                        );
                    }
                }
                WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                    let mut st = state_ev.borrow_mut();
                    st.scale_factor = *scale_factor as f32;
                    if let Some(ui) = ui_ev.upgrade() {
                        st.apply_geometry(&ui);
                    }
                }
                _ => {}
            }
            EventResult::Propagate
        });
    })?;

    // --- Фоновая проверка обновлений на GitHub (через 4 с после старта и далее каждые 6 часов) ---
    {
        let st_init = Rc::clone(&state);
        state.borrow().update_init_timer.start(
            TimerMode::SingleShot,
            Duration::from_secs(4),
            move || {
                trigger_update_check(&st_init, false);
            },
        );
        let st_poll = Rc::clone(&state);
        state.borrow().update_poll_timer.start(
            TimerMode::Repeated,
            Duration::from_secs(6 * 60 * 60),
            move || {
                trigger_update_check(&st_poll, false);
            },
        );
    }

    ui.show()?;
    slint::run_event_loop_until_quit()?;

    window::remove_foreground_hooks(&fg_hooks_cell.borrow());
    SETTINGS_WINDOW.with(|cell| {
        *cell.borrow_mut() = None;
    });
    UI_HANDLES.with(|cell| {
        *cell.borrow_mut() = None;
    });
    Ok(())
}

thread_local! {
    static SETTINGS_WINDOW: RefCell<Option<SettingsWindow>> = const { RefCell::new(None) };
}

fn slint_key_to_vk(key: &str) -> Option<u32> {
    if let Some(ch) = key.chars().next().filter(|_| key.chars().count() == 1) {
        // Map Slint Unicode private-use key constants to Win32 VK codes.
        match ch {
            '\u{F704}' => return Some(0x70), // F1
            '\u{F705}' => return Some(0x71), // F2
            '\u{F706}' => return Some(0x72), // F3
            '\u{F707}' => return Some(0x73), // F4
            '\u{F708}' => return Some(0x74), // F5
            '\u{F709}' => return Some(0x75), // F6
            '\u{F70A}' => return Some(0x76), // F7
            '\u{F70B}' => return Some(0x77), // F8
            '\u{F70C}' => return Some(0x78), // F9
            '\u{F70D}' => return Some(0x79), // F10
            '\u{F70E}' => return Some(0x7A), // F11
            '\u{F70F}' => return Some(0x7B), // F12
            '\u{F700}' => return Some(0x26), // Up
            '\u{F701}' => return Some(0x28), // Down
            '\u{F702}' => return Some(0x25), // Left
            '\u{F703}' => return Some(0x27), // Right
            '\u{F727}' => return Some(0x2D), // Insert
            '\u{007F}' => return Some(0x2E), // Delete
            '\u{F729}' => return Some(0x24), // Home
            '\u{F72B}' => return Some(0x23), // End
            '\u{F72C}' => return Some(0x21), // PageUp
            '\u{F72D}' => return Some(0x22), // PageDown
            '\t' => return Some(0x09),       // Tab
            ' ' => return Some(0x20),        // Space
            _ => {}
        }
    }
    config::name_to_vk(key)
}

fn sync_settings_ui(state: &Rc<RefCell<IslandState>>) {
    SETTINGS_WINDOW.with(|cell| {
        let borrow = cell.borrow();
        let Some(sw) = borrow.as_ref() else {
            return;
        };
        let st = state.borrow();
        sw.set_lang_idx(st.cfg.lang.to_index());
        sw.set_island_style_idx(st.cfg.style.to_index());
        sw.set_lite_mode(st.cfg.lite_mode);
        sw.set_gaming_mode(st.cfg.gaming_mode);
        sw.set_click_through(st.click_through);
        sw.set_dock_edge_idx(st.cfg.dock_edge.to_index());
        sw.set_position_locked(st.cfg.locked);
        sw.set_monitor_count(st.monitors.len() as i32);
        sw.set_active_monitor_idx(st.active_monitor.index as i32);
        sw.set_show_player(st.cfg.show_player);
        sw.set_show_device_picker(st.cfg.show_device_picker);
        sw.set_show_master_volume(st.cfg.show_master_volume);
        sw.set_show_mic(st.cfg.show_mic);
        sw.set_show_mixer(st.cfg.show_mixer);
        sw.set_show_perf_hud(st.cfg.show_perf_hud);
        sw.set_hotkey_toggle_label(st.cfg.hotkey_toggle.format().into());
        sw.set_hotkey_mic_label(st.cfg.hotkey_mic_mute.format().into());
        sw.set_hotkey_click_through_label(st.cfg.hotkey_click_through.format().into());
        sw.set_autostart_enabled(autostart::is_enabled());
    });
}

fn open_settings_window(state: &Rc<RefCell<IslandState>>, ui_weak: &Weak<IslandWindow>) {
    let already_open = SETTINGS_WINDOW.with(|cell| {
        if let Some(sw) = cell.borrow().as_ref() {
            let _ = sw.show();
            true
        } else {
            false
        }
    });
    if already_open {
        sync_settings_ui(state);
        return;
    }

    let Ok(sw) = SettingsWindow::new() else {
        return;
    };

    {
        let st = Rc::clone(state);
        let ui_cb = ui_weak.clone();
        sw.on_set_language(move |idx| {
            let lang = if idx == 1 { Language::Ru } else { Language::En };
            set_language(&st, &ui_cb, lang);
        });
    }
    {
        let st = Rc::clone(state);
        let ui_cb = ui_weak.clone();
        sw.on_set_style(move |idx| {
            set_island_style(&st, &ui_cb, IslandStyle::from_index(idx));
        });
    }
    {
        let st = Rc::clone(state);
        let ui_cb = ui_weak.clone();
        sw.on_toggle_lite_mode(move || {
            toggle_lite_mode(&st, &ui_cb);
        });
    }
    {
        let st = Rc::clone(state);
        let ui_cb = ui_weak.clone();
        sw.on_toggle_gaming_mode(move || {
            toggle_gaming_mode(&st, &ui_cb);
        });
    }
    {
        let st = Rc::clone(state);
        let ui_cb = ui_weak.clone();
        sw.on_toggle_click_through(move || {
            toggle_click_through(&st, &ui_cb);
        });
    }
    {
        let st = Rc::clone(state);
        let ui_cb = ui_weak.clone();
        sw.on_set_dock_edge(move |idx| {
            set_dock_edge(&st, &ui_cb, DockEdge::from_index(idx));
        });
    }
    {
        let st = Rc::clone(state);
        let ui_cb = ui_weak.clone();
        sw.on_toggle_lock(move || {
            let next = !st.borrow().cfg.locked;
            set_position_locked(&st, &ui_cb, next);
        });
    }
    {
        let st = Rc::clone(state);
        let ui_cb = ui_weak.clone();
        sw.on_reset_layout(move || {
            reset_layout(&st, &ui_cb);
        });
    }
    {
        let st = Rc::clone(state);
        let ui_cb = ui_weak.clone();
        sw.on_cycle_monitor(move || {
            cycle_monitor(&st, &ui_cb);
        });
    }
    {
        let st = Rc::clone(state);
        let ui_cb = ui_weak.clone();
        sw.on_toggle_element(move |idx| {
            let kind = match idx {
                0 => ElementKind::Player,
                1 => ElementKind::DevicePicker,
                2 => ElementKind::MasterVolume,
                3 => ElementKind::Mic,
                4 => ElementKind::Mixer,
                _ => ElementKind::PerfHud,
            };
            toggle_element(&st, &ui_cb, kind);
        });
    }
    {
        let st = Rc::clone(state);
        sw.on_toggle_autostart(move || {
            let next = !autostart::is_enabled();
            let _ = autostart::set_enabled(next);
            sync_settings_ui(&st);
        });
    }
    {
        let sw_weak = sw.as_weak();
        let st = Rc::clone(state);
        sw.on_start_record_hotkey(move |target| {
            if let Some(s) = sw_weak.upgrade() {
                let lang = st.borrow().cfg.lang;
                s.set_recording_target(target);
                s.set_hotkey_hint(match lang {
                    Language::En => "Press combo (e.g. Ctrl+Alt+F9) or Esc to cancel".into(),
                    Language::Ru => "Нажмите комбинацию (напр. Ctrl+Alt+F9) или Esc".into(),
                });
            }
        });
    }
    {
        let sw_weak = sw.as_weak();
        sw.on_cancel_record_hotkey(move || {
            if let Some(s) = sw_weak.upgrade() {
                s.set_recording_target(0);
                s.set_hotkey_hint("".into());
            }
        });
    }
    {
        let sw_weak = sw.as_weak();
        let st = Rc::clone(state);
        sw.on_record_key_pressed(move |key_text, ctrl, alt, shift| {
            let Some(s) = sw_weak.upgrade() else {
                return;
            };
            let target = s.get_recording_target();
            if target == 0 {
                return;
            }
            let lang = st.borrow().cfg.lang;
            let Some(vk) = slint_key_to_vk(key_text.as_str()) else {
                return;
            };
            let is_fn = (0x70..=0x7B).contains(&vk);
            if !ctrl && !alt && !shift && !is_fn {
                s.set_hotkey_hint(match lang {
                    Language::En => "Use Ctrl, Alt, or Shift (or F1–F12)".into(),
                    Language::Ru => "Нужен Ctrl, Alt или Shift (или F1–F12)".into(),
                });
                return;
            }
            let hk = Hotkey {
                ctrl,
                alt,
                shift,
                vk,
            };
            let (ok, toggle_label, ct_label) = {
                let mut g = st.borrow_mut();
                let reg_ok = if let Some(hwnd) = g.hwnd {
                    match target {
                        1 => window::register_toggle_hotkey(hwnd, hk),
                        2 => window::register_mic_hotkey(hwnd, hk),
                        _ => window::register_click_through_hotkey(hwnd, hk),
                    }
                } else {
                    true
                };
                if reg_ok {
                    match target {
                        1 => g.cfg.hotkey_toggle = hk,
                        2 => g.cfg.hotkey_mic_mute = hk,
                        _ => g.cfg.hotkey_click_through = hk,
                    }
                    g.cfg.save();
                }
                (
                    reg_ok,
                    g.cfg.hotkey_toggle.format(),
                    g.cfg.hotkey_click_through.format(),
                )
            };

            if ok {
                UI_HANDLES.with(|cell| {
                    if let Some(tray) = cell.borrow().as_ref().and_then(|h| h.tray.as_ref()) {
                        tray.set_toggle_label(lang, &toggle_label);
                        tray.set_click_through_label(lang, &ct_label);
                    }
                });
                s.set_recording_target(0);
                s.set_hotkey_hint(match lang {
                    Language::En => format!("Saved: {}", hk.format()).into(),
                    Language::Ru => format!("Сохранено: {}", hk.format()).into(),
                });
                sync_settings_ui(&st);
            } else {
                s.set_hotkey_hint(match lang {
                    Language::En => "Hotkey is busy in another app".into(),
                    Language::Ru => "Комбинация уже занята другой программой".into(),
                });
            }
        });
    }
    {
        sw.on_close_requested(move || {
            SETTINGS_WINDOW.with(|cell| {
                if let Some(s) = cell.borrow_mut().take() {
                    let _ = s.hide();
                }
            });
        });
    }
    {
        sw.window().on_close_requested(move || {
            SETTINGS_WINDOW.with(|cell| {
                let _ = cell.borrow_mut().take();
            });
            slint::CloseRequestResponse::HideWindow
        });
    }

    SETTINGS_WINDOW.with(|cell| {
        *cell.borrow_mut() = Some(sw);
    });
    sync_settings_ui(state);
    SETTINGS_WINDOW.with(|cell| {
        if let Some(s) = cell.borrow().as_ref() {
            let _ = s.show();
        }
    });
}
