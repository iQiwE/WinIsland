use std::collections::BTreeMap;
use std::ffi::c_void;
use std::path::Path;
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

use windows::core::{implement, Interface, Result, GUID, HRESULT, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, BOOL, ERROR_INVALID_PARAMETER, S_OK};
use windows::Win32::Media::Audio::Endpoints::{
    IAudioEndpointVolume, IAudioEndpointVolumeCallback, IAudioEndpointVolumeCallback_Impl,
};
use windows::Win32::Media::Audio::{
    eCapture, eConsole, eMultimedia, eRender, AudioSessionDisconnectReason, AudioSessionState,
    AudioSessionStateActive, AudioSessionStateExpired, EDataFlow, ERole, IAudioSessionControl,
    IAudioSessionControl2, IAudioSessionEvents, IAudioSessionEvents_Impl, IAudioSessionManager2,
    IAudioSessionNotification, IAudioSessionNotification_Impl, IMMDevice, IMMDeviceEnumerator,
    IMMNotificationClient, IMMNotificationClient_Impl, ISimpleAudioVolume, MMDeviceEnumerator,
    AUDIO_VOLUME_NOTIFICATION_DATA, DEVICE_STATE, DEVICE_STATE_ACTIVE,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
    COINIT_MULTITHREADED, STGM,
};
use windows::Win32::System::Threading::{
    GetExitCodeProcess, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Shell::PropertiesSystem::PROPERTYKEY;

/// Уникальный контекст, чтобы отличать собственные правки громкости от внешних событий ОС.
const OUR_EVENT_CONTEXT: GUID = GUID::from_u128(0x6D1B_4E92_7C3A_4F51_8A2D_59E4_C0F7_12AB);
const STILL_ACTIVE: u32 = 259;
const STGM_READ: STGM = STGM(0);
const PKEY_DEVICE_FRIENDLY_NAME: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0xa45c_254e_df1c_4efd_8020_67d1_46a8_50e0),
    pid: 14,
};

#[derive(Debug, Clone)]
pub struct OutputDeviceSnapshot {
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

#[derive(Debug, Clone)]
pub struct AppSessionSnapshot {
    pub pid: u32,
    pub name: String,
    pub volume: f32,
    pub muted: bool,
    pub active: bool,
}

#[derive(Debug, Clone)]
pub struct MixerSnapshot {
    pub master_volume: f32,
    pub master_muted: bool,
    pub has_mic: bool,
    pub mic_volume: f32,
    pub mic_muted: bool,
    pub selected_device_id: String,
    pub selected_device_name: String,
    pub devices: Vec<OutputDeviceSnapshot>,
    pub apps: Vec<AppSessionSnapshot>,
}

fn snapshots_equal(a: &MixerSnapshot, b: &MixerSnapshot) -> bool {
    (a.master_volume - b.master_volume).abs() < 0.002
        && a.master_muted == b.master_muted
        && a.has_mic == b.has_mic
        && (a.mic_volume - b.mic_volume).abs() < 0.002
        && a.mic_muted == b.mic_muted
        && a.selected_device_id == b.selected_device_id
        && a.selected_device_name == b.selected_device_name
        && a.devices.len() == b.devices.len()
        && a.devices.iter().zip(b.devices.iter()).all(|(x, y)| {
            x.id == y.id && x.name == y.name && x.is_default == y.is_default
        })
        && a.apps.len() == b.apps.len()
        && a.apps.iter().zip(b.apps.iter()).all(|(x, y)| {
            x.pid == y.pid
                && x.name == y.name
                && x.muted == y.muted
                && x.active == y.active
                && (x.volume - y.volume).abs() < 0.002
        })
}

enum MixerMsg {
    DefaultDeviceChanged,
    DefaultMicChanged,
    SelectDevice(String),
    RefreshSessions,
    SyncPoll,
    MasterVolumeChanged { volume: f32, muted: bool },
    MicVolumeChanged { volume: f32, muted: bool },
    AppVolumeChanged { pid: u32, volume: f32, muted: bool },
    SetMasterVolume(f32),
    ToggleMasterMute,
    SetMicVolume(f32),
    ToggleMicMute,
    SetAppVolume { pid: u32, volume: f32 },
    ToggleAppMute(u32),
    Shutdown,
}

/// Потокобезопасная обёртка (`Send + Sync`), необходимая для `#[implement]` COM-колбэков.
#[derive(Clone)]
struct MixerSender(Arc<Mutex<Sender<MixerMsg>>>);

impl MixerSender {
    fn new(tx: Sender<MixerMsg>) -> Self {
        Self(Arc::new(Mutex::new(tx)))
    }

