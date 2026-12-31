use std::collections::HashMap;
use std::ffi::c_void;
use std::ptr;
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Instant;

use windows::core::GUID;
use windows::Win32::Foundation::{CloseHandle, FILETIME, HANDLE};
use windows::Win32::System::SystemInformation::{
    GetTickCount, GlobalMemoryStatusEx, MEMORYSTATUSEX,
};
use windows::Win32::System::Threading::GetSystemTimes;
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

const PDH_FMT_DOUBLE: u32 = 0x0000_0200;
const PDH_MORE_DATA: u32 = 0x8000_07D2;
const FILE_MAP_READ: u32 = 0x0004;
const RTSS_SIGNATURE: u32 = 0x5254_5353; // "RTSS"

// --- ETW constants ---
const ETW_SESSION_NAME: &str = "WinIsland-DXGI-FPS";
const WNODE_FLAG_TRACED_GUID: u32 = 0x0002_0000;
const EVENT_TRACE_REAL_TIME_MODE: u32 = 0x0000_0100;
const EVENT_TRACE_CONTROL_STOP: u32 = 1;
const EVENT_CONTROL_CODE_ENABLE_PROVIDER: u32 = 1;
const PROCESS_TRACE_MODE_REAL_TIME: u32 = 0x0000_0100;
const PROCESS_TRACE_MODE_EVENT_RECORD: u32 = 0x1000_0000;
const TRACE_LEVEL_INFORMATION: u8 = 4;
const INVALID_PROCESSTRACE_HANDLE: u64 = u64::MAX;
const ERROR_ALREADY_EXISTS: u32 = 183;

// Microsoft-Windows-DXGI {CA11C036-0102-4A2D-A6AD-F03CFED5D3C9}
const DXGI_PROVIDER_GUID: GUID = GUID::from_u128(0xCA11C036_0102_4A2D_A6AD_F03CFED5D3C9);
const DXGI_PRESENT_START_EVENT_ID: u16 = 42;

// Microsoft-Windows-D3D9 {783ACA0A-790E-4D7F-8451-AA850511C6B9}
const D3D9_PROVIDER_GUID: GUID = GUID::from_u128(0x783ACA0A_790E_4D7F_8451_AA850511C6B9);
const D3D9_PRESENT_START_EVENT_ID: u16 = 1;

#[repr(C)]
#[derive(Clone, Copy)]
struct PdhFmtCounterValue {
    status: u32,
    double_value: f64,
}

#[repr(C)]
struct PdhFmtCounterValueItemW {
    sz_name: *mut u16,
    fmt_value: PdhFmtCounterValue,
}

#[repr(C)]
struct WnodeHeader {
    buffer_size: u32,
    provider_id: u32,
    historical_context: u64,
    time_stamp: i64,
    guid: GUID,
    client_context: u32,
    flags: u32,
}

#[repr(C)]
struct EventTraceProperties {
    wnode: WnodeHeader,
    buffer_size: u32,
    minimum_buffers: u32,
    maximum_buffers: u32,
    maximum_file_size: u32,
    log_file_mode: u32,
    flush_timer: u32,
    enable_flags: u32,
    age_limit: i32,
    number_of_buffers: u32,
    free_buffers: u32,
    events_lost: u32,
    buffers_written: u32,
    log_buffers_lost: u32,
    real_time_buffers_lost: u32,
    logger_thread_id: isize,
    log_file_name_offset: u32,
    logger_name_offset: u32,
}

#[repr(C)]
struct EventTracePropertiesBuf {
    props: EventTraceProperties,
    logger_name: [u16; 128],
    log_file_name: [u16; 16],
}

