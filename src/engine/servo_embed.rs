//! Phase 6 Prototype: Direct Servo Engine Embedding & WebViewDelegate Architecture
//!
//! Replaces the cropped `servoshell.exe` child OS window with a direct embedded
//! viewport inside Nexora (`ServoEmbedPrototype`), aligned 1:1 with the `servo 0.8.0`
//! `WebViewDelegate` contract (`ServoEmbedDelegate`).
//!
//! Also inspects whether the host has the native C/C++/CMake/GStreamer toolchain
//! required to compile the full `servo = "0.8.0"` crate in-process (`NativeToolchainStatus`).

use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use windows::core::{w, Interface};
use windows::Win32::Foundation::{
    CloseHandle, COLORREF, HANDLE, HWND, LPARAM, LRESULT, RECT, WAIT_OBJECT_0, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontW, CreateSolidBrush, DeleteObject, DrawTextW, EndPaint, FillRect,
    InvalidateRect, SelectObject, SetBkMode, SetTextColor, StretchDIBits, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, DT_CENTER, DT_END_ELLIPSIS, DT_SINGLELINE,
    DT_WORDBREAK, HFONT, PAINTSTRUCT, SRCCOPY, TRANSPARENT,
};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppBGRA, IWICImagingFactory,
    WICConvertBitmapSource, WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
    SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetWindowLongPtrW, MoveWindow, PostMessageW,
    RegisterClassW, SetWindowLongPtrW, ShowWindow, BS_PUSHBUTTON, GWLP_USERDATA, SW_HIDE,
    SW_SHOW, WINDOW_EX_STYLE, WINDOW_STYLE, WM_APP, WM_COMMAND, WM_CREATE,
    WM_DESTROY, WM_ERASEBKGND, WM_LBUTTONDOWN, WM_MOUSEWHEEL, WM_PAINT, WM_SETFONT, WNDCLASSW,
    WS_CHILD, WS_CLIPCHILDREN, WS_VISIBLE,
};

use crate::core::error::{NexoraError, Result};
use crate::engine::servo_backend::{
    alloc_loopback_port, wd_create_session, wd_exec_script, wd_navigate, ServoBackend,
};
use crate::media::audio_mute::set_process_audio_muted;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const IDC_EMBED_RELOAD_BTN: usize = 52_001;
const WM_EMBED_FRAME_READY: u32 = WM_APP + 141;

/// Matches `servo::LoadStatus` from `servo 0.8.0`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum EmbedLoadStatus {
    Started,
    HeadParsed,
    Complete,
}

/// Matches `servo::MediaSessionEvent` surface notifications used by tabs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum EmbedMediaEvent {
    PlaybackStarted,
    PlaybackPaused,
    PlaybackStopped,
}

/// History snapshot passed to `ServoEmbedDelegate::notify_history_changed`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EmbedHistoryUpdate {
    pub entries: Vec<String>,
    pub current_index: usize,
}

/// Phase 6 host delegate contract aligned 1:1 with `servo::WebViewDelegate` (Servo 0.8.0).
pub trait ServoEmbedDelegate: Send + Sync {
    fn notify_url_changed(&self, new_url: &str);
    fn notify_title_changed(&self, new_title: Option<&str>);
    fn notify_load_status_changed(&self, status: EmbedLoadStatus);
    fn notify_history_changed(&self, history: EmbedHistoryUpdate);
    fn notify_media_session_event(&self, event: EmbedMediaEvent);
    fn notify_crashed(&self, reason: &str, backtrace: Option<&str>);
}

/// Thread-safe delegate state consumed by both the UI host and tests.
#[derive(Debug, Default)]
pub struct NativeEmbedState {
    pub url: Mutex<String>,
    pub title: Mutex<String>,
    pub load_status: Mutex<Option<EmbedLoadStatus>>,
    pub crashed_reason: Mutex<Option<String>>,
    pub history_entries: Mutex<Vec<String>>,
    pub history_index: Mutex<usize>,
    pub playing_media: AtomicBool,
}

impl ServoEmbedDelegate for NativeEmbedState {
    fn notify_url_changed(&self, new_url: &str) {
        if let Ok(mut u) = self.url.lock() {
            *u = new_url.to_string();
        }
    }

    fn notify_title_changed(&self, new_title: Option<&str>) {
        if let Ok(mut t) = self.title.lock() {
            *t = new_title.unwrap_or("New Tab").to_string();
        }
    }

    fn notify_load_status_changed(&self, status: EmbedLoadStatus) {
        if let Ok(mut s) = self.load_status.lock() {
            *s = Some(status);
        }
    }

    fn notify_history_changed(&self, history: EmbedHistoryUpdate) {
        if let Ok(mut e) = self.history_entries.lock() {
            *e = history.entries;
        }
        if let Ok(mut idx) = self.history_index.lock() {
            *idx = history.current_index;
        }
    }

    fn notify_media_session_event(&self, event: EmbedMediaEvent) {
        let is_playing = matches!(event, EmbedMediaEvent::PlaybackStarted);
        self.playing_media.store(is_playing, Ordering::Relaxed);
    }