    fn send(&self, msg: MixerMsg) {
        if let Ok(guard) = self.0.lock() {
            let _ = guard.send(msg);
        }
    }
}

#[implement(IMMNotificationClient)]
struct EndpointNotifier {
    tx: MixerSender,
}

#[allow(non_snake_case)]
impl IMMNotificationClient_Impl for EndpointNotifier_Impl {
    fn OnDeviceStateChanged(&self, _pwstrdeviceid: &PCWSTR, _dwnewstate: DEVICE_STATE) -> Result<()> {
        self.tx.send(MixerMsg::DefaultDeviceChanged);
        self.tx.send(MixerMsg::DefaultMicChanged);
        Ok(())
    }

    fn OnDeviceAdded(&self, _pwstrdeviceid: &PCWSTR) -> Result<()> {
        Ok(())
    }

    fn OnDeviceRemoved(&self, _pwstrdeviceid: &PCWSTR) -> Result<()> {
        self.tx.send(MixerMsg::DefaultDeviceChanged);
        self.tx.send(MixerMsg::DefaultMicChanged);
        Ok(())
    }

    fn OnDefaultDeviceChanged(
        &self,
        flow: EDataFlow,
        role: ERole,
        _pwstrdefaultdeviceid: &PCWSTR,
    ) -> Result<()> {
        if role == eConsole || role == eMultimedia {
            if flow == eRender {
                self.tx.send(MixerMsg::DefaultDeviceChanged);
            } else if flow == eCapture {
                self.tx.send(MixerMsg::DefaultMicChanged);
            }
        }
        Ok(())
    }

    fn OnPropertyValueChanged(&self, _pwstrdeviceid: &PCWSTR, _key: &PROPERTYKEY) -> Result<()> {
        Ok(())
    }
}

#[implement(IAudioEndpointVolumeCallback)]
struct MasterVolumeCallback {
    tx: MixerSender,
}

#[allow(non_snake_case)]
impl IAudioEndpointVolumeCallback_Impl for MasterVolumeCallback_Impl {
    fn OnNotify(&self, pnotify: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> Result<()> {
        if pnotify.is_null() {
            return Ok(());
        }
        let data = unsafe { &*pnotify };
        if data.guidEventContext == OUR_EVENT_CONTEXT {
            return Ok(());
        }
        self.tx.send(MixerMsg::MasterVolumeChanged {
            volume: data.fMasterVolume.clamp(0.0, 1.0),
            muted: data.bMuted.as_bool(),
        });
        Ok(())
    }
}

#[implement(IAudioEndpointVolumeCallback)]
struct MicVolumeCallback {
    tx: MixerSender,
}

#[allow(non_snake_case)]
impl IAudioEndpointVolumeCallback_Impl for MicVolumeCallback_Impl {
    fn OnNotify(&self, pnotify: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> Result<()> {
        if pnotify.is_null() {
            return Ok(());
        }
        let data = unsafe { &*pnotify };
        if data.guidEventContext == OUR_EVENT_CONTEXT {
            return Ok(());
        }
        self.tx.send(MixerMsg::MicVolumeChanged {
            volume: data.fMasterVolume.clamp(0.0, 1.0),
            muted: data.bMuted.as_bool(),
        });
        Ok(())
    }
}

struct MicEndpointState {
    _device: IMMDevice,
    endpoint_volume: IAudioEndpointVolume,
    mic_cb: IAudioEndpointVolumeCallback,
    volume: f32,
    muted: bool,
}

impl MicEndpointState {
    fn bind(enumerator: &IMMDeviceEnumerator, tx: &MixerSender) -> Result<Self> {
        unsafe {
            let device = enumerator.GetDefaultAudioEndpoint(eCapture, eConsole)?;
            let endpoint_volume: IAudioEndpointVolume = device.Activate(CLSCTX_ALL, None)?;
            let mic_cb: IAudioEndpointVolumeCallback = MicVolumeCallback { tx: tx.clone() }.into();
            endpoint_volume.RegisterControlChangeNotify(&mic_cb)?;

            let volume = endpoint_volume
                .GetMasterVolumeLevelScalar()
                .unwrap_or(0.8)
                .clamp(0.0, 1.0);
            let muted = endpoint_volume.GetMute().map(|b| b.as_bool()).unwrap_or(false);

            Ok(Self {
                _device: device,
                endpoint_volume,
                mic_cb,
                volume,
                muted,
            })
        }
    }

