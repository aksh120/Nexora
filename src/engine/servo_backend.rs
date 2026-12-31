//! Native Option 2: Standalone Servo (`servoshell.exe`) Child Engine Backend
//!
//! Spawns `servoshell.exe` with `-b --certificate-path=<cacert.pem> --webdriver=<port>`,
//! embeds its real `Window Class` HWND (skipping winit's `Winit Thread Event Target`)
//! cleanly inside a clipping Win32 container HWND (`NexoraServoHostClass`), bridges
//! internal `nexora://` pages & IPC through a local in-process HTTP micro-server,
//! persists normal profiles under `--config-dir` (isolating private tabs with
//! `--temporary-storage`), tracks OS process liveness + WebDriver health with inline
//! `Reload tab` recovery, and enforces per-tab mute, zoom, and session Back/Forward.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use windows::core::w;
use windows::Win32::Foundation::{
    BOOL, CloseHandle, HANDLE, HWND, LPARAM, LRESULT, RECT, WAIT_OBJECT_0, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontW, CreateSolidBrush, DeleteObject, DrawTextW, EndPaint, FillRect,
    InvalidateRect, SelectObject, SetBkMode, SetTextColor, DT_CENTER, DT_END_ELLIPSIS,
    DT_SINGLELINE, DT_WORDBREAK, HFONT, PAINTSTRUCT, TRANSPARENT,
};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
    SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, EnumWindows, GetClassNameW,
    GetWindowLongPtrW, GetWindowRect, GetWindowThreadProcessId, IsWindowVisible, MoveWindow,
    PostMessageW, RegisterClassW, SetParent, SetWindowLongPtrW, SetWindowPos,
    ShowWindow, BS_PUSHBUTTON, GWL_EXSTYLE, GWL_STYLE, GWLP_USERDATA, SWP_ASYNCWINDOWPOS,
    SWP_FRAMECHANGED, SWP_HIDEWINDOW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
    SWP_SHOWWINDOW, SW_HIDE, SW_SHOW, WINDOW_EX_STYLE, WINDOW_STYLE, WM_CLOSE, WM_COMMAND,
    WM_CREATE, WM_DESTROY, WM_ERASEBKGND, WM_PAINT, WM_SETFONT, WNDCLASSW, WS_BORDER,
    WS_CAPTION, WS_CHILD, WS_CLIPCHILDREN, WS_DLGFRAME, WS_EX_APPWINDOW, WS_MAXIMIZEBOX,
    WS_MINIMIZEBOX, WS_POPUP, WS_SYSMENU, WS_THICKFRAME, WS_VISIBLE,
};

use crate::core::error::{NexoraError, Result};
use crate::media::servo_engine::ServoEngine;
use crate::ui::theme::rgb;

const CREATE_NO_WINDOW: u32 = 0x08000000;
const SERVO_BUILTIN_CHROME_CROP_Y: i32 = 62;
const IDC_SERVO_RELOAD_BTN: usize = 9101;
const WM_SERVO_RECOVERY_REFRESH: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 140;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServoTabHealth {
    Healthy,
    Failed { url: String, reason: String },
    Crashed { url: String, reason: String },
    Stalled { url: String, reason: String },
}

struct JobHandle(HANDLE);
impl Drop for JobHandle {
    fn drop(&mut self) {
        unsafe {
            if !self.0.is_invalid() {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

fn servo_storage_arg(profile: &std::path::Path, private: bool) -> Result<String> {
    if private {
        return Ok("--temporary-storage".into());
    }
    std::fs::create_dir_all(profile)
        .map_err(|_| NexoraError::Engine("Cannot create the Servo profile directory".into()))?;
    let path = profile.to_str().ok_or_else(|| NexoraError::Engine("Invalid Servo profile path".into()))?;
    Ok(format!("--config-dir={path}"))
}

#[test]
fn private_renderer_never_opens_the_public_profile() {
    // A file cannot be used as a profile directory.
    let invalid = std::env::current_exe().unwrap();
    assert_eq!(servo_storage_arg(&invalid, true).unwrap(), "--temporary-storage");
    assert!(servo_storage_arg(&invalid, false).is_err());
    let dir = std::env::temp_dir();
    assert_eq!(servo_storage_arg(&dir, false).unwrap(), format!("--config-dir={}",dir.display()));
}

const BACKGROUND_POLL_MS: u64 = 30_000;
const ACTIVE_POLL_MS: u64 = 900;

// Recheck eligible tabs near the normal 45 s eviction threshold. Busy
// pages retain the slower background cadence. Activation unparks immediately.
fn monitor_interval(active: bool, hidden: u64, safe: u64) -> Duration {
    let ms = if active { ACTIVE_POLL_MS }
        else if safe > hidden && safe - hidden < 45 { (46 - (safe - hidden)) * 1000 }
        else { BACKGROUND_POLL_MS };
    Duration::from_millis(ms.min(BACKGROUND_POLL_MS))
}

#[test]
fn monitor_cadence_tracks_eligibility() {
    assert_eq!(monitor_interval(true, 100, 130).as_millis(), 900);
    assert_eq!(monitor_interval(false, 100, 130).as_secs(), 16);
    for safe in [0, 99, 146] {
        assert_eq!(monitor_interval(false, 100, safe).as_secs(), 30);
    }
}

fn idle_sample_fresh(now: u64, hidden: u64, sample: u64) -> bool {
    sample > hidden && sample <= now && now - sample <= 7
}

#[test]
fn stale_idle_observations_never_authorize_eviction() {
    assert!(!idle_sample_fresh(300, 290, 0));
    assert!(!idle_sample_fresh(300, 299, 298));
    assert!(!idle_sample_fresh(300, 200, 280));
    assert!(!idle_sample_fresh(300, 200, 301));
    assert!(idle_sample_fresh(300, 200, 296));
}

pub struct ServoTabShared {
    mute_writer: Mutex<()>,
    safe_idle_secs: AtomicU64,
    pub pid: u32,
    pub wd_port: u16,
    pub child_hwnd: AtomicIsize,
    pub wd_session: Mutex<Option<String>>,
    scroll_anchor:Mutex<Option<(usize,String,f64,f64)>>,
    commands: Mutex<std::collections::VecDeque<Navigation>>,
    pub closed: AtomicBool,
    pub is_active: AtomicBool,
    monitor: std::sync::OnceLock<std::thread::Thread>,
    pub is_private: AtomicBool,
    pub muted: AtomicBool,
    pub zoom_bits: AtomicU64,
    pub nav_depth: AtomicUsize,
    pub forward_depth: AtomicUsize,
    pub last_active_secs: AtomicU64,
    pub last_url: Mutex<String>,
    pub health: Mutex<ServoTabHealth>,
}

struct ServoTabEntry {
    child: Child,
    shared: Arc<ServoTabShared>,
}

struct ContainerWndState {
    parent_hwnd: HWND,
    reload_btn: HWND,
    banner_title: Mutex<String>,
    banner_url: Mutex<String>,
    banner_detail: Mutex<String>,
    show_recovery: AtomicBool,
    active_tab_id: AtomicUsize,
    title_font: HFONT,
    body_font: HFONT,
}

enum Navigation {
    Visit(String),
    Back(Option<(i32,i32)>),
    Forward,
    Refresh,
}

impl ServoTabShared {
    fn enqueue(&self, command: Navigation) {
        let Ok(mut queue) = self.commands.lock() else { return };
        if matches!(command, Navigation::Visit(_)) {
            // Only the latest unstarted address entry matters.
            if matches!(queue.back(),Some(Navigation::Visit(_))) { queue.pop_back(); }
        }
        queue.push_back(command);
        drop(queue);
        if let Some(worker) = self.monitor.get() { worker.unpark(); }
    }

    fn queued(&self) -> bool {
        self.commands.lock().is_ok_and(|q|!q.is_empty())
    }

    fn run_next(&self, session: &str) -> bool {
        let Some(command) = self.commands.lock().ok().and_then(|mut q| q.pop_front()) else { return false };
        let (method, body) = match &command {
            Navigation::Visit(url) => ("url",serde_json::json!({"url":url}).to_string()),
            Navigation::Back(_) => ("back","{}".into()),
            Navigation::Forward => ("forward","{}".into()),
            Navigation::Refresh => ("refresh","{}".into()),
        };
        // Sample on the tab worker, never on the window thread. Keep one entry
        // only and apply it solely to the matching document on browser Back.
        let anchor=if matches!(command,Navigation::Visit(_)){
            wd_exec(self.wd_port,session,"return [location.href,scrollX,scrollY]").ok()
                .and_then(|s|serde_json::from_str::<serde_json::Value>(&s).ok())
                .and_then(|v|{
                    let (url,x,y)=serde_json::from_value::<(String,f64,f64)>(v.get("value")?.clone()).ok()?;
                    ((x!=0.||y!=0.)&&url.len()<8192).then_some((self.nav_depth.load(Ordering::SeqCst),url,x,y))
                })
        }else{None};
        let reply = wd_post(self.wd_port,&format!("/session/{session}/{method}"),&body)
            .ok().and_then(|body| serde_json::from_str::<serde_json::Value>(&body).ok());
        if !reply.is_some_and(|r|r.get("value").is_some_and(|v|v.get("error").is_none())) {
            log::warn!("Servo {method} failed, rechecking displayed address");
            return false;
        }
        let dec = |value:&AtomicUsize| { let _ = value.try_update(Ordering::SeqCst,Ordering::SeqCst,|n|n.checked_sub(1)); };
        match command {
            Navigation::Visit(_) => {
                if let Ok(mut saved)=self.scroll_anchor.lock(){*saved=anchor;}
                self.nav_depth.fetch_add(1,Ordering::SeqCst);
                self.forward_depth.store(0,Ordering::SeqCst);
            }
            Navigation::Back(scroll) => {
                dec(&self.nav_depth);
                self.forward_depth.fetch_add(1, Ordering::SeqCst);
                let saved=self.scroll_anchor.lock().ok().and_then(|mut slot|slot.take());
                if let Some((_,url,x,y))=saved.filter(|a|a.0==self.nav_depth.load(Ordering::SeqCst)){
                    let exact=serde_json::to_string(&url).unwrap();
                    let _=wd_exec(self.wd_port,session,&format!("if(location.href==={exact} && !scrollX && !scrollY && history.scrollRestoration!=='manual')scrollTo({x},{y});"));
                }else if let Some((x,y)) = scroll {
                    let _ = wd_exec(self.wd_port,session,&format!("if(!window.scrollY)window.scrollTo({x},{y});"));
                }
            }
            Navigation::Forward => {
                dec(&self.forward_depth);
                self.nav_depth.fetch_add(1,Ordering::SeqCst);
            }
            Navigation::Refresh => {}
        }
        true
    }
}

pub struct ServoBackend {
    servo_exe: PathBuf,
    cert_path: Option<PathBuf>,
    site_scripts: Option<PathBuf>,
    profile_dir: PathBuf,
    data_dir: PathBuf,
    parent_hwnd: HWND,
    container_hwnd: HWND,
    container_state_ptr: *mut ContainerWndState,
    bridge_port: Option<u16>,
    bridge_stop: Arc<AtomicBool>,
    _job: Option<JobHandle>,
    tabs: RefCell<HashMap<usize, ServoTabEntry>>,
    active_tab_id: Cell<Option<usize>>,
    bounds: Cell<RECT>,
}

impl ServoBackend {
    pub fn new(
        parent_hwnd: HWND,
        initial_bounds: RECT,
        data_dir: &std::path::Path,
        internal_pages: bool,
    ) -> Result<Self> {
        let servo_exe = ServoEngine::resolve_executable().ok_or_else(|| {
            NexoraError::Engine(
                "Servo executable (servoshell.exe) was not found in runtimes/servo/servo or application folder."
                    .into(),
            )
        })?;

        let cert_path = Self::resolve_cert_bundle(&servo_exe);
        let profile_dir = data_dir.join("ServoProfile");

        let scripts_dir = data_dir.join("ServoSiteScripts");
        let site_scripts = match std::fs::create_dir_all(&scripts_dir).and_then(|_| {
            // Frame documents forward only playback state to their direct parent.
            std::fs::write(scripts_dir.join("nexora_scroll_tracker.js"),
                concat!(include_str!("servo_scroll.js"),"if(window!==parent){",include_str!("../media/media_events.js"),"}"))?;
            std::fs::write(scripts_dir.join("youtube.js"), include_str!("servo_youtube.js"))
        }) {
            Ok(()) => Some(scripts_dir),
            Err(err) => {
                log::warn!("[Servo] Could not install site compatibility script: {}", err);
                None
            }
        };
        log::info!(
            "[Servo] Initializing standalone child backend from {:?} (cacert: {:?}, profile: {:?})",
            servo_exe,
            cert_path,
            profile_dir
        );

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
                    Some(JobHandle(h))
                }
                _ => None,
            }
        };

        let (container_hwnd, container_state_ptr) = unsafe {
            let hinstance = GetModuleHandleW(None)
                .map_err(|e| NexoraError::Win32(format!("GetModuleHandleW failed: {}", e)))?;
            let cls = w!("NexoraServoHostClass");
            let wc = WNDCLASSW {
                lpfnWndProc: Some(Self::container_wnd_proc),
                hInstance: hinstance.into(),
                lpszClassName: cls,
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);

            let w = (initial_bounds.right - initial_bounds.left).max(1);
            let h = (initial_bounds.bottom - initial_bounds.top).max(1);
            let container = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                cls,
                w!("NexoraServoHost"),
                WS_CHILD | WS_VISIBLE | WS_CLIPCHILDREN,
                initial_bounds.left,
                initial_bounds.top,
                w,
                h,
                parent_hwnd,
                None,
                hinstance,
                None,
            )
            .map_err(|e| NexoraError::Win32(format!("Failed to create Servo host container HWND: {}", e)))?;

            let title_font = CreateFontW(
                -20, 0, 0, 0, 600, 0, 0, 0, 0, 0, 0, 5, 0, w!("Segoe UI"),
            );
            let body_font = CreateFontW(
                -14, 0, 0, 0, 400, 0, 0, 0, 0, 0, 0, 5, 0, w!("Segoe UI"),
            );

            let btn = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("BUTTON"),
                w!("Reload tab"),
                WS_CHILD | WINDOW_STYLE(BS_PUSHBUTTON as u32),
                ((w - 132) / 2).max(16),
                ((h / 2) + 48).max(80),
                132,
                34,
                container,
                windows::Win32::UI::WindowsAndMessaging::HMENU(IDC_SERVO_RELOAD_BTN as *mut _),
                hinstance,
                None,
            )
            .unwrap_or_default();
            if !btn.0.is_null() {
                let _ = PostMessageW(btn, WM_SETFONT, WPARAM(body_font.0 as usize), LPARAM(1));
                let _ = ShowWindow(btn, SW_HIDE);
            }

            let state = Box::new(ContainerWndState {
                parent_hwnd,
                reload_btn: btn,
                banner_title: Mutex::new(String::new()),
                banner_url: Mutex::new(String::new()),
                banner_detail: Mutex::new(String::new()),
                show_recovery: AtomicBool::new(false),
                active_tab_id: AtomicUsize::new(1),
                title_font,
                body_font,
            });
            let state_ptr = Box::into_raw(state);
            SetWindowLongPtrW(container, GWLP_USERDATA, state_ptr as isize);
            (container, state_ptr)
        };