    fn notify_crashed(&self, reason: &str, _backtrace: Option<&str>) {
        if let Ok(mut r) = self.crashed_reason.lock() {
            *r = Some(reason.to_string());
        }
    }
}

/// Diagnostic probe of native C/C++/GStreamer build tools needed to compile `servo = "0.8.0"` directly.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NativeToolchainStatus {
    pub has_msvc_cl: bool,
    pub has_msvc_link: bool,
    pub has_gcc: bool,
    pub has_cmake: bool,
    pub has_ninja: bool,
    pub has_gstreamer_sdk: bool,
    pub in_process_crate_buildable: bool,
    pub missing_requirements: Vec<String>,
}

fn which_on_path(bin: &str) -> bool {
    let Some(path_var) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&path_var).any(|dir| dir.join(bin).is_file())
}

pub fn detect_native_build_toolchain() -> NativeToolchainStatus {
    let has_msvc_cl = which_on_path("cl.exe");
    let has_msvc_link = which_on_path("link.exe");
    let has_gcc = which_on_path("gcc.exe");
    let has_cmake = which_on_path("cmake.exe");
    let has_ninja = which_on_path("ninja.exe");
    let has_gstreamer_sdk = std::env::var_os("GSTREAMER_1_0_ROOT_MSVC_X86_64").is_some()
        || std::env::var_os("GSTREAMER_1_0_ROOT_X86_64").is_some();

    let mut missing = Vec::new();
    if !(has_msvc_cl && has_msvc_link) && !has_gcc {
        missing.push("C/C++ compiler & linker (MSVC cl.exe/link.exe or MinGW gcc.exe for mozjs_sys/glslopt)".into());
    }
    if !has_cmake {
        missing.push("CMake (cmake.exe for Servo native sub-builds)".into());
    }
    if !has_gstreamer_sdk {
        missing.push("GStreamer 1.0 Development SDK (GSTREAMER_1_0_ROOT_MSVC_X86_64)".into());
    }

    let in_process_crate_buildable = ((has_msvc_cl && has_msvc_link) || has_gcc)
        && has_cmake
        && has_gstreamer_sdk;

    NativeToolchainStatus {
        has_msvc_cl,
        has_msvc_link,
        has_gcc,
        has_cmake,
        has_ninja,
        has_gstreamer_sdk,
        in_process_crate_buildable,
        missing_requirements: missing,
    }
}

/// Decoded RGBA/BGRA compositor frame returned from Servo's offscreen output.
#[derive(Clone, Default)]
pub struct EmbeddedFrame {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
    pub frame_seq: u64,
    pub last_capture_ms: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmbedProtoHealth {
    Starting,
    Ready,
    Crashed,
    FailedLaunch,
}

struct EmbedShared {
    pid: u32,
    wd_port: u16,
    wd_session: Mutex<Option<String>>,
    url: Mutex<String>,
    title: Mutex<String>,
    health: Mutex<EmbedProtoHealth>,
    error_reason: Mutex<Option<String>>,
    frame: Mutex<EmbeddedFrame>,
    closed: AtomicBool,
    muted: AtomicBool,
    zoom_bits: AtomicU64,
    dpi_bits: AtomicU64,
    width_px: AtomicU64,
    height_px: AtomicU64,
}

struct EmbedWndState {
    proto_hwnd: HWND,
    reload_btn: HWND,
    title_font: HFONT,
    body_font: HFONT,
    shared: Arc<Mutex<Option<Arc<EmbedShared>>>>,
    reload_requested: Arc<AtomicBool>,
}

struct JobWrap(HANDLE);
impl Drop for JobWrap {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

/// Live Phase 6 embedded Servo view inside Nexora's host window without a separate cropped `servoshell` OS window.
pub struct ServoEmbedPrototype {
    parent_hwnd: HWND,
    canvas_hwnd: HWND,
    state_ptr: *mut EmbedWndState,
    servo_exe: PathBuf,
    cert_path: Option<PathBuf>,
    profile_dir: PathBuf,
    is_private: bool,
    bounds: RECT,
    dpi_scale: f64,
    child: Option<Child>,
    shared: Option<Arc<EmbedShared>>,
    shared_slot: Arc<Mutex<Option<Arc<EmbedShared>>>>,
    reload_requested: Arc<AtomicBool>,
    delegate: Arc<NativeEmbedState>,
    _job: Option<JobWrap>,
}

impl ServoEmbedPrototype {
    pub fn new(
        parent_hwnd: HWND,
        bounds: RECT,
        data_dir: &std::path::Path,
        initial_url: &str,
        is_private: bool,
    ) -> Result<Self> {
        let servo_exe = ServoBackend::find_servo_executable().ok_or_else(|| {
            NexoraError::Engine("servoshell.exe not found in runtimes/servo/servo".into())
        })?;
        let cert_path = ServoBackend::resolve_cert_bundle(&servo_exe);
        let profile_dir = data_dir.join("ServoProfile");
        let _ = std::fs::create_dir_all(&profile_dir);

        let dpi_scale = Self::query_hwnd_dpi_scale(parent_hwnd);
        let job = unsafe {
            match CreateJobObjectW(None, None) {
                Ok(h) if !h.is_invalid() => {
                    let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
                    info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                    let _ = SetInformationJobObject(
                        h,
                        JobObjectExtendedLimitInformation,
                        &info as *const _ as *const _,
                        std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                    );
                    Some(JobWrap(h))
                }
                _ => None,
            }
        };

        let shared_slot: Arc<Mutex<Option<Arc<EmbedShared>>>> = Arc::new(Mutex::new(None));
        let reload_requested = Arc::new(AtomicBool::new(false));
        let (canvas_hwnd, state_ptr) =
            Self::create_canvas_hwnd(parent_hwnd, bounds, shared_slot.clone(), reload_requested.clone())?;

        let delegate = Arc::new(NativeEmbedState::default());
        delegate.notify_url_changed(initial_url);

        let mut proto = Self {
            parent_hwnd,
            canvas_hwnd,
            state_ptr,
            servo_exe,
            cert_path,
            profile_dir,
            is_private,
            bounds,
            dpi_scale,
            child: None,
            shared: None,
            shared_slot,
            reload_requested,
            delegate,
            _job: job,
        };
        proto.launch_worker(initial_url)?;
        Ok(proto)
    }

