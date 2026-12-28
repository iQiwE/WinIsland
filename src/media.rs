use std::sync::mpsc::{self, Sender};
use std::thread::{self, JoinHandle};

use windows::Foundation::{EventRegistrationToken, TypedEventHandler};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as GsmtcSession,
    GlobalSystemMediaTransportControlsSessionManager as GsmtcManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as PlaybackStatus,
};
use windows::Storage::Streams::{DataReader, IRandomAccessStreamReference};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppRGBA, IWICBitmapSource, IWICImagingFactory,
    WICBitmapDitherTypeNone, WICBitmapInterpolationModeLinear, WICBitmapPaletteTypeCustom,
    WICDecodeMetadataCacheOnDemand, WICRect,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};

const MAX_COVER_BYTES: u64 = 16 * 1024 * 1024;
const COVER_SIZE_PX: u32 = 96;

#[derive(Debug, Clone)]
pub struct CoverArt {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

#[derive(Debug, Clone)]
pub enum CoverUpdate {
    Keep,
    Clear,
    Set(CoverArt),
}

#[derive(Debug, Clone)]
pub struct MediaUpdate {
    pub has_media: bool,
    pub title: String,
    pub artist: String,
    pub is_playing: bool,
    pub cover: CoverUpdate,
}

impl MediaUpdate {
    pub fn empty() -> Self {
        Self {
            has_media: false,
            title: String::new(),
            artist: String::new(),
            is_playing: false,
            cover: CoverUpdate::Clear,
        }
    }
}

enum MediaMsg {
    SessionChanged,
    PropertiesChanged,
    PlaybackChanged,
    TogglePlayPause,
    Next,
    Previous,
    Shutdown,
}

struct ActiveSession {
    session: GsmtcSession,
    props_token: EventRegistrationToken,
    playback_token: EventRegistrationToken,
}

impl ActiveSession {
    fn attach(session: GsmtcSession, tx: &Sender<MediaMsg>) -> windows::core::Result<Self> {
        let tx_props = tx.clone();
        let props_token = session.MediaPropertiesChanged(&TypedEventHandler::new(
            move |_sender, _args| {
                let _ = tx_props.send(MediaMsg::PropertiesChanged);
                Ok(())
            },
        ))?;

        let tx_playback = tx.clone();
        let playback_token = session.PlaybackInfoChanged(&TypedEventHandler::new(
            move |_sender, _args| {
                let _ = tx_playback.send(MediaMsg::PlaybackChanged);
                Ok(())
            },
        ))?;

        Ok(Self {
            session,
            props_token,
            playback_token,
        })
    }

    fn detach(self) {
        let _ = self.session.RemoveMediaPropertiesChanged(self.props_token);
        let _ = self.session.RemovePlaybackInfoChanged(self.playback_token);
    }
}

pub struct MediaController {
    tx: Sender<MediaMsg>,
    worker: Option<JoinHandle<()>>,
}

impl MediaController {
    /// Запускает event-driven поток WinRT GSMTC (без tokio и без polling-таймеров).
    pub fn start<F>(on_update: F) -> Self
    where
        F: Fn(MediaUpdate) + Send + 'static,
    {
        let (tx, rx) = mpsc::channel::<MediaMsg>();
        let tx_worker = tx.clone();

        let worker = thread::Builder::new()
            .name("win-island-media".into())
            .spawn(move || run_media_worker(tx_worker, rx, on_update))
            .ok();

        Self { tx, worker }
    }

    pub fn toggle_play_pause(&self) {
        let _ = self.tx.send(MediaMsg::TogglePlayPause);
    }

    pub fn next(&self) {
        let _ = self.tx.send(MediaMsg::Next);
    }

    pub fn previous(&self) {
        let _ = self.tx.send(MediaMsg::Previous);
    }
}

impl Drop for MediaController {
    fn drop(&mut self) {
        let _ = self.tx.send(MediaMsg::Shutdown);
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

fn run_media_worker<F>(
    tx: Sender<MediaMsg>,
    rx: mpsc::Receiver<MediaMsg>,
    on_update: F,
) where
    F: Fn(MediaUpdate) + Send + 'static,
{
    let com_initialized = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).is_ok() };

    let manager = match GsmtcManager::RequestAsync().and_then(|op| op.get()) {
        Ok(m) => m,
        Err(_) => {
            on_update(MediaUpdate::empty());
            if com_initialized {
                unsafe { CoUninitialize() };
            }
            return;
        }
    };