        let bridge_stop = Arc::new(AtomicBool::new(false));
        let bridge_port = Some(Self::start_bridge(parent_hwnd, bridge_stop.clone(), internal_pages)?);

        Ok(Self {
            servo_exe,
            cert_path,
            site_scripts,
            profile_dir,
            data_dir: data_dir.to_path_buf(),
            parent_hwnd,
            container_hwnd,
            container_state_ptr,
            bridge_port,
            bridge_stop,
            _job: job,
            tabs: RefCell::new(HashMap::new()),
            active_tab_id: Cell::new(None),
            bounds: Cell::new(initial_bounds),
        })
    }

    fn start_bridge(parent: HWND, stop: Arc<AtomicBool>, internal_pages:bool) -> Result<u16> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let port = listener.local_addr()?.port();
        listener.set_nonblocking(true)?;
        let hwnd = parent.0 as isize;
        let private=unsafe{crate::browser::host_window::private_window::is_private(parent)};
        std::thread::Builder::new()
            .name("nexora-servo-bridge".into())
            .spawn(move || Self::run_bridge_server(listener, stop, hwnd,internal_pages,private))?;
        Ok(port)
    }

    pub(crate) fn find_servo_executable() -> Option<PathBuf> {
        ServoEngine::resolve_executable()
    }

    pub(crate) fn resolve_cert_bundle(servo_exe: &PathBuf) -> Option<PathBuf> {
        if let Some(dir) = servo_exe.parent() {
            let p1 = dir.join("resources").join("cacert.pem");
            if p1.exists() {
                return Some(p1);
            }
            let p2 = dir.join("cacert.pem");
            if p2.exists() {
                return Some(p2);
            }
        }
        if let Some((_bin, base)) = crate::media::ultralight_engine::UltralightEngine::resolve_runtime_paths() {
            let p = base.join("resources").join("cacert.pem");
            if p.exists() {
                return Some(p);
            }
        }
        None
    }

    pub fn profile_dir(&self) -> &PathBuf {
        &self.profile_dir
    }

    fn map_url(&self, tab_id: usize, url: &str) -> String {
        let Some(port) = self.bridge_port else { return url.to_owned() };
        let clean = url.trim().trim_end_matches('/');
        if clean.starts_with("nexora://") || clean.is_empty() || clean == "about:blank" {
            let page = clean.strip_prefix("nexora://").unwrap_or("home");
            let page = if page.is_empty() { "home" } else { page };
            format!("http://127.0.0.1:{}/nexora/{}?tab={}", port, page, tab_id)
        } else {
            url.to_string()
        }
    }

    fn unmap_url(bridge_port: Option<u16>, url: &str) -> String {
        let Some(bridge_port) = bridge_port else { return url.to_owned() };
        let prefix = format!("http://127.0.0.1:{}/nexora/", bridge_port);
        if let Some(rest) = url.strip_prefix(&prefix) {
            let page = rest.split('?').next().unwrap_or("home");
            format!("nexora://{}", page)
        } else {
            url.to_string()
        }
    }

    fn read_tab_context_full(&self, tab_id: usize) -> (String, bool, bool) {
        unsafe {
            let ptr = GetWindowLongPtrW(self.parent_hwnd, GWLP_USERDATA)
                as *mut crate::browser::host_window::WindowContext;
            if !ptr.is_null() {
                return (*ptr)
                    .tab_manager
                    .borrow()
                    .get_tab(tab_id)
                    .map(|t| (t.url.clone(), t.is_muted, t.is_private))
                    .unwrap_or(("nexora://home".into(), false, false));
            }
        }
        ("nexora://home".into(), false, false)
    }

    fn read_tab_context_flags(&self, tab_id: usize) -> (bool, f64, bool) {
        unsafe {
            let ptr = GetWindowLongPtrW(self.parent_hwnd, GWLP_USERDATA)
                as *mut crate::browser::host_window::WindowContext;
            if !ptr.is_null() {
                return (*ptr)
                    .tab_manager
                    .borrow()
                    .get_tab(tab_id)
                    .map(|t| (t.is_muted, t.zoom_factor, t.is_private))
                    .unwrap_or((false, 1.0, false));
            }
        }
        (false, 1.0, false)
    }

    pub fn create_tab_view(
        &self,
        tab_id: usize,
        initial_url: &str,
        bounds: RECT,
        make_active: bool,
    ) -> Result<()> {
        let (_muted, _zoom, is_private) = self.read_tab_context_flags(tab_id);
        self.create_tab_view_with_privacy(tab_id, initial_url, bounds, make_active, is_private)
    }

    pub fn create_tab_view_with_privacy(
        &self,
        tab_id: usize,
        initial_url: &str,
        bounds: RECT,
        make_active: bool,
        is_private: bool,
    ) -> Result<()> {
        if self.tabs.borrow().contains_key(&tab_id) {
            if make_active {
                self.switch_to_tab(tab_id, bounds)?;
            }
            return Ok(());
        }

        let (ctx_muted, ctx_zoom, _) = self.read_tab_context_flags(tab_id);
        let wd_port = TcpListener::bind("127.0.0.1:0")
            .and_then(|l| l.local_addr().map(|a| a.port()))
            .unwrap_or(17000 + tab_id as u16);

        let w = (bounds.right - bounds.left).max(320);
        let h = (bounds.bottom - bounds.top).max(200) + SERVO_BUILTIN_CHROME_CROP_Y;
        let mapped_url = self.map_url(tab_id, initial_url);

        let servo_dir = self
            .servo_exe
            .parent()
            .ok_or_else(|| NexoraError::Engine("Invalid servo executable parent".into()))?;

        let mut args = vec![
            "-b".to_string(),
            "--pref=dom_adoptedstylesheet_enabled".to_string(),
            "--pref=dom_fontface_enabled".to_string(),
            "--pref=dom_intersection_observer_enabled".to_string(),
            "--pref=dom_indexeddb_enabled".to_string(),
            "--pref=layout_css_font_variations_enabled".to_string(),
            format!("--window-size={}x{}", w, h),
            format!("--webdriver={}", wd_port),
            "-u".to_string(),
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36".to_string(),
        ];

        // Phase 4: Shared persistent profile for normal tabs & Option 1 video tabs;
        // strict ephemeral isolation for private sessions.
        args.push(servo_storage_arg(&self.profile_dir, is_private)?);

        if let Some(ref cert) = self.cert_path {
            args.push(format!("--certificate-path={}", cert.to_string_lossy()));
        }
        if let Some(path) = &self.site_scripts {
            args.push(format!("--userscripts={}", path.display()));
        }
        args.push(mapped_url.clone());

        let spawn_res = Command::new(&self.servo_exe)
            .current_dir(servo_dir)
            .args(&args)
            .creation_flags(CREATE_NO_WINDOW)
            .spawn();

        let child = match spawn_res {
            Ok(c) => c,
            Err(e) => {
                let reason = format!("Failed to spawn servoshell.exe: {}", e);
                let shared = Arc::new(ServoTabShared {
                    pid: 0,
                    wd_port,
                    child_hwnd: AtomicIsize::new(0),
                    wd_session: Mutex::new(None),
                    scroll_anchor:Mutex::new(None),commands: Mutex::new(Default::default()),
                    closed: AtomicBool::new(true),
                    is_active: AtomicBool::new(make_active),
            monitor: Default::default(),
                    is_private: AtomicBool::new(is_private),
                    muted: AtomicBool::new(ctx_muted),
                    zoom_bits: AtomicU64::new(ctx_zoom.to_bits()),
                    nav_depth: AtomicUsize::new(0),
                    forward_depth: AtomicUsize::new(0),
                    mute_writer: Mutex::new(()),
                    safe_idle_secs: AtomicU64::new(0),
                    last_active_secs: AtomicU64::new(crate::storage::history::current_epoch_secs().max(0) as u64),
                    last_url: Mutex::new(initial_url.to_string()),
                    health: Mutex::new(ServoTabHealth::Failed {
                        url: initial_url.to_string(),
                        reason: reason.clone(),
                    }),
                });
                // Store failed sentinel so reload_tab can recover cleanly
                if make_active {
                    self.sync_recovery_banner_from_shared(tab_id, &shared);
                }
                log::error!("[Servo] {}", reason);
                return Err(NexoraError::Engine(reason));
            }
        };

        if let Some(ref job) = self._job {
            unsafe {
                let proc_handle = HANDLE(child.as_raw_handle() as *mut _);
                let _ = AssignProcessToJobObject(job.0, proc_handle);
            }
        }

        let pid = child.id();
        let shared = Arc::new(ServoTabShared {
            pid,
            wd_port,
            child_hwnd: AtomicIsize::new(0),
            wd_session: Mutex::new(None),
            scroll_anchor:Mutex::new(None),commands: Mutex::new(Default::default()),
            closed: AtomicBool::new(false),
            is_active: AtomicBool::new(make_active),
            monitor: Default::default(),
            is_private: AtomicBool::new(is_private),
            muted: AtomicBool::new(ctx_muted),
            zoom_bits: AtomicU64::new(ctx_zoom.to_bits()),
            nav_depth: AtomicUsize::new(0),
            forward_depth: AtomicUsize::new(0),
            mute_writer: Mutex::new(()),
            safe_idle_secs: AtomicU64::new(0),
            last_active_secs: AtomicU64::new(crate::storage::history::current_epoch_secs().max(0) as u64),
            last_url: Mutex::new(initial_url.to_string()),
            health: Mutex::new(ServoTabHealth::Healthy),
        });

        self.tabs.borrow_mut().insert(
            tab_id,
            ServoTabEntry {
                child,
                shared: shared.clone(),
            },
        );

        if make_active {
            if let Some(previous) = self.select_child(tab_id) {
                if let Some(old) = self.tabs.borrow().get(&previous) {
                    let raw = old.shared.child_hwnd.load(Ordering::Acquire);
                    if raw != 0 {
                        unsafe {
                            let _ = SetWindowPos(HWND(raw as *mut _), None, 0, 0, 0, 0,
                                SWP_ASYNCWINDOWPOS | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_HIDEWINDOW);
                        }
                    }
                }
            }
            self.sync_recovery_banner_from_shared(tab_id, &shared);
        }

        let shared_bg = shared.clone();
        let parent_raw = self.parent_hwnd.0 as isize;
        let container_raw = self.container_hwnd.0 as isize;
        let bridge_port = self.bridge_port;
        watch_renderer_exit(&shared, tab_id, container_raw);
        std::thread::Builder::new()
            .name(format!("servo-attach-{}", tab_id))
            .spawn(move || Self::monitor_tab_thread(tab_id, shared_bg, parent_raw, container_raw, bridge_port,mapped_url))
            .ok();

        log::info!(
            "[Servo] Spawned servoshell.exe PID={} WebDriver={} private={} cert={:?} for tab #{}",
            pid,
            wd_port,
            is_private,
            self.cert_path.is_some(),
            tab_id
        );
        Ok(())
    }

    fn monitor_tab_thread(
        tab_id: usize,
        shared_bg: Arc<ServoTabShared>,
        parent_raw: isize,
        container_raw: isize,
        bridge_port: Option<u16>,
        startup_url:String,
    ) {
        let pid = shared_bg.pid;
        let wd_port = shared_bg.wd_port;
        let launch_deadline = Instant::now() + Duration::from_secs(15);

        while Instant::now() < launch_deadline && !shared_bg.closed.load(Ordering::SeqCst) {
            if !is_process_alive(pid) {
                let last_url = shared_bg.last_url.lock().map(|g| g.clone()).unwrap_or_default();
                if let Ok(mut h) = shared_bg.health.lock() {
                    if matches!(*h, ServoTabHealth::Crashed { .. }) { return; }
                    *h = ServoTabHealth::Failed {
                        url: last_url.clone(),
                        reason: format!("servoshell.exe (PID {}) exited during startup", pid),
                    };
                }
                log::error!("[Servo Tab #{}] Launch failed: PID {} exited early", tab_id, pid);
                unsafe {
                    let _ = PostMessageW(
                        HWND(container_raw as *mut _),
                        WM_SERVO_RECOVERY_REFRESH,
                        WPARAM(tab_id),
                        LPARAM(0),
                    );
                }
                return;
            }
            if let Some(child_hwnd) = find_window_by_pid(pid) {
                let raw = child_hwnd.0 as isize;
                shared_bg.child_hwnd.store(raw, Ordering::SeqCst);
                crate::browser::HostWindow::post_attach_child(parent_raw, raw, tab_id);
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }

        // Wait for W3C WebDriver session
        let wd_deadline = Instant::now() + Duration::from_secs(18);
        let mut active_sess: Option<String> = None;
        while Instant::now() < wd_deadline && !shared_bg.closed.load(Ordering::SeqCst) {
            if !is_process_alive(pid) {
                break;
            }
            if let Some(sess_id) = wd_create_session(wd_port) {
                if let Ok(mut g) = shared_bg.wd_session.lock() {
                    *g = Some(sess_id.clone());
                }
                if shared_bg.muted.load(Ordering::SeqCst) {
                    crate::media::audio_mute::set_process_audio_muted(pid, true);
                    let _ = wd_exec(
                        wd_port,
                        &sess_id,
                        &crate::media::audio_mute::mute_js_snippet(true),
                    );
                }
                let zoom = f64::from_bits(shared_bg.zoom_bits.load(Ordering::Relaxed));
                if (zoom - 1.0).abs() > 0.001 {
                    let _ = wd_exec(wd_port, &sess_id, &zoom_js_snippet(zoom));
                }
                if let Some(cur_u) = wd_get_string(wd_port, &format!("/session/{}/url", sess_id)) {
                    if cur_u.is_empty() || cur_u == "about:blank" {
                        // Starting WebDriver can replace a fast internal page with about:blank.
                        // Use the original mapped route, unless a newer visit is waiting.
                        let initial=&startup_url;
                        if !shared_bg.queued() && !initial.is_empty() && initial != "about:blank" && !initial.starts_with("nexora://") {
                            let _ = wd_post(
                                wd_port,
                                &format!("/session/{}/url", sess_id),
                                &format!(r#"{{"url":{}}}"#, serde_json::json!(initial)),
                            );
                        }
                    }
                }
                active_sess = Some(sess_id);
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }

        // The host may have processed the first attach message before set_webview.
        let child = shared_bg.child_hwnd.load(Ordering::Acquire);
        if child != 0 && !shared_bg.closed.load(Ordering::Acquire) {
            let parent=unsafe { windows::Win32::UI::WindowsAndMessaging::GetParent(HWND(child as *mut _)) };
            if parent.map(|h|h.0 as isize).ok()!=Some(container_raw) {
                crate::browser::HostWindow::post_attach_child(parent_raw,child,tab_id);
            }
        }
        let mut last_url = String::new();
        let mut last_title = String::new();
        let mut last_wd_ok = Instant::now();
        let mut consecutive_wd_failures: usize = 0;
        let mut last_poll = Instant::now() - Duration::from_secs(30);
        let mut last_mute_applied = false;
        let mut last_zoom_applied = 1.0_f64;
        let mut poll_tick: u32 = 0;
        let _ = shared_bg.monitor.set(std::thread::current());
        let mut was_active = false;

        while !shared_bg.closed.load(Ordering::SeqCst) {
            if !is_process_alive(pid) {
                report_renderer_exit(&shared_bg, tab_id, container_raw);
                break;
            }

            let is_active = shared_bg.is_active.load(Ordering::Acquire);
            let hidden = shared_bg.last_active_secs.load(Ordering::Acquire);
            let safe = shared_bg.safe_idle_secs.load(Ordering::Acquire);
            let mut interval = monitor_interval(is_active, hidden, safe);
            // Reduce expensive remote calls for established, idle background pages.
            // A queued command or activation wakes the worker independently.
            if !is_active && safe.saturating_sub(hidden) >= 120 && active_sess.is_some()
                && !shared_bg.muted.load(Ordering::Acquire) {
                interval = Duration::from_secs(60);
            }
            let activated = is_active && !was_active;
            was_active = is_active;
            if !activated && !(active_sess.is_some() && shared_bg.queued()) && last_poll.elapsed() < interval {
                let cap=if !is_active&&safe>hidden&&active_sess.is_some(){15}else{5};
                std::thread::park_timeout(interval.saturating_sub(last_poll.elapsed()).min(Duration::from_secs(cap)));
                continue;
            }
            last_poll = Instant::now();
            poll_tick = poll_tick.wrapping_add(1);

            // Always keep OS-level WASAPI mute in sync if enabled (silences new Shorts audio streams)
            let desired_muted = shared_bg.muted.load(Ordering::SeqCst);
            if desired_muted || desired_muted != last_mute_applied {
                if let Ok(_guard) = shared_bg.mute_writer.try_lock() {
                    if !shared_bg.closed.load(Ordering::Acquire) && desired_muted==shared_bg.muted.load(Ordering::Acquire) {
                        crate::media::audio_mute::set_process_audio_muted(pid, desired_muted);
                    }
                }
            }

            // Reconnect WebDriver session automatically if missing or dropped
            if active_sess.is_none() {
                if let Some(new_sess) = wd_create_session(wd_port) {
                    if let Ok(mut g) = shared_bg.wd_session.lock() {
                        *g = Some(new_sess.clone());
                    }
                    active_sess = Some(new_sess);
                    consecutive_wd_failures = 0;
                    last_wd_ok = Instant::now();
                    if let Ok(mut h) = shared_bg.health.lock() {
                    if matches!(*h, ServoTabHealth::Crashed { .. }) { return; }
                        if !matches!(*h, ServoTabHealth::Healthy) {
                            *h = ServoTabHealth::Healthy;
                            unsafe {
                                let _ = PostMessageW(
                                    HWND(container_raw as *mut _),
                                    WM_SERVO_RECOVERY_REFRESH,
                                    WPARAM(tab_id),
                                    LPARAM(0),
                                );
                            }
                        }
                    }
                }
            }

            let Some(ref sess_id) = active_sess else {
                consecutive_wd_failures += 1;
                if consecutive_wd_failures >= 10 && last_wd_ok.elapsed() > Duration::from_secs(20) {
                    let preserved_url = shared_bg.last_url.lock().map(|g| g.clone()).unwrap_or_default();
                    if let Ok(mut h) = shared_bg.health.lock() {
                    if matches!(*h, ServoTabHealth::Crashed { .. }) { return; }
                        *h = ServoTabHealth::Stalled {
                            url: preserved_url,
                            reason: "Control connection stalled while waiting for Servo WebDriver.".into(),
                        };
                    }
                    unsafe {
                        let _ = PostMessageW(
                            HWND(container_raw as *mut _),
                            WM_SERVO_RECOVERY_REFRESH,
                            WPARAM(tab_id),
                            LPARAM(0),
                        );
                    }
                }
                continue;
            };

            let commanded = shared_bg.run_next(sess_id);
            if commanded {shared_bg.safe_idle_secs.store(0,Ordering::Release);}
            if !is_active && !commanded {
                let started = crate::storage::history::current_epoch_secs().max(0) as u64;
                let safe = wd_exec(wd_port, sess_id, include_str!("servo_idle.js")).ok()
                    .and_then(|body| serde_json::from_str::<serde_json::Value>(&body).ok())
                    .is_some_and(|reply| reply["value"] == true);
                if !shared_bg.is_active.load(Ordering::Acquire) {
                    shared_bg.safe_idle_secs.store(if safe { started } else { 0 }, Ordering::Release);
                }
            }
            // Check document identity as well as URL, including same-address reloads.
            let mut needs_hooks = commanded;
            if is_active && (activated || poll_tick % 4 == 0) {
                needs_hooks |= wd_exec(wd_port,sess_id,"return !!window.__nexoraMediaEvents")
                    .ok().and_then(|r|serde_json::from_str::<serde_json::Value>(&r).ok())
                    .is_some_and(|r|r["value"]==false);
            }
            match wd_get_string(wd_port, &format!("/session/{}/url", sess_id)) {
                Some(raw_u) => {
                    consecutive_wd_failures = 0;
                    last_wd_ok = Instant::now();
                    if let Ok(mut h) = shared_bg.health.lock() {
                    if matches!(*h, ServoTabHealth::Crashed { .. }) { return; }
                        if !matches!(*h, ServoTabHealth::Healthy) {
                            *h = ServoTabHealth::Healthy;
                            unsafe {
                                let _ = PostMessageW(
                                    HWND(container_raw as *mut _),
                                    WM_SERVO_RECOVERY_REFRESH,
                                    WPARAM(tab_id),
                                    LPARAM(0),
                                );
                            }
                        }
                    }

                    let cur_url = Self::unmap_url(bridge_port, &raw_u);
                    let url_changed = !cur_url.is_empty() && cur_url != last_url;
                    let should_fetch_title = activated || url_changed || last_title.is_empty() || (is_active && poll_tick % 3 == 0);
                    let cur_title = if should_fetch_title {
                        wd_get_string(wd_port, &format!("/session/{}/title", sess_id)).unwrap_or_default()
                    } else {
                        String::new()
                    };
                    let cur_zoom = f64::from_bits(shared_bg.zoom_bits.load(Ordering::Relaxed));

                    if url_changed || needs_hooks {
                        if url_changed && !commanded && !last_url.is_empty() && last_url != "about:blank" {
                            shared_bg.nav_depth.fetch_add(1,Ordering::SeqCst);
                            shared_bg.forward_depth.store(0,Ordering::SeqCst);
                        }
                        last_url = cur_url.clone();
                        if let Some(bridge_port) = bridge_port {
                        let script = include_str!("../media/media_events.js").replace(
                            "window.chrome?.webview?.postMessage",
                            &format!("(m=>fetch('http://127.0.0.1:{bridge_port}/_nexora_ipc?tab={tab_id}',{{method:'POST',body:m}}))"));
                        let _ = wd_exec(wd_port,sess_id,&script);
                        }
                        if let Ok(mut g) = shared_bg.last_url.lock() {
                            *g = cur_url.clone();
                        }
                        if desired_muted {
                            if let Ok(_guard) = shared_bg.mute_writer.try_lock() {
                            if shared_bg.muted.load(Ordering::Acquire) {
                            let _ = wd_exec(
                                wd_port,
                                sess_id,
                                &crate::media::audio_mute::mute_js_snippet(true),
                            );
                            }
                            }
                        }
                        if (cur_zoom - 1.0).abs() > 0.001 {
                            let _ = wd_exec(wd_port, sess_id, &zoom_js_snippet(cur_zoom));
                        }
                    } else if desired_muted != last_mute_applied {
                        if let Ok(_guard) = shared_bg.mute_writer.try_lock() {
                        if shared_bg.muted.load(Ordering::Acquire) == desired_muted {
                        let _ = wd_exec(
                            wd_port,
                            sess_id,
                            &crate::media::audio_mute::mute_js_snippet(desired_muted),
                        );
                        }
                        }
                    } else if (cur_zoom - last_zoom_applied).abs() > 0.001 {
                        let _ = wd_exec(wd_port, sess_id, &zoom_js_snippet(cur_zoom));
                    }
                    last_mute_applied = desired_muted;
                    last_zoom_applied = cur_zoom;

                    if url_changed || (!cur_title.is_empty() && cur_title != last_title) {
                        if !cur_title.is_empty() {
                            last_title = cur_title.clone();
                        }
                        crate::browser::HostWindow::post_tab_meta(
                            parent_raw,
                            tab_id,
                            cur_url,
                            cur_title,
                        );
                    }
                }
                None => {
                    consecutive_wd_failures += 1;
                    // Try automatic reconnect after 3 consecutive failures while keeping slow sites safe
                    if consecutive_wd_failures >= 3 {
                        if let Some(reconn) = wd_create_session(wd_port) {
                            if let Ok(mut g) = shared_bg.wd_session.lock() {
                                *g = Some(reconn.clone());
                            }
                            active_sess = Some(reconn);
                            consecutive_wd_failures = 0;
                            last_wd_ok = Instant::now();
                            continue;
                        }
                    }
                    // Only surface Stalled if control remains dead > 20s and >= 8 consecutive tries
                    if consecutive_wd_failures >= 8 && last_wd_ok.elapsed() > Duration::from_secs(20) {
                        let preserved_url = shared_bg.last_url.lock().map(|g| g.clone()).unwrap_or_default();
                        if let Ok(mut h) = shared_bg.health.lock() {
                    if matches!(*h, ServoTabHealth::Crashed { .. }) { return; }
                            *h = ServoTabHealth::Stalled {
                                url: preserved_url,
                                reason: "Servo control channel stopped responding. You can reload this tab without closing others.".into(),
                            };
                        }
                        unsafe {
                            let _ = PostMessageW(
                                HWND(container_raw as *mut _),
                                WM_SERVO_RECOVERY_REFRESH,
                                WPARAM(tab_id),
                                LPARAM(0),
                            );
                        }
                    }
                }
            }
        }
    }

    pub fn set_visible(&self, visible: bool) {
        if !visible {
            if let Some(id) = self.active_tab_id.take() {
                if let Some(entry) = self.tabs.borrow().get(&id) {
                    let s=&entry.shared;
                    let child=s.child_hwnd.load(Ordering::Acquire);
                    if child!=0 { unsafe { let _ = SetWindowPos(HWND(child as *mut _),None,0,0,0,0,SWP_ASYNCWINDOWPOS | SWP_NOZORDER | SWP_NOSIZE | SWP_NOMOVE | SWP_HIDEWINDOW | SWP_NOACTIVATE); } }
                    s.last_active_secs.store(crate::storage::history::current_epoch_secs().max(0) as u64,Ordering::Release);
                    s.safe_idle_secs.store(0, Ordering::Release);
                    s.is_active.store(false,Ordering::Release);
                    if let Some(worker)=s.monitor.get(){worker.unpark();}
                }
            }
        }
        unsafe { let _ = ShowWindow(self.container_hwnd, if visible { SW_SHOW } else { SW_HIDE }); }
    }

    pub fn attach_child_hwnd(&self, child_hwnd_raw: isize, tab_id: usize) {
        let tabs = self.tabs.borrow();
        if child_hwnd_raw == 0 || !tabs.get(&tab_id).is_some_and(|entry|
            entry.shared.child_hwnd.load(Ordering::SeqCst) == child_hwnd_raw
        ) {
            return;
        }
        let child_hwnd = HWND(child_hwnd_raw as *mut _);
        unsafe {
            let mut owner=0;
            GetWindowThreadProcessId(child_hwnd,Some(&mut owner));
            if owner==0 || !tabs.get(&tab_id).is_some_and(|entry|entry.shared.pid==owner){return}
            let mut style = GetWindowLongPtrW(child_hwnd, GWL_STYLE);
            let remove_flags = (WS_POPUP.0
                | WS_CAPTION.0
                | WS_THICKFRAME.0
                | WS_MINIMIZEBOX.0
                | WS_MAXIMIZEBOX.0
                | WS_SYSMENU.0
                | WS_BORDER.0
                | WS_DLGFRAME.0) as isize;
            style &= !remove_flags;
            style |= (WS_CHILD.0 | WS_VISIBLE.0) as isize;
            SetWindowLongPtrW(child_hwnd, GWL_STYLE, style);

            let mut ex_style = GetWindowLongPtrW(child_hwnd, GWL_EXSTYLE);
            ex_style &= !(WS_EX_APPWINDOW.0 as isize);
            SetWindowLongPtrW(child_hwnd, GWL_EXSTYLE, ex_style);

            let _ = SetParent(child_hwnd, self.container_hwnd);

            let is_active = self.active_tab_id.get() == Some(tab_id);
            let b = self.bounds.get();
            let w = (b.right - b.left).max(1);
            let h = (b.bottom - b.top).max(1);
            let show_flag = if is_active { SWP_SHOWWINDOW } else { SWP_HIDEWINDOW };
            let _ = SetWindowPos(
                child_hwnd,
                None,
                0,
                -SERVO_BUILTIN_CHROME_CROP_Y,
                w,
                h + SERVO_BUILTIN_CHROME_CROP_Y,
                SWP_ASYNCWINDOWPOS | SWP_FRAMECHANGED | SWP_NOZORDER | SWP_NOACTIVATE | show_flag,
            );
        }
        log::info!(
            "[Servo] Embedded Window Class HWND=0x{:x} inside container HWND=0x{:x} for tab #{}",
            child_hwnd_raw,
            self.container_hwnd.0 as isize,
            tab_id
        );
    }

    pub fn close_tab_view(&self, tab_id: usize) {
        if let Some(entry) = self.tabs.borrow_mut().remove(&tab_id) {
            entry.shared.closed.store(true, Ordering::SeqCst);
            if let Some(worker) = entry.shared.monitor.get() { worker.unpark(); }
            // Send WM_CLOSE first so clean exits can flush normal profile storage before kill fallback
            let hwnd_raw = entry.shared.child_hwnd.load(Ordering::SeqCst);
            if hwnd_raw != 0 {
                unsafe {
                    let _ = PostMessageW(HWND(hwnd_raw as *mut _), WM_CLOSE, WPARAM(0), LPARAM(0));
                }
                unsafe { let _ = windows::Win32::UI::WindowsAndMessaging::ShowWindowAsync(
                    HWND(hwnd_raw as *mut _), windows::Win32::UI::WindowsAndMessaging::SW_HIDE); }
            }
            let mut child = entry.child;
            std::thread::spawn(move || {
                let deadline = Instant::now() + Duration::from_millis(450);
                while Instant::now() < deadline {
                    if let Ok(Some(_)) = child.try_wait() { return; }
                    std::thread::sleep(Duration::from_millis(25));
                }
                let _ = child.kill();
                let _ = child.wait();
            });
            if self.active_tab_id.get() == Some(tab_id) {
                self.active_tab_id.set(None);
            }
            log::info!("[Servo] Closed servoshell process PID={} for tab #{}", entry.shared.pid, tab_id);
        }
    }

    pub fn suspend_tab_view(&self, tab_id: usize) {
        self.close_tab_view(tab_id);
    }

    /// Hibernates excess idle background `servoshell.exe` processes beyond `max_warm`
    /// once inactive for at least `min_idle_secs`, keeping active/pinned/audio/PiP tabs warm.
    pub fn hibernate_idle_tabs(&self, max_warm: usize, min_idle_secs: u64) -> usize {
        let active_id = self.active_tab_id.get();
        let now_secs = crate::storage::history::current_epoch_secs().max(0) as u64;
        let (total_tabs, mut candidates): (usize, Vec<(usize, u64)>) = {
            let tabs = self.tabs.borrow();
            let keep = max_warm.max(1);
            if tabs.len() <= keep {
                return 0;
            }
            let protect = |id: usize| -> bool {
                if Some(id) == active_id {
                    return true;
                }
                unsafe {
                    let ptr = GetWindowLongPtrW(self.parent_hwnd, GWLP_USERDATA)
                        as *mut crate::browser::host_window::WindowContext;
                    if !ptr.is_null() {
                        if let Some(tab) = (*ptr).tab_manager.borrow().get_tab(id) {
                            return !tab.can_be_suspended();
                        }
                    }
                }
                false
            };
            let list = tabs
                .iter()
                .filter(|(&id, entry)| {
                    let ts = entry.shared.last_active_secs.load(Ordering::Relaxed);
                    now_secs.saturating_sub(ts) >= min_idle_secs && !protect(id)
                        && idle_sample_fresh(now_secs, ts, entry.shared.safe_idle_secs.load(Ordering::Acquire))
                })
                .map(|(&id, entry)| (id, entry.shared.last_active_secs.load(Ordering::Relaxed)))
                .collect();
            (tabs.len(), list)
        };

        let over = total_tabs.saturating_sub(max_warm.max(1));
        if over == 0 || candidates.is_empty() {
            return 0;
        }
        candidates.sort_by_key(|&(_, ts)| ts);
        let to_evict: Vec<usize> = candidates.into_iter().take(over).map(|(id, _)| id).collect();
        let count = to_evict.len();
        for tid in to_evict {
            unsafe {
                let ptr=GetWindowLongPtrW(self.parent_hwnd,GWLP_USERDATA) as *mut crate::browser::host_window::WindowContext;
                if !ptr.is_null() {
                    if let Some(tab)=(*ptr).tab_manager.borrow_mut().get_tab_mut(tid) {
                        if tab.suspend(){tab.suspension_reason=Some("Idle Servo renderer");}
                    }
                }
            }
            self.close_tab_view(tid);
        }
        if count > 0 {
            log::info!("[Servo] Hibernated {} idle background servoshell process(es) (max_warm={}).", count, max_warm);
        }
        count
    }

    pub fn has_tab_view(&self, tab_id: usize) -> bool {
        self.tabs.borrow().contains_key(&tab_id)
    }

    pub fn tab_health(&self, tab_id: usize) -> Option<ServoTabHealth> {
        self.tabs
            .borrow()
            .get(&tab_id)
            .and_then(|e| e.shared.health.lock().ok().map(|h| h.clone()))
    }

    fn sync_recovery_banner_from_shared(&self, tab_id: usize, shared: &ServoTabShared) {
        if self.container_state_ptr.is_null() {
            return;
        }
        let health = shared
            .health
            .lock()
            .map(|h| h.clone())
            .unwrap_or(ServoTabHealth::Healthy);
        unsafe {
            let st = &*self.container_state_ptr;
            st.active_tab_id.store(tab_id, Ordering::SeqCst);
            match health {
                ServoTabHealth::Healthy | ServoTabHealth::Stalled { .. } => {
                    st.show_recovery.store(false, Ordering::SeqCst);
                    if !st.reload_btn.0.is_null() {
                        let _ = ShowWindow(st.reload_btn, SW_HIDE);
                    }
                }
                ServoTabHealth::Failed { url, reason }
                | ServoTabHealth::Crashed { url, reason } => {
                    if let Ok(mut g) = st.banner_title.lock() {
                        *g = "Tab stopped responding".into();
                    }
                    if let Ok(mut g) = st.banner_url.lock() {
                        *g = url;
                    }
                    if let Ok(mut g) = st.banner_detail.lock() {
                        *g = reason;
                    }
                    st.show_recovery.store(true, Ordering::SeqCst);
                    if !st.reload_btn.0.is_null() {
                        let _ = ShowWindow(st.reload_btn, SW_SHOW);
                    }
                    let hwnd_raw = shared.child_hwnd.load(Ordering::SeqCst);
                    if hwnd_raw != 0 {
                        let _ = ShowWindow(HWND(hwnd_raw as *mut _), SW_HIDE);
                    }
                }
            }
            let _ = InvalidateRect(self.container_hwnd, None, true);
        }
    }

    fn select_child(&self, tab_id: usize) -> Option<usize> {
        let previous = self.active_tab_id.replace(Some(tab_id)).filter(|id| *id != tab_id);
        let tabs = self.tabs.borrow();
        let now = crate::storage::history::current_epoch_secs().max(0) as u64;
        for id in previous.into_iter().chain([tab_id]) {
            if let Some(entry) = tabs.get(&id) {
                entry.shared.last_active_secs.store(now, Ordering::Release);
                entry.shared.safe_idle_secs.store(0, Ordering::Release);
                entry.shared.is_active.store(id == tab_id, Ordering::Release);
                if let Some(worker) = entry.shared.monitor.get() { worker.unpark(); }
            }
        }
        previous
    }

    pub fn protects_work(&self, tab_id: usize) -> bool {
        self.tabs.borrow().get(&tab_id).is_some_and(|entry| {
            let s = &entry.shared;
            s.is_active.load(Ordering::Acquire) || !idle_sample_fresh(
                crate::storage::history::current_epoch_secs().max(0) as u64,
                s.last_active_secs.load(Ordering::Acquire),
                s.safe_idle_secs.load(Ordering::Acquire))
        })
    }

    pub fn switch_to_tab(&self, tab_id: usize, bounds: RECT) -> Result<()> {
        if !self.has_tab_view(tab_id) {
            let (target_url, tab_muted, tab_zoom, tab_private) = unsafe {
                let ptr = GetWindowLongPtrW(self.parent_hwnd, GWLP_USERDATA)
                    as *mut crate::browser::host_window::WindowContext;
                if !ptr.is_null() {
                    (*ptr)
                        .tab_manager
                        .borrow()
                        .get_tab(tab_id)
                        .map(|t| (t.url.clone(), t.is_muted, t.zoom_factor, t.is_private))
                        .unwrap_or(("nexora://home".into(), false, 1.0, false))
                } else {
                    ("nexora://home".into(), false, 1.0, false)
                }
            };
            self.create_tab_view_with_privacy(tab_id, &target_url, bounds, true, tab_private)?;
            if tab_muted {
                self.set_tab_muted(tab_id, true);
            }
            if (tab_zoom - 1.0).abs() > 0.001 {
                let _ = self.set_tab_zoom(tab_id, tab_zoom);
            }
            return Ok(());
        }

        if self.bounds.get() != bounds {
            let _ = self.set_bounds(bounds.left, bounds.top, bounds.right - bounds.left, bounds.bottom - bounds.top);
        }
        let w = (bounds.right - bounds.left).max(1);
        let h = (bounds.bottom - bounds.top).max(1);
        let mut active_shared: Option<Arc<ServoTabShared>> = None;
        let previous = self.select_child(tab_id);
        let tabs = self.tabs.borrow();
        for id in [tab_id].into_iter().chain(previous) {
            let Some(entry) = tabs.get(&id) else { continue };
            let hwnd_raw = entry.shared.child_hwnd.load(Ordering::SeqCst);
            if id == tab_id {
                active_shared = Some(entry.shared.clone());
            }
            if hwnd_raw != 0 {
                let ch = HWND(hwnd_raw as *mut _);
                unsafe {
                    let healthy = entry
                        .shared
                        .health
                        .lock()
                        .map(|g| matches!(*g, ServoTabHealth::Healthy | ServoTabHealth::Stalled { .. }))
                        .unwrap_or(true);
                    if id == tab_id && healthy {
                        let _ = SetWindowPos(
                            ch,
                            None,
                            0,
                            -SERVO_BUILTIN_CHROME_CROP_Y,
                            w,
                            h + SERVO_BUILTIN_CHROME_CROP_Y,
                            SWP_ASYNCWINDOWPOS | SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                        );
                    } else {
                        let _ = SetWindowPos(
                            ch,
                            None,
                            0,
                            0,
                            0,
                            0,
                            SWP_ASYNCWINDOWPOS | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_HIDEWINDOW,
                        );
                    }
                }
            }
        }
        drop(tabs);
        if let Some(sh) = active_shared {
            self.sync_recovery_banner_from_shared(tab_id, &sh);
        }
        Ok(())
    }

    pub fn set_bounds(&self, x: i32, y: i32, width: i32, height: i32) -> Result<()> {
        let w = width.max(1);
        let h = height.max(1);
        self.bounds.set(RECT {
            left: x,
            top: y,
            right: x + w,
            bottom: y + h,
        });
        unsafe {
            let _ = MoveWindow(self.container_hwnd, x, y, w, h, true);
            if !self.container_state_ptr.is_null() {
                let st = &*self.container_state_ptr;
                if !st.reload_btn.0.is_null() {
                    let _ = MoveWindow(st.reload_btn, ((w - 132) / 2).max(16), (h / 2) + 48, 132, 34, true);
                }
            }
        }
        if let Some(active_id) = self.active_tab_id.get() {
            if let Some(entry) = self.tabs.borrow().get(&active_id) {
                let hwnd_raw = entry.shared.child_hwnd.load(Ordering::SeqCst);
                if hwnd_raw != 0 {
                    unsafe {
                        let _ = SetWindowPos(
                            HWND(hwnd_raw as *mut _),
                            None,
                            0,
                            -SERVO_BUILTIN_CHROME_CROP_Y,
                            w,
                            h + SERVO_BUILTIN_CHROME_CROP_Y,
                            SWP_ASYNCWINDOWPOS | SWP_NOZORDER | SWP_NOACTIVATE,
                        );
                    }
                }
            }
        }
        Ok(())
    }

    pub fn notify_parent_position_changed(&self) {}

    pub fn navigate(&self, target_url: &str) -> Result<()> {
        let active_id = self.active_tab_id.get().unwrap_or(1);
        self.navigate_tab(active_id, target_url)
    }

    pub fn navigate_tab(&self, tab_id: usize, target_url: &str) -> Result<()> {
        if !self.has_tab_view(tab_id) {
            return self.create_tab_view(tab_id, target_url, self.bounds.get(), true);
        }

        // If tab previously crashed/stalled, cleanly respawn it to navigate to target_url
        let needs_respawn = self
            .tabs
            .borrow()
            .get(&tab_id)
            .is_some_and(|e| {
                !matches!(*e.shared.health.lock().unwrap(), ServoTabHealth::Healthy)
                    || !is_process_alive(e.shared.pid)
            });
        if needs_respawn {
            let is_priv = self
                .tabs
                .borrow()
                .get(&tab_id)
                .map(|e| e.shared.is_private.load(Ordering::Relaxed))
                .unwrap_or(false);
            let was_active = self.active_tab_id.get() == Some(tab_id);
            self.close_tab_view(tab_id);
            return self.create_tab_view_with_privacy(
                tab_id,
                target_url,
                self.bounds.get(),
                was_active,
                is_priv,
            );
        }

        let mapped = self.map_url(tab_id, target_url);
        if let Some(entry) = self.tabs.borrow().get(&tab_id) {
            let shared = entry.shared.clone();
            shared.last_active_secs.store(crate::storage::history::current_epoch_secs().max(0) as u64, Ordering::Relaxed);
            shared.enqueue(Navigation::Visit(mapped));
        }
        Ok(())
    }

    pub fn reload(&self) -> Result<()> {
        let active_id = self.active_tab_id.get().unwrap_or(1);
        self.reload_tab(active_id)
    }

    pub fn reload_tab(&self, tab_id: usize) -> Result<()> {
        if !self.has_tab_view(tab_id) {
            let (url, _, is_priv) = self.read_tab_context_full(tab_id);
            return self.create_tab_view_with_privacy(
                tab_id,
                &url,
                self.bounds.get(),
                self.active_tab_id.get() == Some(tab_id),
                is_priv,
            );
        }
        let recover_info = self.tabs.borrow().get(&tab_id).and_then(|e| {
            let dead = !is_process_alive(e.shared.pid);
            let unhealthy = e
                .shared
                .health
                .lock()
                .map(|h| !matches!(*h, ServoTabHealth::Healthy))
                .unwrap_or(false);
            if dead || unhealthy {
                let u = e.shared.last_url.lock().map(|g| g.clone()).unwrap_or_default();
                let priv_flag = e.shared.is_private.load(Ordering::Relaxed);
                Some((u, priv_flag))
            } else {
                None
            }
        });

        if let Some((preserved_url, is_priv)) = recover_info {
            let target = if preserved_url.is_empty() {
                "nexora://home".to_string()
            } else {
                preserved_url
            };
            log::info!("[Servo Tab #{}] Recovering crashed/stalled tab to '{}'", tab_id, target);
            let was_active = self.active_tab_id.get() == Some(tab_id);
            self.close_tab_view(tab_id);
            return self.create_tab_view_with_privacy(
                tab_id,
                &target,
                self.bounds.get(),
                was_active,
                is_priv,
            );
        }

        if let Some(entry) = self.tabs.borrow().get(&tab_id) {
            entry.shared.enqueue(Navigation::Refresh);
        }
        Ok(())
    }

    pub fn can_go_back_tab(&self, tab_id: usize) -> bool {
        self.tabs
            .borrow()
            .get(&tab_id)
            .is_some_and(|e| e.shared.nav_depth.load(Ordering::SeqCst) > 0)
    }

    pub fn can_go_forward_tab(&self, tab_id: usize) -> bool {
        self.tabs
            .borrow()
            .get(&tab_id)
            .is_some_and(|e| e.shared.forward_depth.load(Ordering::SeqCst) > 0)
    }

    pub fn go_back_tab(&self, tab_id: usize) -> Result<bool> {
        let Some(entry) = self.tabs.borrow().get(&tab_id).map(|e| e.shared.clone()) else {
            return Ok(false);
        };
        if entry.nav_depth.load(Ordering::SeqCst) == 0 {
            return Ok(false);
        }
        let restore_scroll = unsafe {
            let ptr = GetWindowLongPtrW(self.parent_hwnd, GWLP_USERDATA)
                as *mut crate::browser::host_window::WindowContext;
            if !ptr.is_null() {
                (*ptr).tab_manager.borrow().get_tab(tab_id).and_then(|t| t.pending_restore_scroll)
            } else {
                None
            }
        };

        entry.enqueue(Navigation::Back(restore_scroll));
        Ok(true)
    }

    pub fn go_forward_tab(&self, tab_id: usize) -> Result<bool> {
        let Some(entry) = self.tabs.borrow().get(&tab_id).map(|e| e.shared.clone()) else {
            return Ok(false);
        };
        if entry.forward_depth.load(Ordering::SeqCst) == 0 {
            return Ok(false);
        }
        entry.enqueue(Navigation::Forward);
        Ok(true)
    }

    pub fn execute_script(&self, script: &str) -> Result<()> {
        if let Some(active_id) = self.active_tab_id.get() {
            return self.execute_script_tab(active_id, script);
        }
        Ok(())
    }

    pub(crate) fn script_ready(&self, tab_id: usize) -> bool {
        self.tabs.borrow().get(&tab_id).is_some_and(|entry| {
            entry.shared.wd_session.lock().is_ok_and(|session| session.is_some())
        })
    }

    pub fn execute_script_tab(&self, tab_id: usize, script: &str) -> Result<()> {
        if let Some(entry) = self.tabs.borrow().get(&tab_id) {
            let wd_port = entry.shared.wd_port;
            let sess_opt = entry.shared.wd_session.lock().ok().and_then(|g| g.clone());
            if let Some(sess_id) = sess_opt {
                let script_owned = script.to_string();
                std::thread::spawn(move || {
                    let result=wd_exec(wd_port, &sess_id, &script_owned);
                    if result.is_err() {
                        log::warn!("Servo script request failed");
                    }
                });
                return Ok(());
            }
        }
        Err(NexoraError::Engine("Servo tab is not ready to execute scripts".into()))
    }

    pub fn is_tab_muted(&self, tab_id: usize) -> bool {
        self.tabs
            .borrow()
            .get(&tab_id)
            .is_some_and(|e| e.shared.muted.load(Ordering::SeqCst))
    }

    pub fn set_tab_muted(&self, tab_id: usize, muted: bool) {
        if let Some(entry) = self.tabs.borrow().get(&tab_id) {
            if entry.shared.muted.swap(muted,Ordering::SeqCst)==muted { return; }
            let shared = entry.shared.clone();
            let pid = entry.shared.pid;
            let wd_port = entry.shared.wd_port;
            let sess_opt = entry.shared.wd_session.lock().ok().and_then(|g| g.clone());
            std::thread::spawn(move || {
                let Ok(_guard) = shared.mute_writer.lock() else { return };
                if shared.closed.load(Ordering::Acquire) || shared.muted.load(Ordering::Acquire) != muted { return; }
                crate::media::audio_mute::set_process_audio_muted(pid, muted);
                if let Some(sess_id) = sess_opt {
                    let _ = wd_exec(
                        wd_port,
                        &sess_id,
                        &crate::media::audio_mute::mute_js_snippet(muted),
                    );
                }
            });
        }
    }

    pub fn set_tab_zoom(&self, tab_id: usize, zoom: f64) -> Result<()> {
        let clamped = zoom.clamp(0.25, 5.0);
        if let Some(entry) = self.tabs.borrow().get(&tab_id) {
            if entry.shared.zoom_bits.swap(clamped.to_bits(), Ordering::AcqRel)==clamped.to_bits() {return Ok(());}
            let wd_port = entry.shared.wd_port;
            let sess_opt = entry.shared.wd_session.lock().ok().and_then(|g| g.clone());
            if let Some(sess_id) = sess_opt {
                std::thread::spawn(move || {
                    let _ = wd_exec(wd_port, &sess_id, &zoom_js_snippet(clamped));
                });
            }
        }
        Ok(())
    }

    pub fn get_tab_zoom(&self, tab_id: usize) -> f64 {
        self.tabs
            .borrow()
            .get(&tab_id)
            .map(|e| f64::from_bits(e.shared.zoom_bits.load(Ordering::Relaxed)))
            .unwrap_or(1.0)
    }

    pub fn set_tab_private(&self, tab_id: usize, is_private: bool) {
        if let Some(entry) = self.tabs.borrow().get(&tab_id) {
            entry.shared.is_private.store(is_private, Ordering::Relaxed);
        }
    }

    pub fn record_external_nav(&self, tab_id: usize) {
        if let Some(entry) = self.tabs.borrow().get(&tab_id) {
            entry.shared.nav_depth.fetch_add(1, Ordering::SeqCst);
        }
    }

    pub fn tab_pid(&self, tab_id: usize) -> Option<u32> {
        self.tabs.borrow().get(&tab_id).map(|e| e.shared.pid)
    }

    pub fn eval_tab_json(&self, tab_id: usize, script: &str) -> Option<String> {
        let (wd_port, sess_opt) = {
            let tabs = self.tabs.borrow();
            let entry = tabs.get(&tab_id)?;
            let sess = entry.shared.wd_session.lock().ok().and_then(|g| g.clone());
            (entry.shared.wd_port, sess)
        };
        let sess_id = sess_opt?;
        wd_exec(wd_port, &sess_id, script).ok()
    }

    pub fn tab_is_private(&self, tab_id: usize) -> bool {
        self.tabs
            .borrow()
            .get(&tab_id)
            .map(|e| e.shared.is_private.load(Ordering::Relaxed))
            .unwrap_or(false)
    }

    pub fn poll_interval_ms(&self, tab_id: usize) -> u64 {
        let active = self
            .tabs
            .borrow()
            .get(&tab_id)
            .map(|e| e.shared.is_active.load(Ordering::Relaxed))
            .unwrap_or(false);
        if active { ACTIVE_POLL_MS } else { BACKGROUND_POLL_MS }
    }

    pub fn recovery_button_visible(&self) -> bool {
        unsafe {
            if self.container_state_ptr.is_null() {
                return false;
            }
            let btn = (*self.container_state_ptr).reload_btn;
            !btn.0.is_null() && IsWindowVisible(btn).as_bool()
        }
    }

    unsafe extern "system" fn container_wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut ContainerWndState;
        match msg {
            WM_CREATE => LRESULT(0),
            WM_ERASEBKGND => LRESULT(1),
            WM_COMMAND => {
                let cmd_id = wparam.0 & 0xffff;
                if cmd_id == IDC_SERVO_RELOAD_BTN && !ptr.is_null() {
                    let st = &*ptr;
                    let tab_id = st.active_tab_id.load(Ordering::SeqCst);
                    let parent = st.parent_hwnd;
                    let ctx_ptr = GetWindowLongPtrW(parent, GWLP_USERDATA)
                        as *mut crate::browser::host_window::WindowContext;
                    if !ctx_ptr.is_null() {
                        if let Some(ref engine) = (*ctx_ptr).webview {
                            let _ = engine.reload_tab(tab_id);
                        }
                    }
                    return LRESULT(0);
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_SERVO_RECOVERY_REFRESH => {
                if !ptr.is_null() {
                    let st = &*ptr;
                    let tab_id = wparam.0;
                    let ctx_ptr = GetWindowLongPtrW(st.parent_hwnd, GWLP_USERDATA)
                        as *mut crate::browser::host_window::WindowContext;
                    if !ctx_ptr.is_null() {
                        if let Some(crate::engine::BrowserEngine::Servo(sv)) = (*ctx_ptr).webview.as_deref() {
                            if let Some(entry) = sv.tabs.borrow().get(&tab_id) {
                                if sv.active_tab_id.get() == Some(tab_id) {
                                    sv.sync_recovery_banner_from_shared(tab_id, &entry.shared);
                                }
                            }
                        } else if let Some(crate::engine::BrowserEngine::Ultralight(ul)) = (*ctx_ptr).webview.as_deref() {
                            if let Some(sv) = ul.media.get() {
                                if let Some(entry) = sv.tabs.borrow().get(&tab_id) {
                                    if sv.active_tab_id.get() == Some(tab_id) {
                                        sv.sync_recovery_banner_from_shared(tab_id, &entry.shared);
                                    }
                                }
                            }
                        }
                    }
                }
                LRESULT(0)
            }
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let hdc = BeginPaint(hwnd, &mut ps);
                let brush = CreateSolidBrush(rgb(20, 20, 21));
                FillRect(hdc, &ps.rcPaint, brush);
                let _ = DeleteObject(brush);

                if !ptr.is_null() {
                    let st = &*ptr;
                    if st.show_recovery.load(Ordering::SeqCst) {
                        let mut cr = RECT::default();
                        let _ = windows::Win32::UI::WindowsAndMessaging::GetClientRect(hwnd, &mut cr);
                        let w = cr.right - cr.left;
                        let h = cr.bottom - cr.top;
                        let card = RECT {
                            left: ((w - 460) / 2).max(16),
                            top: ((h / 2) - 104).max(16),
                            right: ((w + 460) / 2).min(w - 16),
                            bottom: ((h / 2) + 104).min(h - 16),
                        };
                        let card_bg = CreateSolidBrush(rgb(25, 25, 27));
                        FillRect(hdc, &card, card_bg);
                        let _ = DeleteObject(card_bg);

                        let _ = SetBkMode(hdc, TRANSPARENT);
                        let title = st.banner_title.lock().map(|g| g.clone()).unwrap_or_default();
                        let url = st.banner_url.lock().map(|g| g.clone()).unwrap_or_default();
                        let detail = st.banner_detail.lock().map(|g| g.clone()).unwrap_or_default();

                        let _ = SelectObject(hdc, st.title_font);
                        let _ = SetTextColor(hdc, rgb(237, 237, 237));
                        let mut r_title = RECT { left: card.left + 20, top: card.top + 20, right: card.right - 20, bottom: card.top + 52 };
                        let mut w_title: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
                        let _ = DrawTextW(hdc, &mut w_title, &mut r_title, DT_CENTER | DT_SINGLELINE);

                        let _ = SelectObject(hdc, st.body_font);
                        let _ = SetTextColor(hdc, rgb(160, 160, 168));
                        let mut r_url = RECT { left: card.left + 20, top: card.top + 54, right: card.right - 20, bottom: card.top + 78 };
                        let mut w_url: Vec<u16> = url.encode_utf16().chain(std::iter::once(0)).collect();
                        let _ = DrawTextW(hdc, &mut w_url, &mut r_url, DT_CENTER | DT_SINGLELINE | DT_END_ELLIPSIS);

                        let _ = SetTextColor(hdc, rgb(133, 133, 139));
                        let mut r_det = RECT { left: card.left + 20, top: card.top + 82, right: card.right - 20, bottom: card.top + 132 };
                        let mut w_det: Vec<u16> = detail.encode_utf16().chain(std::iter::once(0)).collect();
                        let _ = DrawTextW(hdc, &mut w_det, &mut r_det, DT_CENTER | DT_WORDBREAK);
                    }
                }
                let _ = EndPaint(hwnd, &mut ps);
                LRESULT(0)
            }
            WM_DESTROY => {
                if !ptr.is_null() {
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                    let boxed = Box::from_raw(ptr);
                    let _ = DeleteObject(boxed.title_font);
                    let _ = DeleteObject(boxed.body_font);
                }
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }

    // --- Local Micro-Bridge HTTP Server ---

    fn run_bridge_server(listener: TcpListener, stop: Arc<AtomicBool>, parent_raw: isize,internal_pages:bool,private:bool) {
        while !stop.load(Ordering::SeqCst) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                    let _ = stream.set_nonblocking(false);
                    let mut buf = [0u8; 16384];
                    let n = read_bridge_message(&mut stream, &mut buf).unwrap_or(0);
                    if n == 0 {
                        continue;
                    }
                    let req = String::from_utf8_lossy(&buf[..n]);
                    let first_line = req.lines().next().unwrap_or("");
                    let mut parts = first_line.split_whitespace();
                    let method = parts.next().unwrap_or("GET");
                    let raw_path = parts.next().unwrap_or("/");
                    let (path, query) = raw_path.split_once('?').unwrap_or((raw_path, ""));

                    let tab_id: usize = query
                        .split('&')
                        .find_map(|kv| kv.strip_prefix("tab="))
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(1);

                    if method == "OPTIONS" {
                        let resp = "HTTP/1.1 204 No Content\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Methods: POST, GET, OPTIONS\r\nAccess-Control-Allow-Headers: Content-Type\r\nConnection: close\r\n\r\n";
                        let _ = stream.write_all(resp.as_bytes());
                        continue;
                    }

                    if method == "POST" && path == "/_nexora_ipc" {
                        let body = req.split("\r\n\r\n").nth(1).unwrap_or("").trim().to_string();
                        if !body.is_empty() {
                            let action = serde_json::from_str::<serde_json::Value>(&body).unwrap_or_default();
                            if !internal_pages && !matches!(action["action"].as_str(),Some("media_active"|"playback"|"pip_state"|"page_metrics")) { continue; }
                            if let Ok(val) = serde_json::from_str::<serde_json::Value>(&body) {
                                if val.get("type").and_then(|v| v.as_str()) == Some("servo_meta") {
                                    let url = val.get("url").and_then(|v| v.as_str()).unwrap_or("").to_string();
                                    let title = val.get("title").and_then(|v| v.as_str()).unwrap_or("").to_string();
                                    if !url.is_empty() || !title.is_empty() {
                                        crate::browser::HostWindow::post_tab_meta(parent_raw, tab_id, url, title);
                                    }
                                    let resp = "HTTP/1.1 200 OK\r\nAccess-Control-Allow-Origin: *\r\nContent-Type: application/json\r\nContent-Length: 11\r\nConnection: close\r\n\r\n{\"ok\":true}";
                                    let _ = stream.write_all(resp.as_bytes());
                                    continue;
                                }
                            }
                            crate::browser::HostWindow::post_ipc_message(parent_raw, tab_id, body);
                        }
                        let resp = "HTTP/1.1 200 OK\r\nAccess-Control-Allow-Origin: *\r\nContent-Type: application/json\r\nContent-Length: 11\r\nConnection: close\r\n\r\n{\"ok\":true}";
                        let _ = stream.write_all(resp.as_bytes());
                        continue;
                    }

                    if !internal_pages {continue;}
                    if let Some(page) = path.strip_prefix("/nexora/") {
                        let nexora_url = format!("nexora://{}", page);
                        let html = crate::engine::WebViewEngine::internal_for_window(&nexora_url,private)
                            .unwrap_or_else(|| {
                                crate::engine::WebViewEngine::render_error_page(
                                    &nexora_url,
                                    "ERR_INTERNAL_PAGE_NOT_FOUND",
                                )
                            });
                        let shim = format!(
                            "<script>window.chrome=window.chrome||{{}};window.chrome.webview={{postMessage:function(m){{fetch('/_nexora_ipc?tab={}',{{method:'POST',headers:{{'Content-Type':'application/json'}},body:String(m)}});}}}};</script>",
                            tab_id
                        );
                        let injected = if html.contains("</body>") {
                            html.replacen("</body>", &format!("{}</body>", shim), 1)
                        } else {
                            format!("{}{}", html, shim)
                        };
                        let header = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
                            injected.len()
                        );
                        let _ = stream.write_all(header.as_bytes());
                        let _ = stream.write_all(injected.as_bytes());
                    } else {
                        let resp = "HTTP/1.1 404 Not Found\r\nContent-Length: 9\r\nConnection: close\r\n\r\nNot Found";
                        let _ = stream.write_all(resp.as_bytes());
                    }
                }
                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(60));
                }
                Err(_) => break,
            }
        }
    }
}