    pub fn query_hwnd_dpi_scale(hwnd: HWND) -> f64 {
        let dpi = unsafe { GetDpiForWindow(hwnd) };
        if dpi == 0 {
            1.0
        } else {
            (dpi as f64 / 96.0).clamp(1.0, 3.0)
        }
    }

    pub fn dpi_scale(&self) -> f64 {
        self.dpi_scale
    }

    pub fn canvas_hwnd(&self) -> HWND {
        self.canvas_hwnd
    }

    pub fn child_pid(&self) -> Option<u32> {
        self.shared.as_ref().map(|s| s.pid)
    }

    pub fn delegate_state(&self) -> &Arc<NativeEmbedState> {
        &self.delegate
    }

    pub fn health(&self) -> EmbedProtoHealth {
        self.shared
            .as_ref()
            .and_then(|s| s.health.lock().ok().map(|h| *h))
            .unwrap_or(EmbedProtoHealth::FailedLaunch)
    }

    pub fn current_url(&self) -> String {
        self.delegate
            .url
            .lock()
            .map(|u| u.clone())
            .unwrap_or_default()
    }

    pub fn latest_frame(&self) -> EmbeddedFrame {
        self.shared
            .as_ref()
            .and_then(|s| s.frame.lock().ok().map(|f| f.clone()))
            .unwrap_or_default()
    }

    fn create_canvas_hwnd(
        parent_hwnd: HWND,
        bounds: RECT,
        shared: Arc<Mutex<Option<Arc<EmbedShared>>>>,
        reload_requested: Arc<AtomicBool>,
    ) -> Result<(HWND, *mut EmbedWndState)> {
        unsafe {
            let hinst = GetModuleHandleW(None)
                .map_err(|e| NexoraError::Win32(format!("GetModuleHandleW failed: {}", e)))?;
            let cls = w!("NexoraServoEmbedClass");
            let wc = WNDCLASSW {
                lpfnWndProc: Some(Self::canvas_wnd_proc),
                hInstance: hinst.into(),
                lpszClassName: cls,
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);

            let w = (bounds.right - bounds.left).max(1);
            let h = (bounds.bottom - bounds.top).max(1);
            let canvas = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                cls,
                w!("NexoraServoEmbed"),
                WS_CHILD | WS_VISIBLE | WS_CLIPCHILDREN,
                bounds.left,
                bounds.top,
                w,
                h,
                parent_hwnd,
                None,
                hinst,
                None,
            )
            .map_err(|e| NexoraError::Win32(format!("CreateWindowExW failed: {}", e)))?;

            let title_font = CreateFontW(-20, 0, 0, 0, 600, 0, 0, 0, 0, 0, 0, 5, 0, w!("Segoe UI"));
            let body_font = CreateFontW(-14, 0, 0, 0, 400, 0, 0, 0, 0, 0, 0, 5, 0, w!("Segoe UI"));
            let btn = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("BUTTON"),
                w!("Reload tab"),
                WS_CHILD | WINDOW_STYLE(BS_PUSHBUTTON as u32),
                ((w - 132) / 2).max(16),
                ((h / 2) + 46).max(80),
                132,
                34,
                canvas,
                windows::Win32::UI::WindowsAndMessaging::HMENU(IDC_EMBED_RELOAD_BTN as *mut _),
                hinst,
                None,
            )
            .unwrap_or(HWND::default());
            if !btn.0.is_null() {
                let _ = PostMessageW(btn, WM_SETFONT, WPARAM(body_font.0 as usize), LPARAM(1));
                let _ = ShowWindow(btn, SW_HIDE);
            }