    fn refresh(&mut self) {
        unsafe {
            if let Ok(vol) = self.endpoint_volume.GetMasterVolumeLevelScalar() {
                self.volume = vol.clamp(0.0, 1.0);
            }
            if let Ok(muted) = self.endpoint_volume.GetMute() {
                self.muted = muted.as_bool();
            }
        }
    }
}

impl Drop for MicEndpointState {
    fn drop(&mut self) {
        unsafe {
            let _ = self
                .endpoint_volume
                .UnregisterControlChangeNotify(&self.mic_cb);
        }
    }
}

#[implement(IAudioSessionNotification)]
struct SessionCreatedNotifier {
    tx: MixerSender,
}

#[allow(non_snake_case)]
impl IAudioSessionNotification_Impl for SessionCreatedNotifier_Impl {
    fn OnSessionCreated(&self, _newsession: Option<&IAudioSessionControl>) -> Result<()> {
        self.tx.send(MixerMsg::RefreshSessions);
        Ok(())
    }
}

#[implement(IAudioSessionEvents)]
struct SessionEvents {
    pid: u32,
    tx: MixerSender,
}

#[allow(non_snake_case)]
impl IAudioSessionEvents_Impl for SessionEvents_Impl {
    fn OnDisplayNameChanged(
        &self,
        _newdisplayname: &PCWSTR,
        _eventcontext: *const GUID,
    ) -> Result<()> {
        self.tx.send(MixerMsg::RefreshSessions);
        Ok(())
    }

    fn OnIconPathChanged(&self, _newiconpath: &PCWSTR, _eventcontext: *const GUID) -> Result<()> {
        Ok(())
    }

    fn OnSimpleVolumeChanged(
        &self,
        newvolume: f32,
        newmute: BOOL,
        eventcontext: *const GUID,
    ) -> Result<()> {
        if !eventcontext.is_null() && unsafe { *eventcontext } == OUR_EVENT_CONTEXT {
            return Ok(());
        }
        self.tx.send(MixerMsg::AppVolumeChanged {
            pid: self.pid,
            volume: newvolume.clamp(0.0, 1.0),
            muted: newmute.as_bool(),
        });
        Ok(())
    }

    fn OnChannelVolumeChanged(
        &self,
        _channelcount: u32,
        _newchannelvolumearray: *const f32,
        _changedchannel: u32,
        _eventcontext: *const GUID,
    ) -> Result<()> {
        Ok(())
    }

    fn OnGroupingParamChanged(
        &self,
        _newgroupingparam: *const GUID,
        _eventcontext: *const GUID,
    ) -> Result<()> {
        Ok(())
    }

    fn OnStateChanged(&self, _newstate: AudioSessionState) -> Result<()> {
        self.tx.send(MixerMsg::RefreshSessions);
        Ok(())
    }