impl Drop for ServoBackend {
    fn drop(&mut self) {
        self.bridge_stop.store(true, Ordering::SeqCst);
        let keys: Vec<usize> = self.tabs.borrow().keys().copied().collect();
        for k in keys {
            self.close_tab_view(k);
        }
        unsafe {
            let _ = DestroyWindow(self.container_hwnd);
        }
    }
}

// TCP can split the HTTP headers and the JSON payload across reads.
fn read_bridge_message(input: &mut impl std::io::Read, buffer: &mut [u8]) -> Option<usize> {
    let mut n = 0;
    while n < buffer.len() {
        let amount = input.read(&mut buffer[n..]).ok()?;
        if amount == 0 { return None; }
        n += amount;
        let Some(end) = buffer[..n].windows(4).position(|w| w == b"\r\n\r\n") else { continue };
        let headers = std::str::from_utf8(&buffer[..end]).ok()?;
        let length = headers.lines().filter_map(|line| line.split_once(':'))
            .find(|(key,_)| key.eq_ignore_ascii_case("content-length"))
            .map(|(_,s)| s.trim().parse::<usize>()).transpose().ok()?.unwrap_or(0);
        let total = (end + 4).checked_add(length)?;
        if total > buffer.len() {return None;}
        if n < total { input.read_exact(&mut buffer[n..total]).ok()?; }
        return Some(total);
    }
    None
}