    let tx_cur = tx.clone();
    let cur_token = manager
        .CurrentSessionChanged(&TypedEventHandler::new(move |_sender, _args| {
            let _ = tx_cur.send(MediaMsg::SessionChanged);
            Ok(())
        }))
        .ok();

    let tx_all = tx.clone();
    let all_token = manager
        .SessionsChanged(&TypedEventHandler::new(move |_sender, _args| {
            let _ = tx_all.send(MediaMsg::SessionChanged);
            Ok(())
        }))
        .ok();

    let mut active: Option<ActiveSession> = None;
    let mut last_track_key: Option<(String, String)> = None;
    let mut last_had_cover = false;

    rebind_session(
        &manager,
        &tx,
        &mut active,
        &mut last_track_key,
        &mut last_had_cover,
        &on_update,
    );

    while let Ok(first) = rx.recv() {
        let mut need_rebind = false;
        let mut need_props = false;
        let mut need_playback = false;
        let mut force_cover = false;
        let mut shutdown = false;

        let mut handle_msg = |msg: MediaMsg| match msg {
            MediaMsg::SessionChanged => need_rebind = true,
            MediaMsg::PropertiesChanged => {
                need_props = true;
                force_cover = true;
            }
            MediaMsg::PlaybackChanged => need_playback = true,
            MediaMsg::TogglePlayPause => {
                if let Some(a) = &active {
                    if let Ok(op) = a.session.TryTogglePlayPauseAsync() {
                        let _ = op.get();
                    }
                }
            }
            MediaMsg::Next => {
                if let Some(a) = &active {
                    if let Ok(op) = a.session.TrySkipNextAsync() {
                        let _ = op.get();
                    }
                }
            }
            MediaMsg::Previous => {
                if let Some(a) = &active {
                    if let Ok(op) = a.session.TrySkipPreviousAsync() {
                        let _ = op.get();
                    }
                }
            }
            MediaMsg::Shutdown => shutdown = true,
        };

        handle_msg(first);
        // Коалесцируем уже пришедшую пачку событий без ожидания и без sleep.
        while let Ok(next_msg) = rx.try_recv() {
            handle_msg(next_msg);
        }

        if shutdown {
            break;
        }

        if need_rebind {
            rebind_session(
                &manager,
                &tx,
                &mut active,
                &mut last_track_key,
                &mut last_had_cover,
                &on_update,
            );
        } else if need_props || need_playback {
            if let Some(a) = &active {
                let fetch_cover = need_props && force_cover;
                publish_snapshot(
                    &a.session,
                    fetch_cover,
                    &mut last_track_key,
                    &mut last_had_cover,
                    &on_update,
                );
            } else {
                on_update(MediaUpdate::empty());
            }
        }
    }