            let st = Box::into_raw(Box::new(EmbedWndState {
                proto_hwnd: canvas,
                reload_btn: btn,
                title_font,
                body_font,
                shared,
                reload_requested,
            }));
            SetWindowLongPtrW(canvas, GWLP_USERDATA, st as isize);
            Ok((canvas, st))
        }
    }

    fn launch_worker(&mut self, url: &str) -> Result<()> {
        self.stop_worker();
        let wd_port = alloc_loopback_port();
        let logical_w = (((self.bounds.right - self.bounds.left).max(320)) as f64 / self.dpi_scale).round() as u32;
        let logical_h = (((self.bounds.bottom - self.bounds.top).max(240)) as f64 / self.dpi_scale).round() as u32;

        let mut cmd = Command::new(&self.servo_exe);
        cmd.creation_flags(CREATE_NO_WINDOW);
        if let Some(dir) = self.servo_exe.parent() {
            cmd.current_dir(dir);
        }
        cmd.arg("--headless");
        cmd.arg("--no-native-titlebar");
        cmd.arg(format!("--device-pixel-ratio={:.2}", self.dpi_scale));
        cmd.arg(format!("--window-size={}x{}", logical_w.max(320), logical_h.max(240)));
        cmd.arg(format!("--webdriver={}", wd_port));
        if self.is_private {
            cmd.arg("--temporary-storage");
        } else {
            cmd.arg(format!("--config-dir={}", self.profile_dir.to_string_lossy()));
        }
        if let Some(ref cert) = self.cert_path {
            cmd.arg(format!("--certificate-path={}", cert.to_string_lossy()));
        }
        cmd.arg(url);

        let child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                let sh = Arc::new(EmbedShared {
                    pid: 0,
                    wd_port,
                    wd_session: Mutex::new(None),
                    url: Mutex::new(url.to_string()),
                    title: Mutex::new("Launch Failed".into()),
                    health: Mutex::new(EmbedProtoHealth::FailedLaunch),
                    error_reason: Mutex::new(Some(format!("servoshell launch failed: {}", e))),
                    frame: Mutex::new(EmbeddedFrame::default()),
                    closed: AtomicBool::new(false),
                    muted: AtomicBool::new(false),
                    zoom_bits: AtomicU64::new(1.0f64.to_bits()),
                    dpi_bits: AtomicU64::new(self.dpi_scale.to_bits()),
                    width_px: AtomicU64::new((self.bounds.right - self.bounds.left).max(1) as u64),
                    height_px: AtomicU64::new((self.bounds.bottom - self.bounds.top).max(1) as u64),
                });
                if let Ok(mut g) = self.shared_slot.lock() {
                    *g = Some(sh.clone());
                }
                self.shared = Some(sh);
                self.sync_overlay();
                return Ok(());
            }
        };

        if let Some(ref job) = self._job {
            unsafe {
                let _ = AssignProcessToJobObject(job.0, HANDLE(child.as_raw_handle() as *mut _));
            }
        }

        let pid = child.id();
        let sh = Arc::new(EmbedShared {
            pid,
            wd_port,
            wd_session: Mutex::new(None),
            url: Mutex::new(url.to_string()),
            title: Mutex::new(url.to_string()),
            health: Mutex::new(EmbedProtoHealth::Starting),
            error_reason: Mutex::new(None),
            frame: Mutex::new(EmbeddedFrame::default()),
            closed: AtomicBool::new(false),
            muted: AtomicBool::new(false),
            zoom_bits: AtomicU64::new(1.0f64.to_bits()),
            dpi_bits: AtomicU64::new(self.dpi_scale.to_bits()),
            width_px: AtomicU64::new((self.bounds.right - self.bounds.left).max(1) as u64),
            height_px: AtomicU64::new((self.bounds.bottom - self.bounds.top).max(1) as u64),
        });
        if let Ok(mut g) = self.shared_slot.lock() {
            *g = Some(sh.clone());
        }
        self.child = Some(child);
        self.shared = Some(sh.clone());
        self.sync_overlay();

        let canvas_raw = self.canvas_hwnd.0 as isize;
        let delegate = self.delegate.clone();
        std::thread::Builder::new()
            .name(format!("servo-embed-wd-{}", pid))
            .spawn(move || Self::worker_pump(sh, delegate, canvas_raw))
            .ok();

        Ok(())
    }

    fn worker_pump(sh: Arc<EmbedShared>, delegate: Arc<NativeEmbedState>, canvas_raw: isize) {
        let deadline = Instant::now() + Duration::from_secs(12);
        let mut sess_opt: Option<String> = None;
        while Instant::now() < deadline && !sh.closed.load(Ordering::SeqCst) {
            if !is_pid_alive(sh.pid) {
                break;
            }
            if let Some(sess) = wd_create_session(sh.wd_port) {
                sess_opt = Some(sess.clone());
                if let Ok(mut g) = sh.wd_session.lock() {
                    *g = Some(sess);
                }
                if let Ok(mut h) = sh.health.lock() {
                    *h = EmbedProtoHealth::Ready;
                }
                delegate.notify_load_status_changed(EmbedLoadStatus::Complete);
                break;
            }
            std::thread::sleep(Duration::from_millis(80));
        }

        if sess_opt.is_none() && !sh.closed.load(Ordering::SeqCst) {
            let reason = if is_pid_alive(sh.pid) {
                "Embedded Servo worker WebDriver handshake timed out".to_string()
            } else {
                format!("Embedded Servo worker PID {} exited during launch", sh.pid)
            };
            if let Ok(mut h) = sh.health.lock() {
                *h = EmbedProtoHealth::Crashed;
            }
            if let Ok(mut r) = sh.error_reason.lock() {
                *r = Some(reason.clone());
            }
            delegate.notify_crashed(&reason, None);
            unsafe {
                let _ = PostMessageW(HWND(canvas_raw as *mut _), WM_EMBED_FRAME_READY, WPARAM(0), LPARAM(0));
            }
            return;
        }

        while !sh.closed.load(Ordering::SeqCst) {
            if !is_pid_alive(sh.pid) {
                let reason = format!("Embedded Servo worker PID {} exited unexpectedly", sh.pid);
                if let Ok(mut h) = sh.health.lock() {
                    *h = EmbedProtoHealth::Crashed;
                }
                if let Ok(mut r) = sh.error_reason.lock() {
                    *r = Some(reason.clone());
                }
                delegate.notify_crashed(&reason, None);
                unsafe {
                    let _ = PostMessageW(HWND(canvas_raw as *mut _), WM_EMBED_FRAME_READY, WPARAM(0), LPARAM(0));
                }
                return;
            }

            let sess = sh.wd_session.lock().ok().and_then(|g| g.clone());
            if let Some(sid) = sess {
                let t0 = Instant::now();
                if let Some(png) = wd_capture_screenshot_png(sh.wd_port, &sid) {
                    if let Some((w, h, bgra)) = decode_png_to_bgra(&png) {
                        let capture_ms = t0.elapsed().as_secs_f64() * 1000.0;
                        if let Ok(mut f) = sh.frame.lock() {
                            f.width = w;
                            f.height = h;
                            f.bgra = bgra;
                            f.frame_seq += 1;
                            f.last_capture_ms = capture_ms;
                        }
                        unsafe {
                            let _ = PostMessageW(
                                HWND(canvas_raw as *mut _),
                                WM_EMBED_FRAME_READY,
                                WPARAM(0),
                                LPARAM(0),
                            );
                        }
                    }
                }
                if let Some((title, url)) = wd_query_title_and_url(sh.wd_port, &sid) {
                    if !url.is_empty() && url != "about:blank" {
                        delegate.notify_url_changed(&url);
                        if let Ok(mut u) = sh.url.lock() {
                            *u = url;
                        }
                    }
                    if !title.is_empty() {
                        delegate.notify_title_changed(Some(&title));
                        if let Ok(mut t) = sh.title.lock() {
                            *t = title;
                        }
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(66));
        }
    }

    pub fn wait_until_ready(&self, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            if matches!(self.health(), EmbedProtoHealth::Ready)
                && self.latest_frame().frame_seq > 0
            {
                return true;
            }
            if matches!(
                self.health(),
                EmbedProtoHealth::Crashed | EmbedProtoHealth::FailedLaunch
            ) {
                return false;
            }
            std::thread::sleep(Duration::from_millis(40));
        }
        matches!(self.health(), EmbedProtoHealth::Ready)
    }

    pub fn navigate(&self, url: &str) -> Result<()> {
        self.delegate.notify_url_changed(url);
        if let Some(ref sh) = self.shared {
            if let Ok(mut u) = sh.url.lock() {
                *u = url.to_string();
            }
            if let Some(sid) = sh.wd_session.lock().ok().and_then(|g| g.clone()) {
                wd_navigate(sh.wd_port, &sid, url);
                if (f64::from_bits(sh.zoom_bits.load(Ordering::Relaxed)) - 1.0).abs() > 0.01 {
                    let z = f64::from_bits(sh.zoom_bits.load(Ordering::Relaxed));
                    wd_exec_script(
                        sh.wd_port,
                        &sid,
                        &format!("document.documentElement.style.zoom='{}';", z),
                    );
                }
            }
        }
        Ok(())
    }

    pub fn reload(&mut self) -> Result<()> {
        let url = self.current_url();
        let target = if url.is_empty() { "about:blank".to_string() } else { url };
        if matches!(
            self.health(),
            EmbedProtoHealth::Crashed | EmbedProtoHealth::FailedLaunch
        ) {
            return self.launch_worker(&target);
        }
        if let Some(ref sh) = self.shared {
            if let Some(sid) = sh.wd_session.lock().ok().and_then(|g| g.clone()) {
                wd_exec_script(sh.wd_port, &sid, "location.reload();");
            }
        }
        Ok(())
    }

    pub fn poll_reload_button(&mut self) -> bool {
        if self.reload_requested.swap(false, Ordering::SeqCst) {
            let _ = self.reload();
            return true;
        }
        false
    }

    pub fn resize_with_dpi(&mut self, bounds: RECT) {
        self.bounds = bounds;
        self.dpi_scale = Self::query_hwnd_dpi_scale(self.parent_hwnd);
        let w = (bounds.right - bounds.left).max(1);
        let h = (bounds.bottom - bounds.top).max(1);
        unsafe {
            let _ = MoveWindow(self.canvas_hwnd, bounds.left, bounds.top, w, h, true);
        }
        if let Some(ref sh) = self.shared {
            sh.width_px.store(w as u64, Ordering::Relaxed);
            sh.height_px.store(h as u64, Ordering::Relaxed);
            sh.dpi_bits.store(self.dpi_scale.to_bits(), Ordering::Relaxed);
            if let Some(sid) = sh.wd_session.lock().ok().and_then(|g| g.clone()) {
                let lw = ((w as f64) / self.dpi_scale).round().max(320.0) as u32;
                let lh = ((h as f64) / self.dpi_scale).round().max(240.0) as u32;
                wd_set_window_rect(sh.wd_port, &sid, lw, lh);
            }
        }
        self.sync_overlay();
    }

    pub fn set_muted(&self, muted: bool) {
        if let Some(ref sh) = self.shared {
            sh.muted.store(muted, Ordering::Relaxed);
            if sh.pid != 0 {
                let _ = set_process_audio_muted(sh.pid, muted);
            }
            if let Some(sid) = sh.wd_session.lock().ok().and_then(|g| g.clone()) {
                wd_exec_script(
                    sh.wd_port,
                    &sid,
                    &crate::media::audio_mute::mute_js_snippet(muted),
                );
            }
        }
    }

    pub fn set_zoom(&self, zoom: f64) {
        let clamped = zoom.clamp(0.25, 4.0);
        if let Some(ref sh) = self.shared {
            sh.zoom_bits.store(clamped.to_bits(), Ordering::Relaxed);
            if let Some(sid) = sh.wd_session.lock().ok().and_then(|g| g.clone()) {
                wd_exec_script(
                    sh.wd_port,
                    &sid,
                    &format!("document.documentElement.style.zoom='{}';", clamped),
                );
            }
        }
    }

    pub fn scroll_by(&self, dx: i32, dy: i32) {
        if let Some(ref sh) = self.shared {
            if let Some(sid) = sh.wd_session.lock().ok().and_then(|g| g.clone()) {
                wd_exec_script(sh.wd_port, &sid, &format!("window.scrollBy({}, {});", dx, dy));
            }
        }
    }

    pub fn sync_overlay(&self) {
        unsafe {
            if self.state_ptr.is_null() {
                return;
            }
            let btn = (*self.state_ptr).reload_btn;
            let show_err = matches!(
                self.health(),
                EmbedProtoHealth::Crashed | EmbedProtoHealth::FailedLaunch
            );
            if !btn.0.is_null() {
                let _ = ShowWindow(btn, if show_err { SW_SHOW } else { SW_HIDE });
            }
            let _ = InvalidateRect(self.canvas_hwnd, None, false);
        }
    }

    fn stop_worker(&mut self) {
        if let Some(sh) = self.shared.take() {
            sh.closed.store(true, Ordering::SeqCst);
        }
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }

    unsafe extern "system" fn canvas_wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut EmbedWndState;
        match msg {
            WM_CREATE => LRESULT(0),
            WM_ERASEBKGND => LRESULT(1),
            WM_EMBED_FRAME_READY => {
                if !ptr.is_null() {
                    let show_btn = (*ptr)
                        .shared
                        .lock()
                        .ok()
                        .and_then(|g| g.clone())
                        .and_then(|s| s.health.lock().ok().map(|h| *h))
                        .map(|h| matches!(h, EmbedProtoHealth::Crashed | EmbedProtoHealth::FailedLaunch))
                        .unwrap_or(false);
                    if !(*ptr).reload_btn.0.is_null() {
                        let _ = ShowWindow((*ptr).reload_btn, if show_btn { SW_SHOW } else { SW_HIDE });
                    }
                }
                let _ = InvalidateRect(hwnd, None, false);
                LRESULT(0)
            }
            WM_COMMAND => {
                if !ptr.is_null() && ((wparam.0 & 0xFFFF) == IDC_EMBED_RELOAD_BTN) {
                    (*ptr).reload_requested.store(true, Ordering::SeqCst);
                }
                LRESULT(0)
            }
            WM_MOUSEWHEEL => {
                if !ptr.is_null() {
                    let delta = ((wparam.0 >> 16) as u16) as i16 as i32;
                    let dy = -(delta);
                    if let Some(sh) = (*ptr).shared.lock().ok().and_then(|g| g.clone()) {
                        if let Some(sid) = sh.wd_session.lock().ok().and_then(|g| g.clone()) {
                            let port = sh.wd_port;
                            std::thread::spawn(move || {
                                wd_exec_script(port, &sid, &format!("window.scrollBy(0, {});", dy));
                            });
                        }
                    }
                }
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                let x = (lparam.0 & 0xFFFF) as i16 as i32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                if !ptr.is_null() {
                    if let Some(sh) = (*ptr).shared.lock().ok().and_then(|g| g.clone()) {
                        if let Some(sid) = sh.wd_session.lock().ok().and_then(|g| g.clone()) {
                            let dpi = f64::from_bits(sh.dpi_bits.load(Ordering::Relaxed)).max(1.0);
                            let lx = ((x as f64) / dpi).round();
                            let ly = ((y as f64) / dpi).round();
                            let port = sh.wd_port;
                            std::thread::spawn(move || {
                                wd_exec_script(
                                    port,
                                    &sid,
                                    &format!("var e=document.elementFromPoint({}, {}); if(e) e.click();", lx, ly),
                                );
                            });
                        }
                    }
                }
                LRESULT(0)
            }
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let hdc = BeginPaint(hwnd, &mut ps);
                let mut rc = RECT::default();
                let _ = windows::Win32::UI::WindowsAndMessaging::GetClientRect(hwnd, &mut rc);
                let w = (rc.right - rc.left).max(1);
                let h = (rc.bottom - rc.top).max(1);

                let brush = CreateSolidBrush(COLORREF(0x0015_1414));
                FillRect(hdc, &rc, brush);
                let _ = DeleteObject(brush);

                if !ptr.is_null() {
                    let st = &*ptr;
                    if let Some(sh) = st.shared.lock().ok().and_then(|g| g.clone()) {
                        let health = sh.health.lock().ok().map(|h| *h).unwrap_or(EmbedProtoHealth::Starting);
                        if matches!(health, EmbedProtoHealth::Crashed | EmbedProtoHealth::FailedLaunch) {
                            let url = sh.url.lock().map(|u| u.clone()).unwrap_or_default();
                            let reason = sh.error_reason.lock().ok().and_then(|r| r.clone()).unwrap_or_else(|| "Embedded Servo worker stopped".into());
                            SetBkMode(hdc, TRANSPARENT);
                            SetTextColor(hdc, COLORREF(0x00ED_EDED));
                            let _ = SelectObject(hdc, st.title_font);
                            let mut title_w: Vec<u16> = "Servo embedded view stopped".encode_utf16().collect();
                            let mut tr = RECT { left: 24, top: (h / 2) - 52, right: w - 24, bottom: (h / 2) - 20 };
                            DrawTextW(hdc, &mut title_w, &mut tr, DT_CENTER | DT_SINGLELINE);

                            SetTextColor(hdc, COLORREF(0x00A8_A1A1));
                            let _ = SelectObject(hdc, st.body_font);
                            let mut sub_w: Vec<u16> = format!("{}\nURL preserved: {}", reason, url).encode_utf16().collect();
                            let mut sr = RECT { left: 32, top: (h / 2) - 14, right: w - 32, bottom: (h / 2) + 38 };
                            DrawTextW(hdc, &mut sub_w, &mut sr, DT_CENTER | DT_WORDBREAK | DT_END_ELLIPSIS);
                        } else if let Ok(f) = sh.frame.lock() {
                            if f.width > 0 && f.height > 0 && f.bgra.len() >= (f.width * f.height * 4) as usize {
                                let bmi = BITMAPINFO {
                                    bmiHeader: BITMAPINFOHEADER {
                                        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                                        biWidth: f.width as i32,
                                        biHeight: -(f.height as i32),
                                        biPlanes: 1,
                                        biBitCount: 32,
                                        biCompression: BI_RGB.0,
                                        ..Default::default()
                                    },
                                    ..Default::default()
                                };
                                StretchDIBits(
                                    hdc,
                                    0,
                                    0,
                                    w,
                                    h,
                                    0,
                                    0,
                                    f.width as i32,
                                    f.height as i32,
                                    Some(f.bgra.as_ptr() as *const _),
                                    &bmi,
                                    DIB_RGB_COLORS,
                                    SRCCOPY,
                                );
                            }
                        }
                    }
                }

                let _ = EndPaint(hwnd, &ps);
                LRESULT(0)
            }
            WM_DESTROY => {
                if !ptr.is_null() {
                    let boxed = Box::from_raw(ptr);
                    if !boxed.title_font.0.is_null() {
                        let _ = DeleteObject(boxed.title_font);
                    }
                    if !boxed.body_font.0.is_null() {
                        let _ = DeleteObject(boxed.body_font);
                    }
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                }
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

impl Drop for ServoEmbedPrototype {
    fn drop(&mut self) {
        self.stop_worker();
        unsafe {
            if !self.canvas_hwnd.0.is_null() {
                let _ = DestroyWindow(self.canvas_hwnd);
            }
        }
    }
}

fn is_pid_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    unsafe {
        if let Ok(h) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            let alive = WaitForSingleObject(h, 0) != WAIT_OBJECT_0;
            let _ = CloseHandle(h);
            alive
        } else {
            false
        }
    }
}