#[test]
fn bridge_waits_for_split_json() {
    use std::io::Read;
    let header = b"POST / HTTP/1.1\r\nContent-Length: 2\r\n\r\n";
    let mut storage = [0;128];
    let mut message = header.as_slice().chain(b"{}".as_slice());
    assert_eq!(read_bridge_message(&mut message,&mut storage),Some(header.len()+2));
    assert_eq!(read_bridge_message(&mut header.as_slice(),&mut storage),None);
}

fn zoom_js_snippet(zoom: f64) -> String {
    format!(
        "try {{ window.__nexoraTabZoom = {z}; if (document.documentElement) {{ document.documentElement.style.zoom = '{z}'; }} }} catch(_) {{}}",
        z = zoom
    )
}

fn report_renderer_exit(shared: &ServoTabShared, tab_id: usize, container: isize) {
    if shared.closed.load(Ordering::Acquire) {
        return;
    }
    let url = shared
        .last_url
        .lock()
        .map(|s| s.clone())
        .unwrap_or_default();
    if let Ok(mut health) = shared.health.lock() {
        if matches!(*health, ServoTabHealth::Crashed { .. })
            || shared.closed.load(Ordering::Acquire)
        {
            return;
        }
        *health = ServoTabHealth::Crashed {
            url,
            reason: format!(
                "Servo renderer process (PID {}) stopped unexpectedly.",
                shared.pid
            ),
        };
    }
    if let Some(worker) = shared.monitor.get() {
        worker.unpark();
    }
    unsafe {
        let _ = PostMessageW(
            HWND(container as *mut _),
            WM_SERVO_RECOVERY_REFRESH,
            WPARAM(tab_id),
            LPARAM(0),
        );
    }
}