    if let Some(a) = active.take() {
        a.detach();
    }
    if let Some(tok) = cur_token {
        let _ = manager.RemoveCurrentSessionChanged(tok);
    }
    if let Some(tok) = all_token {
        let _ = manager.RemoveSessionsChanged(tok);
    }
    if com_initialized {
        unsafe { CoUninitialize() };
    }
}

fn rebind_session<F>(
    manager: &GsmtcManager,
    tx: &Sender<MediaMsg>,
    active: &mut Option<ActiveSession>,
    last_track_key: &mut Option<(String, String)>,
    last_had_cover: &mut bool,
    on_update: &F,
) where
    F: Fn(MediaUpdate),
{
    if let Some(old) = active.take() {
        old.detach();
    }

    match manager.GetCurrentSession() {
        Ok(session) => {
            if let Ok(attached) = ActiveSession::attach(session.clone(), tx) {
                *active = Some(attached);
            }
            publish_snapshot(&session, true, last_track_key, last_had_cover, on_update);
        }
        Err(_) => {
            *last_track_key = None;
            *last_had_cover = false;
            on_update(MediaUpdate::empty());
        }
    }
}

fn publish_snapshot<F>(
    session: &GsmtcSession,
    allow_cover_refresh: bool,
    last_track_key: &mut Option<(String, String)>,
    last_had_cover: &mut bool,
    on_update: &F,
) where
    F: Fn(MediaUpdate),
{
    let is_playing = session
        .GetPlaybackInfo()
        .and_then(|info| info.PlaybackStatus())
        .map(|status| status == PlaybackStatus::Playing)
        .unwrap_or(false);

    let props = match session.TryGetMediaPropertiesAsync().and_then(|op| op.get()) {
        Ok(p) => p,
        Err(_) => {
            if let Some((title, artist)) = last_track_key.clone() {
                on_update(MediaUpdate {
                    has_media: true,
                    title,
                    artist,
                    is_playing,
                    cover: CoverUpdate::Keep,
                });
            }
            return;
        }
    };

    let title = props.Title().map(|s| s.to_string()).unwrap_or_default();
    let artist = props.Artist().map(|s| s.to_string()).unwrap_or_default();
    let display_title = if title.is_empty() {
        "Без названия".to_string()
    } else {
        title
    };

    let key = (display_title.clone(), artist.clone());
    let track_changed = last_track_key.as_ref() != Some(&key);

    let cover = if track_changed || allow_cover_refresh {
        if let Ok(thumb_ref) = props.Thumbnail() {
            match read_and_decode_cover(&thumb_ref) {
                Some(art) => {
                    *last_had_cover = true;
                    CoverUpdate::Set(art)
                }
                None => {
                    *last_had_cover = false;
                    CoverUpdate::Clear
                }
            }
        } else {
            *last_had_cover = false;
            CoverUpdate::Clear
        }
    } else {
        CoverUpdate::Keep
    };

    *last_track_key = Some(key);

    on_update(MediaUpdate {
        has_media: true,
        title: display_title,
        artist,
        is_playing,
        cover,
    });
}

fn read_and_decode_cover(thumb_ref: &IRandomAccessStreamReference) -> Option<CoverArt> {
    let stream = thumb_ref.OpenReadAsync().ok()?.get().ok()?;
    let size = stream.Size().ok()?;
    if size == 0 || size > MAX_COVER_BYTES {
        return None;
    }

    let input = stream.GetInputStreamAt(0).ok()?;
    let reader = DataReader::CreateDataReader(&input).ok()?;
    let loaded = reader.LoadAsync(size as u32).ok()?.get().ok()? as usize;
    if loaded == 0 {
        return None;
    }

    let mut bytes = vec![0u8; loaded];
    reader.ReadBytes(&mut bytes).ok()?;

    let decoded = decode_and_scale_wic(&bytes, COVER_SIZE_PX)?;
    Some(decoded)
}

/// Декодирует изображение (PNG/JPEG/BMP/WebP) через системный Windows Imaging Component
/// с центр-кропом и масштабированием до `target_px × target_px` в RGBA8 без крейта `image`.
fn decode_and_scale_wic(bytes: &[u8], target_px: u32) -> Option<CoverArt> {
    if bytes.is_empty() || target_px == 0 {
        return None;
    }

    unsafe {
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;

        let stream = factory.CreateStream().ok()?;
        stream.InitializeFromMemory(bytes).ok()?;

        let decoder = factory
            .CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)
            .ok()?;

        let frame = decoder.GetFrame(0).ok()?;

        let mut src_w: u32 = 0;
        let mut src_h: u32 = 0;
        frame.GetSize(&mut src_w, &mut src_h).ok()?;
        if src_w == 0 || src_h == 0 {
            return None;
        }

        // Центр-кроп до квадрата (аналог resize_to_fill).
        let source: IWICBitmapSource = if src_w != src_h {
            let side = src_w.min(src_h);
            let rect = WICRect {
                X: ((src_w - side) / 2) as i32,
                Y: ((src_h - side) / 2) as i32,
                Width: side as i32,
                Height: side as i32,
            };
            let clipper = factory.CreateBitmapClipper().ok()?;
            clipper.Initialize(&frame, &rect).ok()?;
            clipper.into()
        } else {
            frame.into()
        };

        let scaler = factory.CreateBitmapScaler().ok()?;
        scaler
            .Initialize(
                &source,
                target_px,
                target_px,
                WICBitmapInterpolationModeLinear,
            )
            .ok()?;

        let converter = factory.CreateFormatConverter().ok()?;
        converter
            .Initialize(
                &scaler,
                &GUID_WICPixelFormat32bppRGBA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )
            .ok()?;

        let stride = target_px.checked_mul(4)?;
        let buf_len = stride.checked_mul(target_px)? as usize;
        let mut rgba = vec![0u8; buf_len];
        converter
            .CopyPixels(std::ptr::null(), stride, &mut rgba)
            .ok()?;

        Some(CoverArt {
            width: target_px,
            height: target_px,
            rgba,
        })
    }
}