fn wd_set_window_rect(port: u16, session_id: &str, width: u32, height: u32) {
    let body = serde_json::json!({ "width": width, "height": height }).to_string();
    let _ = crate::engine::servo_backend::wd_http_request_pub(
        port,
        "POST",
        &format!("/session/{}/window/rect", session_id),
        Some(&body),
    );
}

fn wd_query_title_and_url(port: u16, session_id: &str) -> Option<(String, String)> {
    let t_json = crate::engine::servo_backend::wd_http_request_pub(
        port,
        "GET",
        &format!("/session/{}/title", session_id),
        None,
    )?;
    let u_json = crate::engine::servo_backend::wd_http_request_pub(
        port,
        "GET",
        &format!("/session/{}/url", session_id),
        None,
    )?;
    let title = serde_json::from_str::<serde_json::Value>(&t_json)
        .ok()
        .and_then(|v| v.get("value").and_then(|s| s.as_str()).map(|s| s.to_string()))
        .unwrap_or_default();
    let url = serde_json::from_str::<serde_json::Value>(&u_json)
        .ok()
        .and_then(|v| v.get("value").and_then(|s| s.as_str()).map(|s| s.to_string()))
        .unwrap_or_default();
    Some((title, url))
}

fn wd_capture_screenshot_png(port: u16, session_id: &str) -> Option<Vec<u8>> {
    let resp = crate::engine::servo_backend::wd_http_request_pub(
        port,
        "GET",
        &format!("/session/{}/screenshot", session_id),
        None,
    )?;
    let v: serde_json::Value = serde_json::from_str(&resp).ok()?;
    let b64 = v.get("value")?.as_str()?;
    decode_base64(b64)
}