impl EventTracePropertiesBuf {
    fn new(session_name: &[u16]) -> Self {
        let total = std::mem::size_of::<Self>() as u32;
        let logger_offset = std::mem::size_of::<EventTraceProperties>() as u32;
        let mut buf: Self = unsafe { std::mem::zeroed() };
        buf.props.wnode.buffer_size = total;
        buf.props.wnode.client_context = 1; // QPC
        buf.props.wnode.flags = WNODE_FLAG_TRACED_GUID;
        buf.props.buffer_size = 64; // KB
        buf.props.minimum_buffers = 2;
        buf.props.maximum_buffers = 16;
        buf.props.log_file_mode = EVENT_TRACE_REAL_TIME_MODE;
        buf.props.flush_timer = 1; // flush every 1s
        buf.props.logger_name_offset = logger_offset;
        buf.props.log_file_name_offset = 0;

        let copy_len = session_name.len().min(buf.logger_name.len());
        buf.logger_name[..copy_len].copy_from_slice(&session_name[..copy_len]);
        buf
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct EventDescriptor {
    id: u16,
    version: u8,
    channel: u8,
    level: u8,
    opcode: u8,
    task: u16,
    keyword: u64,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct EventHeader {
    size: u16,
    header_type: u16,
    flags: u16,
    event_property: u16,
    thread_id: u32,
    process_id: u32,
    time_stamp: i64,
    provider_id: GUID,
    event_descriptor: EventDescriptor,
    processor_time: u64,
    activity_id: GUID,
}

#[repr(C)]
struct EventRecord {
    event_header: EventHeader,
    // Remaining fields omitted; we only read event_header.
}

#[repr(C)]
struct EventTraceLogfileW {
    log_file_name: *mut u16,
    logger_name: *mut u16,
    current_time: i64,
    buffers_read: u32,
    process_trace_mode: u32,
    current_event: [u8; 88], // EVENT_TRACE (unused in EVENT_RECORD mode)
    logfile_header: [u8; 280], // TRACE_LOGFILE_HEADER
    buffer_callback: Option<unsafe extern "system" fn(*mut c_void) -> u32>,
    buffer_size: u32,
    filled: u32,
    events_lost: u32,
    event_record_callback: Option<unsafe extern "system" fn(*mut EventRecord)>,
    is_kernel_trace: u32,
    context: *mut c_void,
}

#[link(name = "pdh")]
extern "system" {
    fn PdhOpenQueryW(
        sz_data_source: *const u16,
        dw_user_data: usize,
        ph_query: *mut isize,
    ) -> u32;
    fn PdhAddEnglishCounterW(
        h_query: isize,
        sz_full_counter_path: *const u16,
        dw_user_data: usize,
        ph_counter: *mut isize,
    ) -> u32;
    fn PdhCollectQueryData(h_query: isize) -> u32;
    fn PdhGetFormattedCounterArrayW(
        h_counter: isize,
        dw_format: u32,
        lpdw_buffer_size: *mut u32,
        lpdw_item_count: *mut u32,
        item_buffer: *mut PdhFmtCounterValueItemW,
    ) -> u32;
    fn PdhCloseQuery(h_query: isize) -> u32;
}

#[link(name = "advapi32")]
extern "system" {
    fn StartTraceW(
        trace_handle: *mut u64,
        instance_name: *const u16,
        properties: *mut EventTraceProperties,
    ) -> u32;
    fn ControlTraceW(
        trace_handle: u64,
        instance_name: *const u16,
        properties: *mut EventTraceProperties,
        control_code: u32,
    ) -> u32;
    fn EnableTraceEx2(
        trace_handle: u64,
        provider_id: *const GUID,
        control_code: u32,
        level: u8,
        match_any_keyword: u64,
        match_all_keyword: u64,
        timeout: u32,
        enable_parameters: *const c_void,
    ) -> u32;
    fn OpenTraceW(logfile: *mut EventTraceLogfileW) -> u64;
    fn ProcessTrace(
        handle_array: *const u64,
        handle_count: u32,
        start_time: *const FILETIME,
        end_time: *const FILETIME,
    ) -> u32;
    fn CloseTrace(trace_handle: u64) -> u32;
}

#[link(name = "kernel32")]
extern "system" {
    fn OpenFileMappingW(
        dw_desired_access: u32,
        b_inherit_handle: i32,
        lp_name: *const u16,
    ) -> *mut c_void;
    fn MapViewOfFile(
        h_file_mapping_object: *mut c_void,
        dw_desired_access: u32,
        dw_file_offset_high: u32,
        dw_file_offset_low: u32,
        dw_number_of_bytes_to_map: usize,
    ) -> *const c_void;
    fn UnmapViewOfFile(lp_base_address: *const c_void) -> i32;
}

// --- Global ETW callback target (only one active session per process) ---
static ETW_COUNTS: std::sync::OnceLock<Arc<Mutex<HashMap<u32, u32>>>> = std::sync::OnceLock::new();

unsafe extern "system" fn etw_event_record_callback(record: *mut EventRecord) {
    if record.is_null() {
        return;
    }
    let header = (*record).event_header;
    let is_present = (header.provider_id == DXGI_PROVIDER_GUID
        && header.event_descriptor.id == DXGI_PRESENT_START_EVENT_ID)
        || (header.provider_id == D3D9_PROVIDER_GUID
            && header.event_descriptor.id == D3D9_PRESENT_START_EVENT_ID);
    if !is_present {
        return;
    }
    let pid = header.process_id;
    if pid == 0 {
        return;
    }
    if let Some(map_arc) = ETW_COUNTS.get() {
        if let Ok(mut map) = map_arc.try_lock() {
            *map.entry(pid).or_insert(0) += 1;
        }
    }
}

struct EtwFpsTracer {
    session_handle: u64,
    trace_handle: u64,
    session_name_w: Vec<u16>,
    counts: Arc<Mutex<HashMap<u32, u32>>>,
    last_sample: Instant,
    worker: Option<JoinHandle<()>>,
}

impl EtwFpsTracer {
    fn start() -> Option<Self> {
        let session_name_w: Vec<u16> = ETW_SESSION_NAME
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();

        // Clean up any stale session from a previous crash/kill.
        let mut stop_props = EventTracePropertiesBuf::new(&session_name_w);
        unsafe {
            let _ = ControlTraceW(
                0,
                session_name_w.as_ptr(),
                &mut stop_props.props,
                EVENT_TRACE_CONTROL_STOP,
            );
        }

        let mut start_props = EventTracePropertiesBuf::new(&session_name_w);
        let mut session_handle: u64 = 0;
        let mut st = unsafe {
            StartTraceW(
                &mut session_handle,
                session_name_w.as_ptr(),
                &mut start_props.props,
            )
        };
        if st == ERROR_ALREADY_EXISTS {
            let mut retry_stop = EventTracePropertiesBuf::new(&session_name_w);
            unsafe {
                let _ = ControlTraceW(
                    0,
                    session_name_w.as_ptr(),
                    &mut retry_stop.props,
                    EVENT_TRACE_CONTROL_STOP,
                );
            }
            let mut retry_start = EventTracePropertiesBuf::new(&session_name_w);
            st = unsafe {
                StartTraceW(
                    &mut session_handle,
                    session_name_w.as_ptr(),
                    &mut retry_start.props,
                )
            };
        }
        if st != 0 || session_handle == 0 {
            return None;
        }

        // Enable DXGI and D3D9 providers (information level captures Present::Start).
        let dxgi_st = unsafe {
            EnableTraceEx2(
                session_handle,
                &DXGI_PROVIDER_GUID,
                EVENT_CONTROL_CODE_ENABLE_PROVIDER,
                TRACE_LEVEL_INFORMATION,
                0,
                0,
                0,
                ptr::null(),
            )
        };
        let _ = unsafe {
            EnableTraceEx2(
                session_handle,
                &D3D9_PROVIDER_GUID,
                EVENT_CONTROL_CODE_ENABLE_PROVIDER,
                TRACE_LEVEL_INFORMATION,
                0,
                0,
                0,
                ptr::null(),
            )
        };
        if dxgi_st != 0 {
            let mut abort_props = EventTracePropertiesBuf::new(&session_name_w);
            unsafe {
                let _ = ControlTraceW(
                    session_handle,
                    ptr::null(),
                    &mut abort_props.props,
                    EVENT_TRACE_CONTROL_STOP,
                );
            }
            return None;
        }

        let counts = ETW_COUNTS
            .get_or_init(|| Arc::new(Mutex::new(HashMap::new())))
            .clone();
        if let Ok(mut map) = counts.lock() {
            map.clear();
        }

        let mut logger_name = session_name_w.clone();
        let mut logfile: EventTraceLogfileW = unsafe { std::mem::zeroed() };
        logfile.logger_name = logger_name.as_mut_ptr();
        logfile.process_trace_mode = PROCESS_TRACE_MODE_REAL_TIME | PROCESS_TRACE_MODE_EVENT_RECORD;
        logfile.event_record_callback = Some(etw_event_record_callback);

        let trace_handle = unsafe { OpenTraceW(&mut logfile) };
        if trace_handle == INVALID_PROCESSTRACE_HANDLE {
            let mut abort_props = EventTracePropertiesBuf::new(&session_name_w);
            unsafe {
                let _ = ControlTraceW(
                    session_handle,
                    ptr::null(),
                    &mut abort_props.props,
                    EVENT_TRACE_CONTROL_STOP,
                );
            }
            return None;
        }

        let worker = thread::Builder::new()
            .name("win-island-etw-fps".into())
            .spawn(move || unsafe {
                let handles = [trace_handle];
                let _ = ProcessTrace(handles.as_ptr(), 1, ptr::null(), ptr::null());
            })
            .ok();

        if worker.is_none() {
            unsafe {
                let _ = CloseTrace(trace_handle);
                let mut abort_props = EventTracePropertiesBuf::new(&session_name_w);
                let _ = ControlTraceW(
                    session_handle,
                    ptr::null(),
                    &mut abort_props.props,
                    EVENT_TRACE_CONTROL_STOP,
                );
            }
            return None;
        }

        Some(Self {
            session_handle,
            trace_handle,
            session_name_w,
            counts,
            last_sample: Instant::now(),
            worker,
        })
    }

    fn sample_fps(&mut self) -> Option<u32> {
        let now = Instant::now();
        let elapsed = now.duration_since(self.last_sample).as_secs_f64();
        if elapsed < 0.25 {
            return None;
        }
        self.last_sample = now;

        let snapshot = {
            let Ok(mut map) = self.counts.lock() else {
                return None;
            };
            let cloned = map.clone();
            map.clear();
            cloned
        };

        if snapshot.is_empty() {
            return None;
        }

        let mut fg_pid: u32 = 0;
        unsafe {
            let fg = GetForegroundWindow();
            if !fg.is_invalid() {
                GetWindowThreadProcessId(fg, Some(&mut fg_pid));
            }
        }

        let count = if fg_pid != 0 {
            snapshot.get(&fg_pid).copied()
        } else {
            None
        }
        .or_else(|| {
            // Fallback: highest-frame-rate active process (excluding our own PID).
            let self_pid = std::process::id();
            snapshot
                .iter()
                .filter(|(&pid, _)| pid != self_pid)
                .max_by_key(|(_, &c)| c)
                .map(|(_, &c)| c)
        })?;

        let fps = (count as f64 / elapsed).round() as u32;
        if fps > 0 && fps <= 9999 {
            Some(fps)
        } else {
            None
        }
    }
}

impl Drop for EtwFpsTracer {
    fn drop(&mut self) {
        let mut stop_props = EventTracePropertiesBuf::new(&self.session_name_w);
        unsafe {
            let _ = ControlTraceW(
                self.session_handle,
                ptr::null(),
                &mut stop_props.props,
                EVENT_TRACE_CONTROL_STOP,
            );
            let _ = CloseTrace(self.trace_handle);
        }
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct PerfSnapshot {
    pub cpu_pct: u8,
    pub ram_pct: u8,
    pub gpu_pct: u8,
    /// Measured via ETW (`Microsoft-Windows-DXGI` / `D3D9`), falling back to RTSS if unavailable.
    pub fps: Option<u32>,
}

struct GpuPdh {
    query: isize,
    counter: isize,
    buf: Vec<u8>,
}

impl GpuPdh {
    fn open() -> Option<Self> {
        let mut query: isize = 0;
        let st = unsafe { PdhOpenQueryW(ptr::null(), 0, &mut query) };
        if st != 0 || query == 0 {
            return None;
        }
        let path: Vec<u16> = "\\GPU Engine(*engtype_3D)\\Utilization Percentage\0"
            .encode_utf16()
            .collect();
        let mut counter: isize = 0;
        let st = unsafe { PdhAddEnglishCounterW(query, path.as_ptr(), 0, &mut counter) };
        if st != 0 || counter == 0 {
            unsafe { PdhCloseQuery(query) };
            return None;
        }
        unsafe {
            let _ = PdhCollectQueryData(query);
        }
        Some(Self {
            query,
            counter,
            buf: Vec::new(),
        })
    }

    fn sample(&mut self) -> u8 {
        let st = unsafe { PdhCollectQueryData(self.query) };
        if st != 0 {
            return 0;
        }

        let mut buf_size: u32 = self.buf.len() as u32;
        let mut item_count: u32 = 0;
        let mut st = unsafe {
            PdhGetFormattedCounterArrayW(
                self.counter,
                PDH_FMT_DOUBLE,
                &mut buf_size,
                &mut item_count,
                if self.buf.is_empty() {
                    ptr::null_mut()
                } else {
                    self.buf.as_mut_ptr() as *mut PdhFmtCounterValueItemW
                },
            )
        };

        if st == PDH_MORE_DATA || (st == 0 && buf_size as usize > self.buf.len()) {
            let needed = (buf_size as usize).max(std::mem::size_of::<PdhFmtCounterValueItemW>());
            self.buf.resize(needed + 16, 0);
            buf_size = self.buf.len() as u32;
            item_count = 0;
            st = unsafe {
                PdhGetFormattedCounterArrayW(
                    self.counter,
                    PDH_FMT_DOUBLE,
                    &mut buf_size,
                    &mut item_count,
                    self.buf.as_mut_ptr() as *mut PdhFmtCounterValueItemW,
                )
            };
        }

        if st != 0 || item_count == 0 {
            return 0;
        }

        let items = unsafe {
            std::slice::from_raw_parts(
                self.buf.as_ptr() as *const PdhFmtCounterValueItemW,
                item_count as usize,
            )
        };

        let mut total_gpu: f64 = 0.0;
        for item in items {
            let v = item.fmt_value.double_value;
            if item.fmt_value.status == 0 && v.is_finite() && v > 0.0 {
                total_gpu += v;
            }
        }
        total_gpu.round().clamp(0.0, 100.0) as u8
    }
}

impl Drop for GpuPdh {
    fn drop(&mut self) {
        if self.query != 0 {
            unsafe {
                PdhCloseQuery(self.query);
            }
        }
    }
}

/// Zero-dependency Win32 CPU, RAM, GPU (PDH `engtype_3D`), and FPS (ETW DXGI/D3D9 + RTSS fallback).
pub struct SysMonitor {
    prev_idle: u64,
    prev_kernel: u64,
    prev_user: u64,
    primed: bool,
    gpu_pdh: Option<GpuPdh>,
    gpu_init_attempted: bool,
    etw_fps: Option<EtwFpsTracer>,
    etw_init_attempted: bool,
}

impl Default for SysMonitor {
    fn default() -> Self {
        Self::new()
    }
}

impl SysMonitor {
    pub fn new() -> Self {
        let mut s = Self {
            prev_idle: 0,
            prev_kernel: 0,
            prev_user: 0,
            primed: false,
            gpu_pdh: None,
            gpu_init_attempted: false,
            etw_fps: None,
            etw_init_attempted: false,
        };
        let _ = s.sample_cpu();
        s
    }

    /// Releases the PDH query and stops the ETW session when HUD is disabled or hidden.
    pub fn release_gpu(&mut self) {
        self.gpu_pdh = None;
        self.gpu_init_attempted = false;
        self.etw_fps = None;
        self.etw_init_attempted = false;
    }

    pub fn sample(&mut self) -> PerfSnapshot {
        let cpu_pct = self.sample_cpu();
        let ram_pct = sample_ram();

        if !self.gpu_init_attempted {
            self.gpu_init_attempted = true;
            self.gpu_pdh = GpuPdh::open();
        }
        let gpu_pct = self.gpu_pdh.as_mut().map(|g| g.sample()).unwrap_or(0);

        if !self.etw_init_attempted {
            self.etw_init_attempted = true;
            self.etw_fps = EtwFpsTracer::start();
        }
        let fps = self
            .etw_fps
            .as_mut()
            .and_then(|e| e.sample_fps())
            .or_else(sample_rtss_fps);

        PerfSnapshot {
            cpu_pct,
            ram_pct,
            gpu_pct,
            fps,
        }
    }

    fn sample_cpu(&mut self) -> u8 {
        let mut idle = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();

        let ok = unsafe {
            GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)).is_ok()
        };
        if !ok {
            return 0;
        }

        let idle_u = filetime_to_u64(idle);
        let kernel_u = filetime_to_u64(kernel);
        let user_u = filetime_to_u64(user);

        if !self.primed {
            self.prev_idle = idle_u;
            self.prev_kernel = kernel_u;
            self.prev_user = user_u;
            self.primed = true;
            return 0;
        }

        let d_idle = idle_u.saturating_sub(self.prev_idle);
        let d_kernel = kernel_u.saturating_sub(self.prev_kernel);
        let d_user = user_u.saturating_sub(self.prev_user);
        let total = d_kernel.saturating_add(d_user);

        self.prev_idle = idle_u;
        self.prev_kernel = kernel_u;
        self.prev_user = user_u;

        if total == 0 {
            return 0;
        }

        let busy = total.saturating_sub(d_idle);
        let pct = (busy as f64 * 100.0 / total as f64).round();
        pct.clamp(0.0, 100.0) as u8
    }
}

fn sample_ram() -> u8 {
    let mut mem = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    let ok = unsafe { GlobalMemoryStatusEx(&mut mem).is_ok() };
    if ok {
        mem.dwMemoryLoad.min(100) as u8
    } else {
        0
    }
}

/// Optional fallback if ETW returned no events and RTSS is running.
fn sample_rtss_fps() -> Option<u32> {
    let name: Vec<u16> = "RTSSSharedMemoryV2\0".encode_utf16().collect();
    let h_map = unsafe { OpenFileMappingW(FILE_MAP_READ, 0, name.as_ptr()) };
    if h_map.is_null() {
        return None;
    }

    let base = unsafe { MapViewOfFile(h_map, FILE_MAP_READ, 0, 0, 0) };
    if base.is_null() {
        unsafe {
            let _ = CloseHandle(HANDLE(h_map));
        }
        return None;
    }

    let fps = unsafe { read_rtss_fps_from_view(base as *const u8) };

    unsafe {
        UnmapViewOfFile(base);
        let _ = CloseHandle(HANDLE(h_map));
    }
    fps
}

unsafe fn read_rtss_fps_from_view(base: *const u8) -> Option<u32> {
    let read_u32 = |offset: usize| -> u32 {
        ptr::read_unaligned(base.add(offset) as *const u32)
    };

    let sig = read_u32(0);
    if sig != RTSS_SIGNATURE {
        return None;
    }

    let version = read_u32(4);
    if version < 0x0002_0000 {
        return None;
    }

    let entry_size = read_u32(8) as usize;
    let arr_offset = read_u32(12) as usize;
    let arr_size = read_u32(16) as usize;
    if entry_size < 284 || arr_size == 0 || arr_size > 1024 {
        return None;
    }

    let mut fg_pid: u32 = 0;
    let fg = GetForegroundWindow();
    if !fg.is_invalid() {
        GetWindowThreadProcessId(fg, Some(&mut fg_pid));
    }

    let now = GetTickCount();
    let mut best_fg: Option<u32> = None;
    let mut best_any: Option<(u32, u32)> = None;

    for i in 0..arr_size {
        let entry = arr_offset + i * entry_size;
        let pid = read_u32(entry);
        if pid == 0 {
            continue;
        }
        let time0 = read_u32(entry + 268);
        let time1 = read_u32(entry + 272);
        let frames = read_u32(entry + 276);
        let frame_time_us = read_u32(entry + 280);

        if time1 == 0 {
            continue;
        }
        let age = now.wrapping_sub(time1);
        if age > 2500 {
            continue;
        }

        let dt = time1.wrapping_sub(time0);
        let computed = if dt > 0 && frames > 0 {
            (frames as f64 * 1000.0 / dt as f64).round() as u32
        } else if frame_time_us > 0 {
            (1_000_000.0 / frame_time_us as f64).round() as u32
        } else {
            continue;
        };

        if computed == 0 || computed > 9999 {
            continue;
        }

        if pid == fg_pid && fg_pid != 0 {
            best_fg = Some(computed);
            break;
        }
        if best_any.map(|(best_age, _)| age < best_age).unwrap_or(true) {
            best_any = Some((age, computed));
        }
    }

    best_fg.or_else(|| best_any.map(|(_, fps)| fps))
}

fn filetime_to_u64(ft: FILETIME) -> u64 {
    ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64)
}