    fn OnSessionDisconnected(&self, _disconnectreason: AudioSessionDisconnectReason) -> Result<()> {
        self.tx.send(MixerMsg::RefreshSessions);
        Ok(())
    }
}

struct RegisteredSession {
    control: IAudioSessionControl,
    callback: IAudioSessionEvents,
}

impl Drop for RegisteredSession {
    fn drop(&mut self) {
        unsafe {
            let _ = self.control.UnregisterAudioSessionNotification(&self.callback);
        }
    }
}

struct AppGroup {
    pid: u32,
    name: String,
    volume: f32,
    muted: bool,
    active: bool,
    controls: Vec<ISimpleAudioVolume>,
}

struct AudioEndpointState {
    _device: IMMDevice,
    device_id: String,
    device_name: String,
    devices: Vec<OutputDeviceSnapshot>,
    endpoint_volume: IAudioEndpointVolume,
    master_cb: IAudioEndpointVolumeCallback,
    session_mgr: IAudioSessionManager2,
    session_cb: IAudioSessionNotification,
    registered_sessions: Vec<RegisteredSession>,
    groups: BTreeMap<u32, AppGroup>,
    master_volume: f32,
    master_muted: bool,
}

impl AudioEndpointState {
    fn bind(
        enumerator: &IMMDeviceEnumerator,
        preferred_device_id: Option<&str>,
        tx: &MixerSender,
    ) -> Result<Self> {
        unsafe {
            let default_dev = enumerator.GetDefaultAudioEndpoint(eRender, eConsole).ok();
            let default_id = default_dev
                .as_ref()
                .and_then(|d| read_device_id(d));

            let devices = enumerate_output_devices(enumerator, default_id.as_deref());

            let (device, device_id) = if let Some(pref) = preferred_device_id.filter(|s| !s.is_empty()) {
                let pref_w: Vec<u16> = pref.encode_utf16().chain(std::iter::once(0)).collect();
                if let Ok(d) = enumerator.GetDevice(PCWSTR(pref_w.as_ptr())) {
                    (d, pref.to_string())
                } else {
                    let d = enumerator.GetDefaultAudioEndpoint(eRender, eConsole)?;
                    let id = read_device_id(&d).unwrap_or_default();
                    (d, id)
                }
            } else {
                let d = enumerator.GetDefaultAudioEndpoint(eRender, eConsole)?;
                let id = read_device_id(&d).unwrap_or_default();
                (d, id)
            };

            let device_name = devices
                .iter()
                .find(|d| d.id == device_id)
                .map(|d| d.name.clone())
                .or_else(|| read_device_friendly_name(&device))
                .unwrap_or_else(|| "Устройство вывода".to_string());

            let endpoint_volume: IAudioEndpointVolume = device.Activate(CLSCTX_ALL, None)?;
            let master_cb: IAudioEndpointVolumeCallback =
                MasterVolumeCallback { tx: tx.clone() }.into();
            endpoint_volume.RegisterControlChangeNotify(&master_cb)?;

            let session_mgr: IAudioSessionManager2 = device.Activate(CLSCTX_ALL, None)?;
            let session_cb: IAudioSessionNotification =
                SessionCreatedNotifier { tx: tx.clone() }.into();
            session_mgr.RegisterSessionNotification(&session_cb)?;

            let master_volume = endpoint_volume
                .GetMasterVolumeLevelScalar()
                .unwrap_or(0.5)
                .clamp(0.0, 1.0);
            let master_muted = endpoint_volume.GetMute().map(|b| b.as_bool()).unwrap_or(false);

            let mut state = Self {
                _device: device,
                device_id,
                device_name,
                devices,
                endpoint_volume,
                master_cb,
                session_mgr,
                session_cb,
                registered_sessions: Vec::new(),
                groups: BTreeMap::new(),
                master_volume,
                master_muted,
            };
            state.rebuild_sessions(tx);
            Ok(state)
        }
    }

    fn refresh_devices(&mut self, enumerator: &IMMDeviceEnumerator) {
        let default_id = unsafe {
            enumerator
                .GetDefaultAudioEndpoint(eRender, eConsole)
                .ok()
                .and_then(|d| read_device_id(&d))
        };
        self.devices = enumerate_output_devices(enumerator, default_id.as_deref());
        if let Some(found) = self.devices.iter().find(|d| d.id == self.device_id) {
            self.device_name = found.name.clone();
        }
    }

    fn refresh_master(&mut self) {
        unsafe {
            if let Ok(vol) = self.endpoint_volume.GetMasterVolumeLevelScalar() {
                self.master_volume = vol.clamp(0.0, 1.0);
            }
            if let Ok(muted) = self.endpoint_volume.GetMute() {
                self.master_muted = muted.as_bool();
            }
        }
    }