fn decode_base64(input: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity((input.len() * 3) / 4);
    let mut buf: u32 = 0;
    let mut bits: u8 = 0;
    for b in input.bytes() {
        let val = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' | b'\r' | b'\n' | b' ' => continue,
            _ => return None,
        };
        buf = (buf << 6) | (val as u32);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xFF) as u8);
        }
    }
    Some(out)
}

pub fn decode_png_to_bgra(png_bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    if png_bytes.is_empty() {
        return None;
    }
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let stream = factory.CreateStream().ok()?;
        stream.InitializeFromMemory(png_bytes).ok()?;
        let istream: windows::Win32::System::Com::IStream = stream.cast().ok()?;
        let decoder = factory
            .CreateDecoderFromStream(&istream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)
            .ok()?;
        let frame = decoder.GetFrame(0).ok()?;
        let mut w = 0u32;
        let mut h = 0u32;
        frame.GetSize(&mut w, &mut h).ok()?;
        if w == 0 || h == 0 {
            return None;
        }
        let converted = WICConvertBitmapSource(&GUID_WICPixelFormat32bppBGRA, &frame).ok()?;
        let stride = w * 4;
        let mut bgra = vec![0u8; (stride * h) as usize];
        converted
            .CopyPixels(std::ptr::null(), stride, &mut bgra)
            .ok()?;
        Some((w, h, bgra))
    }
}