// A page command can outlive the renderer. Wait on the process without
// polling or holding the tab alive while WebDriver drains outstanding I/O.
fn watch_renderer_exit(shared: &Arc<ServoTabShared>, tab_id: usize, container: isize) {
    let pid = shared.pid;
    let weak = Arc::downgrade(shared);
    let _ = std::thread::Builder::new()
        .name(format!("servo-exit-{tab_id}"))
        .stack_size(128 * 1024)
        .spawn(move || {
            let Ok(handle) = (unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, pid) }) else {
                return;
            };
            let result = unsafe { WaitForSingleObject(handle, u32::MAX) };
            unsafe {
                let _ = CloseHandle(handle);
            }
            if result == WAIT_OBJECT_0 {
                if let Some(state) = weak.upgrade() {
                    report_renderer_exit(&state, tab_id, container);
                }
            }
        });
}

fn is_process_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    unsafe {
        match OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            Ok(h) => {
                let wait = WaitForSingleObject(h, 0);
                let _ = CloseHandle(h);
                wait != WAIT_OBJECT_0
            }
            Err(_) => false,
        }
    }
}

struct EnumPidCtx {
    target_pid: u32,
    found: Option<HWND>,
}

unsafe extern "system" fn enum_pid_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let ctx = &mut *(lparam.0 as *mut EnumPidCtx);
    let mut pid: u32 = 0;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if pid == ctx.target_pid && IsWindowVisible(hwnd).as_bool() {
        let mut cls_buf = [0u16; 128];
        let cls_len = GetClassNameW(hwnd, &mut cls_buf);
        let cls_name = if cls_len > 0 {
            String::from_utf16_lossy(&cls_buf[..cls_len as usize])
        } else {
            String::new()
        };
        let mut rect = RECT::default();
        let _ = GetWindowRect(hwnd, &mut rect);
        let rw = rect.right - rect.left;
        let rh = rect.bottom - rect.top;
        if cls_name != "Winit Thread Event Target" && rw >= 100 && rh >= 100 {
            ctx.found = Some(hwnd);
            return BOOL(0);
        }
    }
    BOOL(1)
}