    fn rebuild_sessions(&mut self, tx: &MixerSender) {
        // Сначала сбрасываем старые подписки, чтобы COM-уведомления от них корректно отписались.
        self.registered_sessions.clear();
        self.groups.clear();

        let self_pid = std::process::id();

        let enumerator = match unsafe { self.session_mgr.GetSessionEnumerator() } {
            Ok(e) => e,
            Err(_) => return,
        };
        let count = unsafe { enumerator.GetCount().unwrap_or(0) };

        for idx in 0..count {
            let Ok(control) = (unsafe { enumerator.GetSession(idx) }) else {
                continue;
            };
            let Ok(control2) = control.cast::<IAudioSessionControl2>() else {
                continue;
            };

            if unsafe { control2.IsSystemSoundsSession() } == S_OK {
                continue;
            }
            let pid = unsafe { control2.GetProcessId().unwrap_or(0) };
            if pid == 0 || pid == self_pid || !is_process_alive(pid) {
                continue;
            }
            let state = unsafe { control.GetState().unwrap_or(AudioSessionStateExpired) };
            if state == AudioSessionStateExpired {
                continue;
            }
            let Ok(simple_vol) = control.cast::<ISimpleAudioVolume>() else {
                continue;
            };

            let events: IAudioSessionEvents = SessionEvents {
                pid,
                tx: tx.clone(),
            }
            .into();
            if unsafe { control.RegisterAudioSessionNotification(&events) }.is_err() {
                continue;
            }

            let is_active = state == AudioSessionStateActive;
            let vol = unsafe { simple_vol.GetMasterVolume().unwrap_or(1.0) }.clamp(0.0, 1.0);
            let muted = unsafe { simple_vol.GetMute().map(|b| b.as_bool()).unwrap_or(false) };

            let entry = self.groups.entry(pid).or_insert_with(|| AppGroup {
                pid,
                name: resolve_app_name(pid, &control),
                volume: vol,
                muted,
                active: is_active,
                controls: Vec::new(),
            });
            entry.active |= is_active;
            if is_active {
                entry.volume = vol;
                entry.muted = muted;
            }
            entry.controls.push(simple_vol);

            self.registered_sessions.push(RegisteredSession {
                control,
                callback: events,
            });
        }
    }

    fn snapshot(&self) -> MixerSnapshot {
        let mut apps: Vec<AppSessionSnapshot> = self
            .groups
            .values()
            .map(|g| AppSessionSnapshot {
                pid: g.pid,
                name: g.name.clone(),
                volume: g.volume,
                muted: g.muted,
                active: g.active,
            })
            .collect();
        // Активные аудиопотоки всегда сверху, далее стабильно по имени и PID.
        apps.sort_by(|a, b| {
            b.active
                .cmp(&a.active)
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
                .then_with(|| a.pid.cmp(&b.pid))
        });

        MixerSnapshot {
            master_volume: self.master_volume,
            master_muted: self.master_muted,
            has_mic: false,
            mic_volume: 0.0,
            mic_muted: true,
            selected_device_id: self.device_id.clone(),
            selected_device_name: self.device_name.clone(),
            devices: self.devices.clone(),
            apps,
        }
    }
}

impl Drop for AudioEndpointState {
    fn drop(&mut self) {
        self.registered_sessions.clear();
        unsafe {
            let _ = self
                .endpoint_volume
                .UnregisterControlChangeNotify(&self.master_cb);
            let _ = self
                .session_mgr
                .UnregisterSessionNotification(&self.session_cb);
        }
    }
}

pub struct MixerController {
    tx: MixerSender,
    worker: Option<JoinHandle<()>>,
}

impl MixerController {
    /// Запускает event-driven поток Core Audio (WASAPI) для общей и по-приложенческой громкости.
    pub fn start<F>(on_update: F) -> Self
    where
        F: Fn(MixerSnapshot) + Send + 'static,
    {
        let (tx_raw, rx) = mpsc::channel::<MixerMsg>();
        let tx = MixerSender::new(tx_raw);
        let tx_worker = tx.clone();

        let worker = thread::Builder::new()
            .name("win-island-mixer".into())
            .spawn(move || run_mixer_worker(tx_worker, rx, on_update))
            .ok();

        Self { tx, worker }
    }

    pub fn set_master_volume(&self, volume: f32) {
        self.tx
            .send(MixerMsg::SetMasterVolume(volume.clamp(0.0, 1.0)));
    }

    pub fn toggle_master_mute(&self) {
        self.tx.send(MixerMsg::ToggleMasterMute);
    }

    pub fn set_mic_volume(&self, volume: f32) {
        self.tx.send(MixerMsg::SetMicVolume(volume.clamp(0.0, 1.0)));
    }

    pub fn toggle_mic_mute(&self) {
        self.tx.send(MixerMsg::ToggleMicMute);
    }

    pub fn set_app_volume(&self, pid: u32, volume: f32) {
        self.tx.send(MixerMsg::SetAppVolume {
            pid,
            volume: volume.clamp(0.0, 1.0),
        });
    }