/// Phase 6 comparison telemetry between cropped `servoshell.exe` and `ServoEmbedPrototype`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EmbedProtoComparison {
    pub toolchain: NativeToolchainStatus,
    pub embed_startup_ms: f64,
    pub embed_first_frame_ms: f64,
    pub embed_frame_w: u32,
    pub embed_frame_h: u32,
    pub embed_capture_ms: f64,
    pub embed_scroll_step_ms: f64,
    pub embed_crash_recovery_ms: f64,
    pub embed_dpi_scale: f64,
    pub embed_memory_mb: f64,
    pub embed_separate_os_window_count: usize,
    pub cropped_servo_startup_ms: f64,
    pub cropped_servo_memory_mb: f64,
    pub recommendation: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_native_toolchain_detection_runs() {
        let st = detect_native_build_toolchain();
        assert_eq!(
            st.in_process_crate_buildable,
            st.missing_requirements.is_empty()
        );
    }

    #[test]
    fn test_delegate_state_mirrors_servo_callbacks() {
        let state = NativeEmbedState::default();
        state.notify_url_changed("https://example.org/watch");
        state.notify_title_changed(Some("Example Watch"));
        state.notify_load_status_changed(EmbedLoadStatus::Complete);
        state.notify_history_changed(EmbedHistoryUpdate {
            entries: vec!["https://example.org".into(), "https://example.org/watch".into()],
            current_index: 1,
        });
        state.notify_media_session_event(EmbedMediaEvent::PlaybackStarted);
        assert_eq!(*state.url.lock().unwrap(), "https://example.org/watch");
        assert_eq!(*state.title.lock().unwrap(), "Example Watch");
        assert_eq!(*state.load_status.lock().unwrap(), Some(EmbedLoadStatus::Complete));
        assert!(state.playing_media.load(Ordering::Relaxed));
        state.notify_crashed("script thread panic", None);
        assert_eq!(
            state.crashed_reason.lock().unwrap().as_deref(),
            Some("script thread panic")
        );
    }

    #[test]
    fn test_base64_and_invalid_png_safety() {
        let decoded = decode_base64("SGVsbG8=").unwrap();
        assert_eq!(decoded, b"Hello");
        assert!(decode_png_to_bgra(b"not-a-png").is_none());
    }
}