fn find_window_by_pid(target_pid: u32) -> Option<HWND> {
    let mut ctx = EnumPidCtx {
        target_pid,
        found: None,
    };
    unsafe {
        let _ = EnumWindows(Some(enum_pid_proc), LPARAM((&mut ctx as *mut EnumPidCtx) as isize));
    }
    ctx.found
}

pub(crate) fn alloc_loopback_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .and_then(|l| l.local_addr().map(|a| a.port()))
        .unwrap_or(17888)
}

pub(crate) fn wd_create_session(port: u16) -> Option<String> {
    let body = wd_post(port, "/session", r#"{"capabilities":{"alwaysMatch":{"pageLoadStrategy":"none"}}}"#).ok()?;
    let val: serde_json::Value = serde_json::from_str(&body).ok()?;
    val.get("value")
        .and_then(|v| v.get("sessionId"))
        .and_then(|s| s.as_str())
        .map(String::from)
}

pub(crate) fn wd_exec_script(port: u16, sess_id: &str, script: &str) {
    let _ = wd_exec(port, sess_id, script);
}

pub(crate) fn wd_navigate(port: u16, sess_id: &str, url: &str) {
    let body = serde_json::json!({ "url": url }).to_string();
    let _ = wd_post(port, &format!("/session/{}/url", sess_id), &body);
}

fn wd_request(
    port: u16,
    method: &str,
    path: &str,
    json_body: Option<&str>,
    timeout: Duration,
) -> Result<String> {
    let mut stream = TcpStream::connect(("127.0.0.1", port))
        .map_err(|e| NexoraError::Engine(format!("Servo WebDriver connect failed: {}", e)))?;
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(timeout));
    let _ = stream.set_write_timeout(Some(timeout));
    let body_str = json_body.unwrap_or("");
    // Close each WebDriver socket cleanly after response so servoshell's tiny_http worker
    // threads are never pinned idle waiting for another request on a pooled socket.
    let req = if json_body.is_some() {
        format!(
            "{} {} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            method, path, port, body_str.len(), body_str
        )
    } else {
        format!(
            "{} {} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nConnection: close\r\n\r\n",
            method, path, port
        )
    };
    stream
        .write_all(req.as_bytes())
        .map_err(|e| NexoraError::Engine(format!("Servo WebDriver write failed: {}", e)))?;
    let mut raw = String::new();
    stream.read_to_string(&mut raw)
        .map_err(|e| NexoraError::Engine(format!("Servo WebDriver response failed: {e}")))?;
    let (headers, body) = raw.split_once("\r\n\r\n")
        .ok_or_else(|| NexoraError::Engine("Incomplete Servo WebDriver response".into()))?;
    if !headers.split_whitespace().nth(1).is_some_and(|code| code.starts_with('2')) {
        return Err(NexoraError::Engine(format!("Servo WebDriver failed: {}", headers.lines().next().unwrap_or_default())));
    }
    Ok(body.to_owned())
}

pub(crate) fn wd_http_request_pub(port: u16, method: &str, path: &str, json_body: Option<&str>) -> Option<String> {
    wd_request(port, method, path, json_body, Duration::from_secs(3)).ok()
}

fn wd_exec(port: u16, sess_id: &str, script: &str) -> Result<String> {
    let body = serde_json::json!({ "script": script, "args": [] }).to_string();
    wd_post(port, &format!("/session/{}/execute/sync", sess_id), &body)
}

fn wd_post(port: u16, path: &str, json_body: &str) -> Result<String> {
    wd_request(port, "POST", path, Some(json_body), Duration::from_secs(5))
}

fn wd_get_string(port: u16, path: &str) -> Option<String> {
    let body = wd_request(port, "GET", path, None, Duration::from_millis(2000)).ok()?;
    let val: serde_json::Value = serde_json::from_str(&body).ok()?;
    val.get("value").and_then(|v| v.as_str()).map(String::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_servo_tab_health_variants() {
        let crashed = ServoTabHealth::Crashed {
            url: "https://example.com".into(),
            reason: "exit".into(),
        };
        assert!(matches!(crashed, ServoTabHealth::Crashed { .. }));
        assert!(!is_process_alive(0));
    }
}