    pub fn toggle_app_mute(&self, pid: u32) {
        self.tx.send(MixerMsg::ToggleAppMute(pid));
    }

    /// Лёгкая принудительная синхронизация (вызывается таймером только когда островок развёрнут).
    pub fn refresh_now(&self) {
        self.tx.send(MixerMsg::SyncPoll);
    }

    /// Переключает отслеживаемое устройство вывода звука.
    pub fn select_device(&self, device_id: String) {
        self.tx.send(MixerMsg::SelectDevice(device_id));
    }
}

impl Drop for MixerController {
    fn drop(&mut self) {
        self.tx.send(MixerMsg::Shutdown);
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

fn run_mixer_worker<F>(tx: MixerSender, rx: mpsc::Receiver<MixerMsg>, on_update: F)
where
    F: Fn(MixerSnapshot) + Send + 'static,
{
    let com_initialized = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).is_ok() };

    let enumerator: Option<IMMDeviceEnumerator> =
        unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok() };
    let endpoint_client: Option<IMMNotificationClient> = enumerator.as_ref().and_then(|e| {
        let client: IMMNotificationClient = EndpointNotifier { tx: tx.clone() }.into();
        unsafe { e.RegisterEndpointNotificationCallback(&client).ok() }?;
        Some(client)
    });

    let mut selected_device_id: Option<String> = None;
    let mut endpoint = enumerator
        .as_ref()
        .and_then(|e| AudioEndpointState::bind(e, selected_device_id.as_deref(), &tx).ok());
    let mut mic = enumerator
        .as_ref()
        .and_then(|e| MicEndpointState::bind(e, &tx).ok());
    let mut last_emitted: Option<MixerSnapshot> = None;
    let build_snapshot = |ep: &Option<AudioEndpointState>, m: &Option<MicEndpointState>| {
        let mut snap = match ep {
            Some(ep) => ep.snapshot(),
            None => MixerSnapshot {
                master_volume: 0.0,
                master_muted: true,
                has_mic: false,
                mic_volume: 0.0,
                mic_muted: true,
                selected_device_id: String::new(),
                selected_device_name: "Нет устройств".to_string(),
                devices: Vec::new(),
                apps: Vec::new(),
            },
        };
        if let Some(m) = m {
            snap.has_mic = true;
            snap.mic_volume = m.volume;
            snap.mic_muted = m.muted;
        }
        snap
    };
    if endpoint.is_some() || mic.is_some() {
        let snap = build_snapshot(&endpoint, &mic);
        on_update(snap.clone());
        last_emitted = Some(snap);
    }

    while let Ok(first) = rx.recv() {
        let mut need_rebind = false;
        let mut need_mic_rebind = false;
        let mut need_refresh = false;
        let mut sync_master = false;
        let mut changed = false;
        let mut shutdown = false;
        let mut pending_master_vol: Option<f32> = None;
        let mut pending_mic_vol: Option<f32> = None;
        let mut pending_app_vols: BTreeMap<u32, f32> = BTreeMap::new();

        let mut handle_msg = |msg: MixerMsg| match msg {
            MixerMsg::DefaultDeviceChanged => need_rebind = true,
            MixerMsg::DefaultMicChanged => need_mic_rebind = true,
            MixerMsg::SelectDevice(id) => {
                selected_device_id = if id.is_empty() { None } else { Some(id) };
                need_rebind = true;
            }
            MixerMsg::RefreshSessions => need_refresh = true,
            MixerMsg::SyncPoll => {
                need_refresh = true;
                sync_master = true;
            }
            MixerMsg::MasterVolumeChanged { volume, muted } => {
                if let Some(ep) = endpoint.as_mut() {
                    pending_master_vol = None;
                    ep.master_volume = volume;
                    ep.master_muted = muted;
                    changed = true;
                }
            }
            MixerMsg::MicVolumeChanged { volume, muted } => {
                if let Some(m) = mic.as_mut() {
                    pending_mic_vol = None;
                    m.volume = volume;
                    m.muted = muted;
                    changed = true;
                }
            }
            MixerMsg::AppVolumeChanged { pid, volume, muted } => {
                if let Some(ep) = endpoint.as_mut() {
                    if let Some(group) = ep.groups.get_mut(&pid) {
                        pending_app_vols.remove(&pid);
                        group.volume = volume;
                        group.muted = muted;
                        changed = true;
                    }
                }
            }
            MixerMsg::SetMasterVolume(volume) => {
                pending_master_vol = Some(volume);
            }
            MixerMsg::ToggleMasterMute => {
                if let Some(ep) = endpoint.as_mut() {
                    let next = !ep.master_muted;
                    unsafe {
                        let _ = ep
                            .endpoint_volume
                            .SetMute(BOOL::from(next), &OUR_EVENT_CONTEXT);
                    }
                    ep.master_muted = next;
                    changed = true;
                }
            }
            MixerMsg::SetMicVolume(volume) => {
                pending_mic_vol = Some(volume);
            }
            MixerMsg::ToggleMicMute => {
                if let Some(m) = mic.as_mut() {
                    let next = !m.muted;
                    unsafe {
                        let _ = m
                            .endpoint_volume
                            .SetMute(BOOL::from(next), &OUR_EVENT_CONTEXT);
                    }
                    m.muted = next;
                    changed = true;
                }
            }
            MixerMsg::SetAppVolume { pid, volume } => {
                pending_app_vols.insert(pid, volume);
            }
            MixerMsg::ToggleAppMute(pid) => {
                if let Some(ep) = endpoint.as_mut() {
                    if let Some(group) = ep.groups.get_mut(&pid) {
                        let next = !group.muted;
                        for ctrl in &group.controls {
                            unsafe {
                                let _ = ctrl.SetMute(BOOL::from(next), &OUR_EVENT_CONTEXT);
                            }
                        }
                        group.muted = next;
                        changed = true;
                    }
                }
            }
            MixerMsg::Shutdown => shutdown = true,
        };

        handle_msg(first);
        // Коалесцируем пачку событий перетаскивания ползунка — применяем только последнее значение.
        while let Ok(next_msg) = rx.try_recv() {
            handle_msg(next_msg);
        }

        if shutdown {
            break;
        }

        if need_rebind {
            drop(endpoint.take());
            endpoint = enumerator
                .as_ref()
                .and_then(|e| AudioEndpointState::bind(e, selected_device_id.as_deref(), &tx).ok());
            changed = true;
        } else if need_refresh {
            if let Some(ep) = endpoint.as_mut() {
                if sync_master {
                    ep.refresh_master();
                    if let Some(e) = &enumerator {
                        ep.refresh_devices(e);
                    }
                }
                ep.rebuild_sessions(&tx);
                changed = true;
            }
            if sync_master {
                if let Some(m) = mic.as_mut() {
                    m.refresh();
                }
                changed = true;
            }
        }

        if need_mic_rebind {
            drop(mic.take());
            mic = enumerator
                .as_ref()
                .and_then(|e| MicEndpointState::bind(e, &tx).ok());
            changed = true;
        }

        if let Some(volume) = pending_master_vol {
            if let Some(ep) = endpoint.as_mut() {
                unsafe {
                    let _ = ep
                        .endpoint_volume
                        .SetMasterVolumeLevelScalar(volume, &OUR_EVENT_CONTEXT);
                }
                ep.master_volume = volume;
                if volume > 0.001 && ep.master_muted {
                    unsafe {
                        let _ = ep
                            .endpoint_volume
                            .SetMute(BOOL::from(false), &OUR_EVENT_CONTEXT);
                    }
                    ep.master_muted = false;
                }
                changed = true;
            }
        }

        if let Some(volume) = pending_mic_vol {
            if let Some(m) = mic.as_mut() {
                unsafe {
                    let _ = m
                        .endpoint_volume
                        .SetMasterVolumeLevelScalar(volume, &OUR_EVENT_CONTEXT);
                }
                m.volume = volume;
                if volume > 0.001 && m.muted {
                    unsafe {
                        let _ = m
                            .endpoint_volume
                            .SetMute(BOOL::from(false), &OUR_EVENT_CONTEXT);
                    }
                    m.muted = false;
                }
                changed = true;
            }
        }

        if !pending_app_vols.is_empty() {
            if let Some(ep) = endpoint.as_mut() {
                for (pid, volume) in pending_app_vols {
                    if let Some(group) = ep.groups.get_mut(&pid) {
                        for ctrl in &group.controls {
                            unsafe {
                                let _ = ctrl.SetMasterVolume(volume, &OUR_EVENT_CONTEXT);
                            }
                        }
                        group.volume = volume;
                        if volume > 0.001 && group.muted {
                            for ctrl in &group.controls {
                                unsafe {
                                    let _ = ctrl.SetMute(BOOL::from(false), &OUR_EVENT_CONTEXT);
                                }
                            }
                            group.muted = false;
                        }
                        changed = true;
                    }
                }
            }
        }

        if changed {
            let next_snap = build_snapshot(&endpoint, &mic);
            let should_emit = match &last_emitted {
                Some(prev) => !snapshots_equal(prev, &next_snap),
                None => true,
            };
            if should_emit {
                on_update(next_snap.clone());
                last_emitted = Some(next_snap);
            }
        }
    }

    drop(mic);
    drop(endpoint);
    if let (Some(e), Some(client)) = (enumerator, endpoint_client) {
        unsafe {
            let _ = e.UnregisterEndpointNotificationCallback(&client);
        }
    }
    if com_initialized {
        unsafe { CoUninitialize() };
    }
}

fn resolve_app_name(pid: u32, control: &IAudioSessionControl) -> String {
    if let Some(exe_name) = query_process_stem(pid) {
        return beautify_name(&exe_name);
    }

    if let Ok(pwstr) = unsafe { control.GetDisplayName() } {
        let name = unsafe { pwstr.to_string().unwrap_or_default() };
        unsafe {
            CoTaskMemFree(Some(pwstr.0 as *const c_void));
        }
        let trimmed = name.trim();
        if !trimmed.is_empty() && !trimmed.starts_with('@') {
            return trimmed.to_string();
        }
    }

    format!("PID {pid}")
}

fn query_process_stem(pid: u32) -> Option<String> {
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = vec![0u16; 512];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .is_ok();
        let _ = CloseHandle(handle);

        if !ok || len == 0 {
            return None;
        }
        let full_path = String::from_utf16_lossy(&buf[..len as usize]);
        Path::new(&full_path)
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
    }
}

fn is_process_alive(pid: u32) -> bool {
    unsafe {
        match OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
            Ok(handle) => {
                let mut exit_code: u32 = 0;
                let ok = GetExitCodeProcess(handle, &mut exit_code).is_ok();
                let _ = CloseHandle(handle);
                ok && exit_code == STILL_ACTIVE
            }
            // Если процесс уже завершился, Windows возвращает ERROR_INVALID_PARAMETER.
            // При отказе доступа (системный/повышенный процесс) не скрываем его.
            Err(err) => err.code() != HRESULT::from_win32(ERROR_INVALID_PARAMETER.0),
        }
    }
}

fn enumerate_output_devices(
    enumerator: &IMMDeviceEnumerator,
    default_id: Option<&str>,
) -> Vec<OutputDeviceSnapshot> {
    let mut list = Vec::new();
    let Ok(collection) = (unsafe { enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) })
    else {
        return list;
    };
    let count = unsafe { collection.GetCount().unwrap_or(0) };
    for idx in 0..count {
        let Ok(dev) = (unsafe { collection.Item(idx) }) else {
            continue;
        };
        let Some(id) = read_device_id(&dev) else {
            continue;
        };
        let name = read_device_friendly_name(&dev).unwrap_or_else(|| "Аудиовыход".to_string());
        let is_default = default_id.is_some_and(|def| def == id);
        list.push(OutputDeviceSnapshot {
            id,
            name,
            is_default,
        });
    }
    list.sort_by(|a, b| {
        b.is_default
            .cmp(&a.is_default)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    list
}

fn read_device_id(device: &IMMDevice) -> Option<String> {
    unsafe {
        let pwstr = device.GetId().ok()?;
        let s = pwstr.to_string().ok();
        CoTaskMemFree(Some(pwstr.0 as *const c_void));
        s
    }
}

fn read_device_friendly_name(device: &IMMDevice) -> Option<String> {
    unsafe {
        let store = device.OpenPropertyStore(STGM_READ).ok()?;
        let val = store.GetValue(&PKEY_DEVICE_FRIENDLY_NAME).ok()?;
        let s = val.to_string();
        if s.trim().is_empty() {
            None
        } else {
            Some(s.trim().to_string())
        }
    }
}

fn beautify_name(stem: &str) -> String {
    let mut chars = stem.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => stem.to_string(),
    }
}
