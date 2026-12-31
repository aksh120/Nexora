#[path="vault.rs"]
pub(crate) mod vault;
#[path="extensions.rs"]
pub(crate) mod extensions;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::Path;
use std::sync::mpsc::channel;
use windows::core::{Interface, PCWSTR, PWSTR};
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::System::WinRT::EventRegistrationToken;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::*;

fn error_cause(code:&str)->&'static str{
 let c=code.to_ascii_lowercase();
 if ["certificate","cert_","tls","ssl"].iter().any(|v|c.contains(v)){"Certificate check failed. Verify the address and clock before retrying."}
 else if ["dns","resolve","name_not"].iter().any(|v|c.contains(v)){"The site name could not be resolved."}
 else if c.contains("block"){"The request was blocked. Check site protection."}
 else if c.contains("offline")||c.contains("disconnected"){"Network disconnected."}
 else if c.contains("crash")||c.contains("process"){"The renderer stopped. Reload to restart it."}
 else{"Unable to connect"}
}
#[test]fn safe_error_links(){
 let page=WebViewEngine::render_error_page("javascript:alert(1)","TLS<script>");
 assert!(!page.contains("href=\"javascript:")&&!page.contains("TLS<script>"));
 assert!(page.contains("Certificate check failed"));
 let page=WebViewEngine::render_error_page("https://example.org/a?one=1&two=2","DNS");
 assert!(page.contains("href=\"https://example.org/a?one=1&amp;two=2")&&page.contains("could not be resolved"));
 assert!(error_cause("offline").contains("disconnected"));
 assert!(error_cause("blocked").contains("blocked"));
 assert!(error_cause("crash").contains("renderer"));
}
fn navigation_issue(code: COREWEBVIEW2_WEB_ERROR_STATUS) -> Option<&'static str> {
    match code {
        COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED => None,
        COREWEBVIEW2_WEB_ERROR_STATUS_HOST_NAME_NOT_RESOLVED => Some("Cannot resolve host · Check address or DNS"),
        COREWEBVIEW2_WEB_ERROR_STATUS_TIMEOUT => Some("Connection timed out · Retry"),
        COREWEBVIEW2_WEB_ERROR_STATUS_CANNOT_CONNECT => Some("Cannot connect · Check network"),
        COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_EXPIRED => Some("Expired certificate · Check system clock"),
        _ => Some("Page load failed · Check the browser error page"),
    }
}

#[test]
fn navigation_errors_separate_cancellation_from_failure() {
    assert_eq!(navigation_issue(COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED), None);
    assert!(navigation_issue(COREWEBVIEW2_WEB_ERROR_STATUS_TIMEOUT).unwrap().contains("timed out"));
    assert!(navigation_issue(COREWEBVIEW2_WEB_ERROR_STATUS_HOST_NAME_NOT_RESOLVED).unwrap().contains("DNS"));
}


use crate::core::error::{NexoraError, Result};

pub struct TabView {
    last_bounds:std::cell::Cell<Option<RECT>>,
    pub tab_id: usize,
    pub controller: ICoreWebView2Controller,
    pub webview: ICoreWebView2,
    pub is_internal_page: bool,
    pub is_soft_suspended: bool,
    pub current_url: String,
    pub current_title: String,
}

pub struct WebViewEngine {
    pub hwnd: HWND,
    environment: ICoreWebView2Environment,
    active_tab_id: Cell<Option<usize>>,
    bounds: Cell<RECT>,
    tab_views: RefCell<HashMap<usize, TabView>>,
    pending: RefCell<HashMap<usize, String>>,
    transfers: std::rc::Rc<crate::downloads::native::Transfers>,
}

// Keep the loader in memory for delayed WebView2 callbacks. Lightweight modes
// never enter this function and can start without WebView2Loader.dll installed.
type CreateEnvironment = unsafe extern "system" fn(
    PCWSTR, PCWSTR, *mut std::ffi::c_void, *mut std::ffi::c_void,
) -> windows::core::HRESULT;

fn webview2_entry_point() -> Result<CreateEnvironment> {
    use std::sync::OnceLock;
    use windows::Win32::Foundation::FreeLibrary;
    use windows::Win32::System::LibraryLoader::{
        GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_DEFAULT_DIRS,
    };
    static ENTRY: OnceLock<std::result::Result<CreateEnvironment, String>> = OnceLock::new();
    ENTRY.get_or_init(|| unsafe {
        let module = LoadLibraryExW(windows::core::w!("WebView2Loader.dll"), None, LOAD_LIBRARY_SEARCH_DEFAULT_DIRS)
            .map_err(|e| format!("Could not load WebView2Loader.dll for Standard mode: {e}"))?;
        match GetProcAddress(module, windows::core::s!("CreateCoreWebView2EnvironmentWithOptions")) {
            Some(proc) => Ok(std::mem::transmute::<unsafe extern "system" fn() -> isize, CreateEnvironment>(proc)),
            None => {
                let _ = FreeLibrary(module);
                Err("The WebView2 loader is missing its environment entry point".into())
            }
        }
    }).clone().map_err(NexoraError::Engine)
}

impl WebViewEngine {
    pub fn new(hwnd: HWND, user_data_dir: &Path, initial_url: &str) -> Result<Self> {
        let bounds = RECT { left: 0, top: crate::ui::layout::TOP_CHROME_HEIGHT, right: 1280, bottom: 800 };
        Self::new_for_tab(hwnd, user_data_dir, 1, initial_url, bounds)
    }

    pub fn new_for_tab(hwnd: HWND, user_data_dir: &Path, initial_tab_id: usize, initial_url: &str, default_bounds: RECT) -> Result<Self> {
        unsafe {
            // Initialize COM for UI apartment thread
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }

        std::fs::create_dir_all(user_data_dir)?;
        let udata_str = user_data_dir.to_string_lossy().to_string();
        let udata_wide = windows::core::HSTRING::from(udata_str.as_str());

        // Hardware video acceleration and low-overhead flags via GPU capabilities & user config
        let cfg = crate::app::application::ApplicationPaths::resolve()
            .map(|p| crate::app::config::NexoraConfig::load_or_default(&p.app_data_dir))
            .unwrap_or_default();

        let gpu_caps = crate::media::GpuCapabilities::detect(cfg.hardware_acceleration);
        let mut browser_args_vec: Vec<String> = gpu_caps
            .build_browser_switches()
            .into_iter()
            .map(String::from)
            .collect();

        let (disk,media)=if cfg.adaptive_cache{
            crate::performance::MemoryPressureMonitor::query_system_memory().map(|info|match info.avail_phys_bytes>>30{
                0..=1=>(128,64),2..=5=>(256,128),_=>(512,256)
            }).unwrap_or((256,128))
        }else{(cfg.disk_cache_limit_mb,cfg.media_cache_limit_mb)};
        browser_args_vec.extend(crate::storage::cache::size_arguments(disk,media));

        if let Some(angle_sw) = cfg.angle_backend.as_chromium_switch().filter(|_|cfg.hardware_acceleration) {
            browser_args_vec.push(angle_sw.to_string());
        }

        if cfg.hardware_acceleration && cfg.raster_threads > 0 {
            browser_args_vec.push(format!("--num-raster-threads={}", cfg.raster_threads));
        }

        match cfg.streaming_engine_mode {
            crate::app::config::StreamingEngineMode::Ultralight => {
                browser_args_vec.push("--renderer-process-limit=1".to_string());
                browser_args_vec.push("--js-flags=--max-old-space-size=128".to_string());
            }
            crate::app::config::StreamingEngineMode::Servo => {
                browser_args_vec.push("--renderer-process-limit=2".to_string());
                browser_args_vec.push("--js-flags=--max-old-space-size=192".to_string());
            }
            crate::app::config::StreamingEngineMode::Standard => {}
        }

        if let Some(template)=match cfg.dns_choice{
            1=>Some("https://cloudflare-dns.com/dns-query"),
            2=>Some("https://dns.google/dns-query"),
            _=>None
        }{
            browser_args_vec.push("--dns-over-https-mode=secure".into());
            browser_args_vec.push(format!("--dns-over-https-templates={template}"));
        }
        let browser_args = browser_args_vec.join(" ");

        log::info!("Configuring Microsoft WebView2 Environment:");
        log::info!("  UserDataFolder: {}", udata_str);
        log::info!("  Arguments:      {}", browser_args);

        let options = CoreWebView2EnvironmentOptions::default();
        unsafe {
            options.set_additional_browser_arguments(browser_args);
            options.set_are_browser_extensions_enabled(!crate::app::application::ephemeral());
        }
        let options_iface: ICoreWebView2EnvironmentOptions = options.into();

        // 1. Create WebView2 Environment
        let (tx_env, rx_env) = channel();
        let env_handler = CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(move |res, env| {
            let _ = tx_env.send((res, env));
            Ok(())
        }));

        unsafe {
            let create = webview2_entry_point()?;
            create(
                PCWSTR::null(),
                PCWSTR(udata_wide.as_ptr()),
                options_iface.as_raw(),
                env_handler.as_raw(),
            ).ok()
            .map_err(|e| NexoraError::Engine(format!("Failed to invoke CreateCoreWebView2EnvironmentWithOptions: {}", e)))?;
        }

        let (res_env, env_opt) = wait_with_pump(rx_env)
            .map_err(|e| NexoraError::Engine(format!("Environment pump failed: {}", e)))?;
        res_env.map_err(|e| NexoraError::Engine(format!("Environment creation returned error: {}", e)))?;
        let environment = env_opt.ok_or_else(|| NexoraError::Engine("Null WebView2 Environment returned".into()))?;

        log::info!("WebView2 Environment created successfully.");

        let engine = Self {
            hwnd,
            environment,
            active_tab_id: Cell::new(Some(initial_tab_id)),
            bounds: Cell::new(default_bounds),
            tab_views: RefCell::new(HashMap::new()),
            pending: RefCell::new(HashMap::new()),
            transfers: crate::downloads::native::Transfers::new(),
        };

        engine.create_tab_view(initial_tab_id, initial_url, default_bounds, true)?;

        Ok(engine)
    }

    /// Creates and configures an independent WebView2 controller for a tab view.
    pub fn create_tab_view(&self, tab_id: usize, initial_url: &str, bounds: RECT, make_active: bool) -> Result<()> {
        if self.tab_views.borrow().contains_key(&tab_id) {
            log::info!("[TabView] Tab #{} already exists, skipping creation.", tab_id);
            return Ok(());
        }

        log::info!("[TabView] Creating persistent controller for Tab #{} (make_active: {})...", tab_id, make_active);

        let (tx_ctl, rx_ctl) = channel();
        let ctl_handler = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(move |res, ctl| {
            let _ = tx_ctl.send((res, ctl));
            Ok(())
        }));

        self.request_controller(tab_id, &ctl_handler)?;

        let (res_ctl, ctl_opt) = wait_with_pump(rx_ctl)
            .map_err(|e| NexoraError::Engine(format!("Controller pump failed for tab #{}: {}", tab_id, e)))?;
        res_ctl.map_err(|e| NexoraError::Engine(format!("Controller creation returned error for tab #{}: {}", tab_id, e)))?;
        let controller = ctl_opt.ok_or_else(|| NexoraError::Engine(format!("Null WebView2 Controller returned for tab #{}", tab_id)))?;

        self.install_controller(controller,tab_id,initial_url,bounds,make_active)
    }

    fn request_controller(&self, tab_id: usize, ctl_handler: &ICoreWebView2CreateCoreWebView2ControllerCompletedHandler) -> Result<()> {
        unsafe {
            let ptr = windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(
                self.hwnd, windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA,
            ) as *mut crate::browser::host_window::WindowContext;
            let private = !ptr.is_null() && (*ptr).tab_manager.borrow()
                .get_tab(tab_id).is_some_and(|tab| tab.is_private);
            if private {
                self.environment.cast::<ICoreWebView2Environment10>().and_then(|env| {
                    let options = env.CreateCoreWebView2ControllerOptions()?;
                    options.SetIsInPrivateModeEnabled(BOOL(1))?;
                    env.CreateCoreWebView2ControllerWithOptions(self.hwnd, &options, ctl_handler)
                })
            } else {
                self.environment.CreateCoreWebView2Controller(self.hwnd, ctl_handler)
            }
                .map_err(|e| NexoraError::Engine(format!("Failed to invoke CreateCoreWebView2Controller for tab #{}: {}", tab_id, e)))?;
        }

        Ok(())
    }

    pub fn is_pending(&self, id: usize) -> bool { self.pending.borrow().contains_key(&id) }

    /// UI opens and restores must not nest a message loop inside a click handler.
    pub fn activate(&self, owner: &std::rc::Rc<crate::engine::BrowserEngine>, tab_id: usize, bounds: RECT) -> Result<()> {
        self.bounds.set(bounds);
        if self.has_tab_view(tab_id) { return self.switch_to_tab(tab_id, bounds); }
        // Never leave the previous origin interactive under the new address.
        self.hide_previous(tab_id);
        unsafe { let _ = windows::Win32::Graphics::Gdi::InvalidateRect(self.hwnd, None, false); }
        if self.pending.borrow().contains_key(&tab_id) { return Ok(()); }
        let hwnd = self.hwnd;
        let ptr = unsafe { windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(
            hwnd, windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA
        ) as *mut crate::browser::host_window::WindowContext };
        if ptr.is_null() { return Err(NexoraError::Navigation("Window closed".into())); }
        let tabs = unsafe { (*ptr).tab_manager.clone() };
        let url = tabs.borrow().get_tab(tab_id).map(|t|t.url.clone())
            .ok_or_else(|| NexoraError::Navigation("Tab closed".into()))?;
        self.pending.borrow_mut().insert(tab_id,url);
        unsafe { let _ = windows::Win32::Graphics::Gdi::UpdateWindow(hwnd); }
        tabs.borrow_mut().set_loading(tab_id,true);
        unsafe { (*ptr).start_loader_timer(hwnd); }
        let weak = std::rc::Rc::downgrade(owner);
        let callback_tabs = tabs.clone();
        let callback = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(move |status, ctl| {
            let tabs = &callback_tabs;
            let Some(owner) = weak.upgrade() else { return Ok(()) };
            let crate::engine::BrowserEngine::WebView2(view) = owner.as_ref() else { return Ok(()) };
            let pending = view.pending.borrow_mut().remove(&tab_id);
            let state = tabs.borrow().get_tab(tab_id).map(|t|(t.zoom_factor,t.is_muted));
            let (Some(target), Some((zoom,muted))) = (pending,state) else {
                if let Some(c) = ctl { unsafe { let _ = c.Close(); } }
                return Ok(());
            };
            let active = tabs.borrow().active_tab_id() == Some(tab_id);
            let result = match (status,ctl) {
                (Ok(()),Some(controller)) => view.install_controller(controller,tab_id,&target,view.bounds.get(),active),
                _ => Err(NexoraError::Navigation("Controller unavailable".into())),
            };
            if result.is_err() {
                tabs.borrow_mut().set_loading(tab_id,false);
                if active { crate::browser::HostWindow::tab_failed(hwnd,tab_id); }
            } else {
                if muted { view.set_tab_muted(tab_id,true); }
                if zoom != 1.0 { let _ = view.set_tab_zoom(tab_id,zoom); }
            }
            Ok(())
        }));
        if let Err(err) = self.request_controller(tab_id,&callback) {
            self.pending.borrow_mut().remove(&tab_id);
            tabs.borrow_mut().set_loading(tab_id,false);
            return Err(err);
        }
        Ok(())
    }

    fn install_controller(&self, controller: ICoreWebView2Controller, tab_id: usize, initial_url: &str, bounds: RECT, make_active: bool) -> Result<()> {
        let webview = unsafe {
            controller.CoreWebView2()
                .map_err(|e| NexoraError::Engine(format!("Failed to get CoreWebView2 from controller for tab #{}: {}", tab_id, e)))?
        };

        unsafe {
            let host = self.hwnd;
            let keys = AcceleratorKeyPressedEventHandler::create(Box::new(move |_,args| {
                if let Some(args) = args {
                    let mut key = 0;
                    let mut kind = COREWEBVIEW2_KEY_EVENT_KIND::default();
                    args.VirtualKey(&mut key)?;
                    args.KeyEventKind(&mut kind)?;
                    if kind == COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN {
                        let Some(action) = crate::browser::HostWindow::tool_shortcut(key) else { return Ok(()) };
                        args.SetHandled(BOOL(1))?;
                        let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(host,
                            crate::browser::host_window::WM_TOOL_SHORTCUT,windows::Win32::Foundation::WPARAM(action),windows::Win32::Foundation::LPARAM(0));
                    }
                }
                Ok(())
            }));
            let mut key_token = EventRegistrationToken::default();
            let _ = controller.add_AcceleratorKeyPressed(&keys,&mut key_token);
            let _ = controller.SetBounds(bounds);
            let _ = controller.SetIsVisible(make_active);
            if make_active {
                let _ = controller.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
            }
            if let Ok(settings) = webview.Settings() {
                let _ = settings.SetIsScriptEnabled(true);
                let _ = settings.SetIsWebMessageEnabled(true);
                let _ = settings.SetAreDefaultScriptDialogsEnabled(true);
                let _ = settings.SetIsStatusBarEnabled(false);
                let _ = settings.SetAreDevToolsEnabled(cfg!(debug_assertions));
                let _ = settings.SetIsBuiltInErrorPageEnabled(true);
            }
        }

        unsafe {
            let script = windows::core::HSTRING::from(include_str!("../media/media_events.js"));
            let _ = webview.AddScriptToExecuteOnDocumentCreated(PCWSTR(script.as_ptr()), None);
        }
        let private = unsafe {
            let ptr = windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(self.hwnd,
                windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA) as *mut crate::browser::host_window::WindowContext;
            ptr.is_null() || (*ptr).tab_manager.borrow().get_tab(tab_id).is_none_or(|tab|tab.is_private)
        };
        if private || crate::app::application::ephemeral(){
            unsafe{
                if let Ok(profile)=webview.cast::<ICoreWebView2_13>().and_then(|v|v.Profile()).and_then(|p|p.cast::<ICoreWebView2Profile6>()){
                    let _=profile.SetIsPasswordAutosaveEnabled(false);
                    let _=profile.SetIsGeneralAutofillEnabled(false);
                }
            }
        }
        self.transfers.attach(&webview,private,tab_id);
        // Hook per-tab event handlers
        self.setup_tab_event_handlers(tab_id, &controller, &webview, self.hwnd)?;

        let is_internal = initial_url.starts_with("nexora://") || initial_url.is_empty() || initial_url == "about:blank";
        let initial_title = if is_internal {
            match initial_url {
                "nexora://settings" => "Settings",
                "nexora://diagnostics" => "Diagnostics",
                "nexora://bookmarks" => "Bookmarks",
                "nexora://history" => "History",
                "nexora://downloads" => "Downloads",
                _ => "Nexora Home",
            }.to_string()
        } else {
            "New Tab".to_string()
        };

        let tab_view = TabView {
            last_bounds:Default::default(),
            tab_id,
            controller,
            webview,
            is_internal_page: is_internal,
            is_soft_suspended: false,
            current_url: initial_url.to_string(),
            current_title: initial_title,
        };

        unsafe {
            Self::set_memory_usage_target(&tab_view.webview, !make_active);
        }

        self.tab_views.borrow_mut().insert(tab_id, tab_view);

        // Perform initial navigation
        if let Err(err) = self.navigate_tab(tab_id, initial_url) {
            self.close_tab_view(tab_id);
            return Err(err);
        }

        if make_active {
            self.hide_previous(tab_id);
        }
        log::info!("[TabView] Tab #{} initialized successfully.", tab_id);
        Ok(())
    }

    // Background controllers are already hidden. Only touch the view being
    // replaced, and only after the destination was shown successfully.
    fn hide_previous(&self,tab_id:usize) {
        if let Some(old) = self.active_tab_id.replace(Some(tab_id)).filter(|id|*id!=tab_id) {
            if let Some(view) = self.tab_views.borrow().get(&old) {
                unsafe {
                    let _ = view.controller.SetIsVisible(false);
                    Self::set_memory_usage_target(&view.webview,true);
                }
            }
        }
    }

    pub fn switch_to_tab(&self, tab_id: usize, bounds: RECT) -> Result<()> {
        self.bounds.set(bounds);
        // 1. Ensure destination tab view exists (lazy restore if suspended)
        let exists = self.tab_views.borrow().contains_key(&tab_id);
        if !exists {
            let (target_url, tab_zoom, tab_muted) = unsafe {
                let ptr = windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(
                    self.hwnd,
                    windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA,
                ) as *mut crate::browser::host_window::WindowContext;
                if !ptr.is_null() {
                    let tabs = (*ptr).tab_manager.borrow();
                    tabs.get_tab(tab_id)
                        .map(|t| (t.url.clone(), t.zoom_factor, t.is_muted))
                        .unwrap_or(("nexora://home".into(), 1.0, false))
                } else {
                    ("nexora://home".into(), 1.0, false)
                }
            };
            self.create_tab_view(tab_id, &target_url, bounds, true)?;
            let _ = self.set_tab_zoom(tab_id, tab_zoom);
            if tab_muted {
                self.set_tab_muted(tab_id, true);
            }
        }

        // Show the destination before hiding the old controller, regardless of map order.
        let mut views = self.tab_views.borrow_mut();
        let target = views.get_mut(&tab_id)
            .ok_or_else(|| NexoraError::Navigation(format!("Missing view for tab {tab_id}")))?;
        unsafe {
            if target.is_soft_suspended {
                Self::resume_webview(&target.webview, tab_id);
                target.is_soft_suspended = false;
            }
            Self::set_memory_usage_target(&target.webview, false);
            if target.last_bounds.get()!=Some(bounds){
                target.controller.SetBounds(bounds).map_err(|e|NexoraError::Navigation(format!("Resize tab {tab_id}: {e}")))?;
                target.last_bounds.set(Some(bounds));
            }
            target.controller.SetIsVisible(true)
                .map_err(|err| NexoraError::Navigation(format!("Cannot show tab {tab_id}: {err}")))?;
        }
        let controller = views[&tab_id].controller.clone();
        drop(views);
        self.hide_previous(tab_id);
        unsafe {
            let _ = controller.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
        }

        Ok(())
    }

    /// Closes a tab view and releases its WebView2 controller resources.
    pub fn close_tab_view(&self, tab_id: usize) {
        self.pending.borrow_mut().remove(&tab_id);
        if let Some(view) = self.tab_views.borrow_mut().remove(&tab_id) {
            unsafe {
                let _ = view.controller.SetIsVisible(false);
                let _ = view.controller.Close();
            }
            log::info!("[TabView] Tab #{} controller closed and dropped.", tab_id);
        }
        if self.active_tab_id.get() == Some(tab_id) {
            self.active_tab_id.set(None);
        }
    }

    /// Soft-suspends a background tab natively via `ICoreWebView2_3::TrySuspend` + low memory target,
    /// keeping its controller alive for instant `Resume()` when switching back.
    pub fn suspend_tab_view(&self, tab_id: usize) {
        let mut views = self.tab_views.borrow_mut();
        if let Some(view) = views.get_mut(&tab_id) {
            if view.is_soft_suspended {
                return;
            }
            view.is_soft_suspended = true;
            unsafe {
                let _ = view.controller.SetIsVisible(false);
                Self::set_memory_usage_target(&view.webview, true);
                Self::try_suspend_webview(&view.webview, tab_id);
            }
            log::info!("[TabView] Tab #{} soft-suspended via TrySuspend + LOW memory target.", tab_id);
        }
    }

    /// Hard-suspends a tab view under critical memory pressure, closing its controller completely.
    pub fn hard_suspend_tab_view(&self, tab_id: usize) {
        if let Some(view) = self.tab_views.borrow_mut().remove(&tab_id) {
            unsafe {
                let _ = view.controller.SetIsVisible(false);
                let _ = view.controller.Close();
            }
            log::info!("[TabView] Tab #{} hard-suspended: controller closed under critical pressure.", tab_id);
        }
    }

    unsafe fn set_memory_usage_target(webview: &ICoreWebView2, low: bool) {
        if let Ok(wv19) = webview.cast::<ICoreWebView2_19>() {
            let level = if low {
                COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
            } else {
                COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
            };
            let _ = wv19.SetMemoryUsageTargetLevel(level);
        }
    }

    unsafe fn try_suspend_webview(webview: &ICoreWebView2, tab_id: usize) {
        if let Ok(wv3) = webview.cast::<ICoreWebView2_3>() {
            let handler = TrySuspendCompletedHandler::create(Box::new(move |res, succeeded| {
                log::debug!(
                    "[TabView] Tab #{} TrySuspend callback (hr={:?}, succeeded={:?})",
                    tab_id,
                    res,
                    succeeded
                );
                Ok(())
            }));
            let _ = wv3.TrySuspend(&handler);
        }
    }

    unsafe fn resume_webview(webview: &ICoreWebView2, tab_id: usize) {
        if let Ok(wv3) = webview.cast::<ICoreWebView2_3>() {
            let _ = wv3.Resume();
            log::info!("[TabView] Tab #{} resumed natively via ICoreWebView2_3::Resume.", tab_id);
        }
    }

    pub fn has_tab_view(&self, tab_id: usize) -> bool {
        self.tab_views.borrow().contains_key(&tab_id)
    }

    pub fn protects_transfer(&self,id:usize)->bool{self.transfers.protects(id)}
    pub fn schedule_downloads(&self){self.transfers.schedule();}
    pub fn download_popover(&self)->bool{
        use windows::core::Interface;
        self.active_tab_id().and_then(|id|self.tab_views.borrow().get(&id)?.webview.cast::<ICoreWebView2_9>().ok())
            .is_some_and(|v|unsafe{v.OpenDefaultDownloadDialog().is_ok()})
    }

    pub fn active_tab_id(&self) -> Option<usize> {
        self.active_tab_id.get()
    }

    pub fn set_bounds(&self, x: i32, y: i32, width: i32, height: i32) -> Result<()> {
        let rect = RECT {
            left: x,
            top: y,
            right: x + width,
            bottom: y + height,
        };
        self.bounds.set(rect);
        if let Some(active_id) = self.active_tab_id.get() {
            if let Some(view) = self.tab_views.borrow().get(&active_id) {
                unsafe {
                    self.controller_set_bounds(&view.controller, rect)?;
                    view.last_bounds.set(Some(rect));
                }
            }
        }
        Ok(())
    }

    unsafe fn controller_set_bounds(&self, controller: &ICoreWebView2Controller, rect: RECT) -> Result<()> {
        controller.SetBounds(rect)
            .map_err(|e| NexoraError::Engine(format!("Failed to set webview bounds: {}", e)))?;
        Ok(())
    }

    pub fn notify_parent_position_changed(&self) {
        if let Some(active_id) = self.active_tab_id.get() {
            if let Some(view) = self.tab_views.borrow().get(&active_id) {
                unsafe {
                    let _ = view.controller.NotifyParentWindowPositionChanged();
                }
            }
        }
    }

    pub fn navigate(&self, target_url: &str) -> Result<()> {
        let active_id = unsafe {
            let ptr = windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(
                self.hwnd,
                windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA,
            ) as *mut crate::browser::host_window::WindowContext;
            if !ptr.is_null() {
                (*ptr).tab_manager.borrow().active_tab_id().unwrap_or(1)
            } else {
                self.active_tab_id.get().unwrap_or(1)
            }
        };
        self.navigate_tab(active_id, target_url)
    }

    pub fn navigate_tab(&self, tab_id: usize, target_url: &str) -> Result<()> {
        if let Some(url) = self.pending.borrow_mut().get_mut(&tab_id) {
            *url = target_url.to_owned();
            return Ok(());
        }
        if !self.has_tab_view(tab_id) {
            let active = unsafe {
                let ptr = windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(
                    self.hwnd, windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA,
                ) as *mut crate::browser::host_window::WindowContext;
                if ptr.is_null() || (*ptr).tab_manager.borrow().get_tab(tab_id).is_none() {
                    return Err(NexoraError::Navigation(format!("Unknown tab #{tab_id}")));
                }
                (*ptr).tab_manager.borrow().active_tab_id() == Some(tab_id)
            };
            return self.create_tab_view(tab_id, target_url, self.bounds.get(), active);
        }
        let clean_url = target_url.trim_end_matches('/');

        let is_internal = clean_url == "nexora://home"
            || clean_url == "nexora://newtab"
            || clean_url == "nexora:"
            || clean_url == "nexora://settings"
            || clean_url == "nexora://diagnostics"
            || clean_url == "nexora://bookmarks"
            || clean_url == "nexora://history"
            || clean_url == "nexora://downloads"
            || clean_url.is_empty();

        if is_internal {
            unsafe {
                let ptr = windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(
                    self.hwnd,
                    windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA,
                ) as *mut crate::browser::host_window::WindowContext;
                if !ptr.is_null() {
                    let mut tabs = (*ptr).tab_manager.borrow_mut();
                    tabs.set_loading(tab_id, false);
                    tabs.set_tab_pip(tab_id, false);
                    let page = match clean_url {
                        "" | "nexora:" | "nexora://newtab" => "nexora://home",
                        url => url,
                    };
                    tabs.update_url(tab_id, page);
                    let is_active = tabs.active_tab_id() == Some(tab_id);
                    drop(tabs);
                    if is_active {
                        (*ptr).reset_loader(self.hwnd);
                    }
                }
            }
            let private=unsafe{crate::browser::host_window::private_window::is_private(self.hwnd)};
            let html=if private&&Self::home_url(clean_url){include_str!("../home/private.html").to_string()}else{self.render_internal_page(clean_url)};
            let views = self.tab_views.borrow();
            if let Some(view) = views.get(&tab_id) {
                log::info!("[TabView] Rendering internal page '{}' for Tab #{} ({} bytes)", clean_url, tab_id, html.len());
                let wide = windows::core::HSTRING::from(html.as_str());
                unsafe {
                    view.webview.NavigateToString(PCWSTR(wide.as_ptr()))
                        .map_err(|e| NexoraError::Navigation(format!("NavigateToString failed: {}", e)))?;
                }
            }
            drop(views);
            if let Some(view) = self.tab_views.borrow_mut().get_mut(&tab_id) {
                view.is_internal_page = true;
                view.current_url = if clean_url.is_empty() || clean_url == "nexora:" || clean_url == "nexora://newtab" {
                    "nexora://home".to_string()
                } else {
                    clean_url.to_string()
                };
            }
            return Ok(());
        }

        let normalized = if target_url.starts_with("http://")
            || target_url.starts_with("https://")
            || target_url.starts_with("edge://")
            || target_url.starts_with("about:")
            || target_url.starts_with("data:")
        {
            target_url.to_string()
        } else {
            format!("https://{}", target_url)
        };

        let views = self.tab_views.borrow();
        if let Some(view) = views.get(&tab_id) {
            log::info!("[TabView] Navigating tab #{} to: {}", tab_id, normalized);
            let wide = windows::core::HSTRING::from(normalized.as_str());
            unsafe {
                view.webview.Navigate(PCWSTR(wide.as_ptr()))
                    .map_err(|e| NexoraError::Navigation(format!("Navigation failed for {}: {}", normalized, e)))?;
            }
        }
        drop(views);
        if let Some(view) = self.tab_views.borrow_mut().get_mut(&tab_id) {
            view.is_internal_page = false;
            view.current_url = normalized;
        }
        Ok(())
    }

    pub fn navigate_to_string(&self, html_content: &str) -> Result<()> {
        if let Some(active_id) = self.active_tab_id.get() {
            let views = self.tab_views.borrow();
            if let Some(view) = views.get(&active_id) {
                let wide = windows::core::HSTRING::from(html_content);
                unsafe {
                    view.webview.NavigateToString(PCWSTR(wide.as_ptr()))
                        .map_err(|e| NexoraError::Navigation(format!("NavigateToString failed: {}", e)))?;
                }
            }
        }
        Ok(())
    }

    pub fn can_go_back_tab(&self, tab_id: usize) -> bool {
        let views = self.tab_views.borrow();
        if let Some(view) = views.get(&tab_id) {
            unsafe {
                let mut can = BOOL(0);
                if view.webview.CanGoBack(&mut can).is_ok() {
                    return can.as_bool();
                }
            }
        }
        false
    }

    pub fn can_go_forward_tab(&self, tab_id: usize) -> bool {
        let views = self.tab_views.borrow();
        if let Some(view) = views.get(&tab_id) {
            unsafe {
                let mut can = BOOL(0);
                if view.webview.CanGoForward(&mut can).is_ok() {
                    return can.as_bool();
                }
            }
        }
        false
    }

    pub fn go_back_tab(&self, tab_id: usize) -> Result<bool> {
        let views = self.tab_views.borrow();
        if let Some(view) = views.get(&tab_id) {
            unsafe {
                let mut can = BOOL(0);
                let _ = view.webview.CanGoBack(&mut can);
                if can.as_bool() {
                    view.webview.GoBack()
                        .map_err(|e| NexoraError::Engine(format!("GoBack failed: {}", e)))?;
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    pub fn go_forward_tab(&self, tab_id: usize) -> Result<bool> {
        let views = self.tab_views.borrow();
        if let Some(view) = views.get(&tab_id) {
            unsafe {
                let mut can = BOOL(0);
                let _ = view.webview.CanGoForward(&mut can);
                if can.as_bool() {
                    view.webview.GoForward()
                        .map_err(|e| NexoraError::Engine(format!("GoForward failed: {}", e)))?;
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    pub fn go_back(&self) -> Result<()> {
        if let Some(active_id) = self.active_tab_id.get() {
            let _ = self.go_back_tab(active_id)?;
        }
        Ok(())
    }

    pub fn go_forward(&self) -> Result<()> {
        if let Some(active_id) = self.active_tab_id.get() {
            let _ = self.go_forward_tab(active_id)?;
        }
        Ok(())
    }

    pub fn reload_tab(&self, tab_id: usize) -> Result<()> {
        let views = self.tab_views.borrow();
        if let Some(view) = views.get(&tab_id) {
            if view.is_internal_page {
                let url = view.current_url.clone();
                drop(views);
                return self.navigate_tab(tab_id, &url);
            }
            unsafe {
                view.webview.Reload()
                    .map_err(|e| NexoraError::Engine(format!("Reload failed: {}", e)))?;
            }
        }
        Ok(())
    }

    pub fn reload(&self) -> Result<()> {
        let active_id = unsafe {
            let ptr = windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(
                self.hwnd,
                windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA,
            ) as *mut crate::browser::host_window::WindowContext;
            if !ptr.is_null() {
                (*ptr).tab_manager.borrow().active_tab_id().unwrap_or(1)
            } else {
                self.active_tab_id.get().unwrap_or(1)
            }
        };
        self.reload_tab(active_id)
    }

    pub fn stop(&self) -> Result<()> {
        if let Some(active_id) = self.active_tab_id.get() {
            let views = self.tab_views.borrow();
            if let Some(view) = views.get(&active_id) {
                unsafe {
                    view.webview.Stop()
                        .map_err(|e| NexoraError::Engine(format!("Stop failed: {}", e)))?;
                }
            }
        }
        Ok(())
    }

    pub fn get_source(&self) -> Result<String> {
        if let Some(active_id) = self.active_tab_id.get() {
            let views = self.tab_views.borrow();
            if let Some(view) = views.get(&active_id) {
                if view.is_internal_page {
                    return Ok(view.current_url.clone());
                }
                unsafe {
                    let mut uri = PWSTR::null();
                    view.webview.Source(&mut uri)
                        .map_err(|e| NexoraError::Engine(format!("Failed to get source URL: {}", e)))?;
                    return Ok(take_pwstr(uri));
                }
            }
        }
        Ok(String::new())
    }

    pub fn get_title(&self) -> Result<String> {
        if let Some(active_id) = self.active_tab_id.get() {
            let views = self.tab_views.borrow();
            if let Some(view) = views.get(&active_id) {
                unsafe {
                    let mut title = PWSTR::null();
                    view.webview.DocumentTitle(&mut title)
                        .map_err(|e| NexoraError::Engine(format!("Failed to get document title: {}", e)))?;
                    return Ok(take_pwstr(title));
                }
            }
        }
        Ok(String::new())
    }

    pub fn execute_script(&self, script: &str) -> Result<()> {
        if let Some(active_id) = self.active_tab_id.get() {
            return self.execute_script_tab(active_id, script);
        }
        Ok(())
    }

    pub fn execute_script_tab(&self, tab_id: usize, script: &str) -> Result<()> {
        let views = self.tab_views.borrow();
        if let Some(view) = views.get(&tab_id) {
            let wide = windows::core::HSTRING::from(script);
            unsafe {
                view.webview.ExecuteScript(PCWSTR(wide.as_ptr()), None)
                    .map_err(|e| NexoraError::Engine(format!("ExecuteScript failed: {}", e)))?;
            }
        }
        Ok(())
    }

    pub fn trigger_pip(&self) -> Result<()> {
        let script = crate::media::PipWindow::generate_pip_script();
        self.execute_script(script)
    }

    pub fn set_tab_muted(&self, tab_id: usize, muted: bool) {
        let views = self.tab_views.borrow();
        if let Some(view) = views.get(&tab_id) {
            unsafe {
                if let Ok(wv8) = view.webview.cast::<ICoreWebView2_8>() {
                    if wv8.SetIsMuted(BOOL::from(muted)).is_ok() {
                        return;
                    }
                }
            }
            let script = crate::media::mute_js_snippet(muted);
            let wide = windows::core::HSTRING::from(script.as_str());
            unsafe {
                let _ = view.webview.ExecuteScript(PCWSTR(wide.as_ptr()), None);
            }
        }
    }

    pub fn get_tab_muted(&self, tab_id: usize) -> bool {
        let views = self.tab_views.borrow();
        if let Some(view) = views.get(&tab_id) {
            unsafe {
                if let Ok(wv8) = view.webview.cast::<ICoreWebView2_8>() {
                    let mut is_muted = BOOL(0);
                    if wv8.IsMuted(&mut is_muted).is_ok() {
                        return is_muted.as_bool();
                    }
                }
            }
        }
        false
    }

    pub fn set_tab_zoom(&self, tab_id: usize, zoom: f64) -> Result<()> {
        let views = self.tab_views.borrow();
        if let Some(view) = views.get(&tab_id) {
            unsafe {
                view.controller.SetZoomFactor(zoom)
                    .map_err(|e| NexoraError::Engine(format!("SetZoomFactor failed: {}", e)))?;
            }
        }
        Ok(())
    }

    pub fn get_tab_zoom(&self, tab_id: usize) -> f64 {
        let views = self.tab_views.borrow();
        if let Some(view) = views.get(&tab_id) {
            unsafe {
                let mut zoom = 1.0;
                if view.controller.ZoomFactor(&mut zoom).is_ok() {
                    return zoom;
                }
            }
        }
        1.0
    }

    pub(crate) fn home_url(url:&str)->bool{
        matches!(url.trim_end_matches('/'),"nexora://home"|"nexora://newtab"|"nexora:"|"")
    }
    pub(crate) fn internal_for_window(url:&str,private:bool)->Option<String>{
        if private&&Self::home_url(url){Some(include_str!("../home/private.html").to_string())}else{Self::resolve_internal_page(url)}
    }
    /// Renders an internal `nexora://` URL statically without requiring a WebView2 instance
    /// (shared across WebView2, Ultralight, and Servo backends).
    pub fn resolve_internal_page(clean_url: &str) -> Option<String> {
        let clean = clean_url.trim_end_matches('/');
        if clean == "nexora://home" || clean == "nexora://newtab" || clean == "nexora:" || clean.is_empty() {
            let app_data_dir = crate::app::application::ApplicationPaths::resolve()
                .map(|p| p.app_data_dir)
                .unwrap_or_else(|_| std::env::temp_dir());
            let config = crate::app::config::NexoraConfig::load_or_default(&app_data_dir);
            let bookmarks = if let Ok(conn) = crate::storage::db::shared_db() {
                let bm_mgr = crate::storage::BookmarkManager::new(conn);
                bm_mgr.get_all().unwrap_or_default()
            } else {
                Vec::new()
            };
            Some(crate::home::HomeUi::render_html(&config, &bookmarks))
        } else if clean == "nexora://settings" {
            let app_data_dir = crate::app::application::ApplicationPaths::resolve()
                .map(|p| p.app_data_dir)
                .unwrap_or_else(|_| std::env::temp_dir());
            let config = crate::app::config::NexoraConfig::load_or_default(&app_data_dir);
            Some(crate::settings::SettingsUi::render_html(&config))
        } else if clean == "nexora://diagnostics" {
            let snapshot = crate::diagnostics::DiagnosticsSnapshot::capture(
                1,
                "Nexora Diagnostics",
                "nexora://diagnostics",
                0,
                1,
                Default::default(),
                false,
            );
            Some(crate::diagnostics::DiagnosticsUi::render_html(&snapshot))
        } else if clean == "nexora://bookmarks" {
            let bookmarks = if let Ok(conn) = crate::storage::db::shared_db() {
                let bm_mgr = crate::storage::BookmarkManager::new(conn);
                bm_mgr.get_all().unwrap_or_default()
            } else {
                Vec::new()
            };
            Some(crate::storage::BookmarksUi::render_html(&bookmarks))
        } else if clean == "nexora://history" {
            let history = if let Ok(conn) = crate::storage::db::shared_db() {
                let hist_mgr = crate::storage::HistoryManager::new(conn);
                hist_mgr.get_recent(200).unwrap_or_default()
            } else {
                Vec::new()
            };
            Some(crate::storage::HistoryUi::render_html(&history))
        } else if clean == "nexora://downloads" {
            let items = crate::downloads::DownloadManager::load_public().get_all();
            Some(crate::downloads::downloads_ui::DownloadsUi::history(&items)
                .replace("Files you download will appear here", "Only Standard mode supports download tracking"))
        } else {
            None
        }
    }

    fn render_internal_page(&self, clean_url: &str) -> String {
        let clean = clean_url.trim_end_matches('/');
        if clean == "nexora://downloads" {
            return crate::downloads::downloads_ui::DownloadsUi::render_html(&self.transfers.manager.get_all());
        }
        if clean == "nexora://diagnostics" {
            let (total_tabs, active_title, active_url, suspended_tabs, adblock_stats) = unsafe {
                let ptr = windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(
                    self.hwnd,
                    windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA,
                ) as *mut crate::browser::host_window::WindowContext;
                if !ptr.is_null() {
                    let tabs = (*ptr).tab_manager.borrow();
                    let total = tabs.tab_count();
                    let suspended = tabs.tabs().iter().filter(|t| t.is_suspended()).count();
                    let (title, url) = tabs.get_active_tab()
                        .map(|t| (t.title.clone(), t.url.clone()))
                        .unwrap_or(("Nexora Diagnostics".to_string(), "nexora://diagnostics".to_string()));
                    let stats = (*ptr).adblock_engine.get_stats();
                    (total, title, url, suspended, stats)
                } else {
                    (1, "Nexora Diagnostics".to_string(), "nexora://diagnostics".to_string(), 0, Default::default())
                }
            };
            let resident_views = self.tab_views.borrow().len();
            let mut snapshot = crate::diagnostics::DiagnosticsSnapshot::capture(
                total_tabs,
                &active_title,
                &active_url,
                suspended_tabs,
                resident_views,
                adblock_stats,
                false,
            );
            unsafe {
                let ptr = windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(self.hwnd,
                    windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA) as *mut crate::browser::host_window::WindowContext;
                if !ptr.is_null() {
                    snapshot.tab_rows = crate::diagnostics::DiagnosticsUi::tab_rows(
                        (*ptr).tab_manager.borrow().tabs(), |_| "WebView2".into());
                }
            }
            return crate::diagnostics::DiagnosticsUi::render_html(&snapshot);
        }

        Self::resolve_internal_page(clean).unwrap_or_else(|| {
            Self::render_error_page(clean, "ERR_INTERNAL_PAGE_NOT_FOUND")
        })
    }

    /// Renders a native Nexora error page for network/DNS failures,
    /// replacing Microsoft Edge's built-in error UI.
    pub fn render_error_page(failed_url: &str, error_code: &str) -> String {
        let clean_url = failed_url.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
        let raw=if error_code.is_empty(){"ERR_CONNECTION_FAILED"}else{error_code};
        let clean_code=raw.replace('&',"&amp;").replace('<',"&lt;").replace('>',"&gt;");
        let cause=error_cause(raw);
        let retry=if url::Url::parse(failed_url).is_ok_and(|u|matches!(u.scheme(),"https"|"http")&&u.username().is_empty()&&u.password().is_none()){
            format!(r#"<a class="btn btn-primary" href="{}">Try again</a>"#,clean_url.replace('"',"&quot;"))
        }else{String::new()};
        let shared_css = crate::ui::design_system::DesignTokens::shared_css(
            crate::ui::design_system::DesignTokens::current_is_dark(),
        );
        let offline_icon = crate::ui::icons::LucideIcon::WifiOff.to_svg(16, 1.5, "currentColor");


        format!(
            r#"<!DOCTYPE html>
<html lang="en">
<head>
    <meta charset="UTF-8">
    <meta name="viewport" content="width=device-width, initial-scale=1.0">
    <title>Unable to Connect - Nexora</title>
    <style>
        {shared_css}
        body {{
            min-height: 100vh;
            display: flex;
            align-items: center;
            justify-content: center;
            padding: 24px;
        }}
        .error-card {{
            background: var(--bg-surface);
            border: 1px solid var(--border);
            border-radius: var(--radius-lg);
            padding: 32px;
            max-width: 560px;
            width: 100%;
            display: flex;
            flex-direction: column;
            gap: 20px;
        }}
        .error-header {{
            display: flex;
            align-items: center;
            gap: 12px;
        }}
        .icon-wrap {{
            width: 40px;
            height: 40px;
            border-radius: var(--radius-md);
            background: var(--error-dim);
            border: 1px solid var(--border);
            display: flex;
            align-items: center;
            justify-content: center;
            color: var(--error);
            flex-shrink: 0;
        }}
        .title {{
            font-size: 20px;
            font-weight: 500;
            color: var(--text-primary);
            line-height: 1.2;
        }}
        .url-box {{
            background: var(--bg-base);
            border: 1px solid var(--border);
            border-radius: var(--radius-md);
            padding: 12px 16px;
            font-family: var(--font-mono);
            font-size: 13px;
            color: var(--text-secondary);
            word-break: break-all;
        }}
        .checklist {{
            display: flex;
            flex-direction: column;
            gap: 8px;
            font-size: 13px;
            color: var(--text-secondary);
            line-height: 1.5;
        }}
        .checklist-item {{
            display: flex;
            align-items: center;
            gap: 12px;
        }}
        .bullet {{
            width: 4px;
            height: 4px;
            border-radius: 2px;
            background: var(--text-muted);
            flex-shrink: 0;
        }}
        .actions {{
            display: flex;
            align-items: center;
            gap: 8px;
        }}
        .footer {{
            font-size: 12px;
            color: var(--text-muted);
            display: flex;
            justify-content: space-between;
            align-items: center;
            border-top: 1px solid var(--border-subtle);
            padding-top: 16px;
        }}
    </style>
</head>
<body>
    <div class="error-card">
        <div class="error-header">
            <div class="icon-wrap">{offline_icon}</div>
            <div>
                <div class="title">{cause}</div>
                <div class="badge num" style="margin-top: 6px; font-family: var(--font-mono);">{clean_code}</div>
            </div>
        </div>
        <div class="url-box">{clean_url}</div>
        <div class="checklist">
            <div class="checklist-item">
                <div class="bullet"></div>
                <div>Verify your Wi-Fi, Ethernet, or network connection</div>
            </div>
            <div class="checklist-item">
                <div class="bullet"></div>
                <div>Check the host address for typos or DNS resolution failures</div>
            </div>
            <div class="checklist-item">
                <div class="bullet"></div>
                <div>Open the address bar site panel for DNS diagnostics and filtering details.</div>
            </div>
        </div>
        <div class="actions">
            {retry}
            <button class="btn btn-ghost" onclick="window.location.href='nexora://home'">
                Nexora Home
            </button>
            <button class="btn btn-ghost" onclick="window.location.href='nexora://diagnostics'">
                Diagnostics
            </button>
        </div>
        <div class="footer">
            <span>Nexora Browser</span>
            <span class="num" style="font-family: var(--font-mono);">{clean_code}</span>
        </div>
    </div>
</body>
</html>"#
        )
    }

    fn is_player_popup(
        args: &ICoreWebView2NewWindowRequestedEventArgs,
        page_url: &str,
        destination: &str,
        recently_playing: bool,
    ) -> bool {
        // WebView2 supplies canonical absolute URLs for the page, frame and popup.
        fn authority(url: &str) -> Option<&str> {
            let (_, rest) = url.split_once("://")?;
            rest.split(['/', '?', '#']).next()?.rsplit('@').next()
        }

        let target = authority(destination);
        if target == authority(page_url) {
            return false;
        }
        // Watchtopia's embedded player opens rotating redirect URLs on pause and
        // resume, even with audio muted. Keep off-site popups out of playback.
        if matches!(authority(page_url), Some("watchtopia.tech" | "www.watchtopia.tech")) {
            let path = page_url.split('/').nth(3);
            if matches!(path, Some("tv" | "movie")) {
                return true;
            }
        }
        if !recently_playing {
            return false;
        }
        unsafe {
            let Ok(frame) = args.cast::<ICoreWebView2NewWindowRequestedEventArgs3>()
                .and_then(|a| a.OriginalSourceFrameInfo()) else { return false };
            let mut kind = COREWEBVIEW2_FRAME_KIND_UNKNOWN;
            let mut src = PWSTR::null();
            if frame.cast::<ICoreWebView2FrameInfo2>().and_then(|f| f.FrameKind(&mut kind)).is_err()
                || kind != COREWEBVIEW2_FRAME_KIND_IFRAME || frame.Source(&mut src).is_err()
            {
                return false;
            }
            let source = take_pwstr(src);
            authority(&source) != target && authority(&source) != authority(page_url)
        }
    }

    fn add_request_filters(webview: &ICoreWebView2, filters: impl Iterator<Item = String>) {
        for pattern in filters {
            let filter = windows::core::HSTRING::from(pattern.as_str());
            unsafe {
                if webview.AddWebResourceRequestedFilter(
                    PCWSTR(filter.as_ptr()), COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                ).is_err() {
                    log::warn!("Cannot install URI prefilter, using full request inspection");
                    let _ = webview.AddWebResourceRequestedFilter(
                        windows::core::w!("*"), COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
                    );
                    break;
                }
            }
        }
    }

    fn setup_tab_event_handlers(&self, tab_id: usize, controller: &ICoreWebView2Controller, webview: &ICoreWebView2, hwnd: HWND) -> Result<()> {
        let hwnd_parent = hwnd;

        // 1. NavigationStarting
        let latest_navigation = std::rc::Rc::new(Cell::new(0u64));
        let started = latest_navigation.clone();
        let starting_handler = NavigationStartingEventHandler::create(Box::new(move |_sender, args| {
            if let Some(args) = args {
                unsafe {
                    let mut navigation_id = 0;
                    args.NavigationId(&mut navigation_id)?;
                    started.set(navigation_id);
                    let ptr = windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(hwnd_parent,
                        windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA) as *mut crate::browser::host_window::WindowContext;
                    if !ptr.is_null() && (*ptr).https_only {
                        let mut uri=PWSTR::null();
                        args.Uri(&mut uri)?;
                        let address=take_pwstr(uri);
                        if address.get(..5).is_some_and(|s|s.eq_ignore_ascii_case("http:")){
                            args.SetCancel(true)?;
                            if let Ok(mut tabs)=(*ptr).tab_manager.try_borrow_mut(){
                                if let Some(t)=tabs.get_tab_mut(tab_id){t.page_issue=Some("HTTP blocked by HTTPS-only mode");}
                                tabs.set_loading(tab_id,false);
                            }
                            let _=windows::Win32::Graphics::Gdi::InvalidateRect(hwnd_parent,None,false);
                            return Ok(());
                        }
                    }
                    if !ptr.is_null() {
                        if let Some(t) = (*ptr).tab_manager.borrow_mut().get_tab_mut(tab_id) {
                            t.playback = None;
                            t.page_metrics = None;t.block_counts=[0;2];t.blocked_count=0;t.blocked_hosts.clear();
                            t.preview_excerpt = None;
                            t.edited_form = false;
                            t.media_active = false;
                            t.set_active_pip(false);
                        }
                    }
                    let mut uri = PWSTR::null();
                    if args.Uri(&mut uri).is_ok() {
                        let url_str = take_pwstr(uri);
                        // Strict Guard: Never overwrite omnibox or tab state with about:blank or data: URIs
                        if url_str.is_empty() || url_str == "about:blank" || url_str.starts_with("data:") {
                            return Ok(());
                        }
                        log::info!("[WebView2 Tab #{}] Navigation Starting: {}", tab_id, url_str);

                        let ptr = windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(
                            hwnd_parent,
                            windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA,
                        ) as *mut crate::browser::host_window::WindowContext;
                        if !ptr.is_null() {
                            let is_active = (*ptr).tab_manager.borrow().active_tab_id() == Some(tab_id);
                            let mut tabs = (*ptr).tab_manager.borrow_mut();
                            tabs.set_loading(tab_id, true);
                            drop(tabs);
                            if is_active {
                                (*ptr).start_loader_timer(hwnd_parent);
                            }
                            let _ = windows::Win32::Graphics::Gdi::InvalidateRect(hwnd_parent, None, false);
                        }
                    }
                }
            }
            Ok(())
        }));
        let mut starting_token = EventRegistrationToken::default();
        unsafe {
            let _ = webview.add_NavigationStarting(&starting_handler, &mut starting_token);
        }

        // 2. SourceChanged
        let source_handler = SourceChangedEventHandler::create(Box::new(move |sender, _args| {
            if let Some(sender) = sender {
                unsafe {
                    let mut uri = PWSTR::null();
                    if sender.Source(&mut uri).is_ok() {
                        let url_str = take_pwstr(uri);
                        // Strict Guard: Never overwrite omnibox or tab state with about:blank or data: URIs
                        if url_str.is_empty() || url_str == "about:blank" || url_str.starts_with("data:") {
                            return Ok(());
                        }
                        log::info!("[WebView2 Tab #{}] Source Changed: {}", tab_id, url_str);

                        let ptr = windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(
                            hwnd_parent,
                            windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA,
                        ) as *mut crate::browser::host_window::WindowContext;
                        if !ptr.is_null() {
                            let is_active = (*ptr).tab_manager.borrow().active_tab_id() == Some(tab_id);
                            let mut tabs = (*ptr).tab_manager.borrow_mut();
                            if let Some(tab) = tabs.get_tab_mut(tab_id) {
                                if url_str.starts_with("https://") || url_str.starts_with("http://") {
                                    tab.url = url_str.clone();
                                    tab.push_history(&url_str);
                                    if is_active {
                                        if let Some(ref chrome) = (*ptr).chrome {
                                            chrome.set_omnibox_text(&url_str);
                                        }
                                    }
                                }
                            }
                            drop(tabs);
                            let _ = windows::Win32::Graphics::Gdi::InvalidateRect(hwnd_parent, None, false);
                        }
                    }
                }
            }
            Ok(())
        }));
        let mut source_token = EventRegistrationToken::default();
        unsafe {
            let _ = webview.add_SourceChanged(&source_handler, &mut source_token);
        }

        // 3. DocumentTitleChanged
        let title_handler = DocumentTitleChangedEventHandler::create(Box::new(move |sender, _args| {
            if let Some(sender) = sender {
                unsafe {
                    let mut title = PWSTR::null();
                    if sender.DocumentTitle(&mut title).is_ok() {
                        let title_str = take_pwstr(title);
                        log::info!("[WebView2 Tab #{}] Document Title Changed: {}", tab_id, title_str);

                        // Guard: Do not overwrite titles with blank, about:blank, or data:
                        if title_str.trim().is_empty() || title_str == "about:blank" || title_str.starts_with("data:") {
                            return Ok(());
                        }

                        let ptr = windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(
                            hwnd_parent,
                            windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA,
                        ) as *mut crate::browser::host_window::WindowContext;
                        if !ptr.is_null() {
                            let is_active = (*ptr).tab_manager.borrow().active_tab_id() == Some(tab_id);
                            let mut tabs = (*ptr).tab_manager.borrow_mut();
                            if let Some(tab) = tabs.get_tab_mut(tab_id) {
                                tab.title = title_str.clone();
                            }
                            drop(tabs);

                            if is_active {
                                let full_title = format!("{} - Nexora", title_str);
                                let wide_title: Vec<u16> = full_title.encode_utf16().chain(std::iter::once(0)).collect();
                                let _ = windows::Win32::UI::WindowsAndMessaging::SetWindowTextW(
                                    hwnd_parent,
                                    windows::core::PCWSTR(wide_title.as_ptr()),
                                );
                            }
                            let _ = windows::Win32::Graphics::Gdi::InvalidateRect(hwnd_parent, None, false);
                        }
                    }
                }
            }
            Ok(())
        }));
        let mut title_token = EventRegistrationToken::default();
        unsafe {
                        if let (Ok(page),Ok(env))=(webview.cast::<ICoreWebView2_11>(),self.environment.cast::<ICoreWebView2Environment9>()){
                let extra=ContextMenuRequestedEventHandler::create(Box::new(move|_,args|{
                    let Some(args)=args else{return Ok(())};
                    let items=args.MenuItems()?;
                    for (label,action) in [("Nexora · Page actions",17usize),("Nexora · Search tabs",5usize)] {
                        let label=windows::core::HSTRING::from(label);
                        let item=env.CreateContextMenuItem(&label,None::<&windows::Win32::System::Com::IStream>,COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_COMMAND)?;
                        let handler=CustomItemSelectedEventHandler::create(Box::new(move|_,_|{
                            let _=windows::Win32::UI::WindowsAndMessaging::PostMessageW(hwnd,crate::browser::host_window::WM_TOOL_SHORTCUT,windows::Win32::Foundation::WPARAM(action),windows::Win32::Foundation::LPARAM(tab_id as isize));
                            Ok(())
                        }));
                        item.add_CustomItemSelected(&handler,&mut EventRegistrationToken::default())?;
                        items.InsertValueAtIndex(0,&item)?;
                    }
                    Ok(())
                }));
                let _=page.add_ContextMenuRequested(&extra,&mut EventRegistrationToken::default());
            }
            crate::ui::favicon::attach(webview,hwnd);
            let _ = webview.add_DocumentTitleChanged(&title_handler, &mut title_token);
        }

        // 4. NavigationCompleted
        let completed_handler = NavigationCompletedEventHandler::create(Box::new(move |sender, args| {
            if let Some(s) = sender {
                unsafe {
                    let mut uri = PWSTR::null();
                    if s.Source(&mut uri).is_ok() {
                        let url_str = take_pwstr(uri);
                        let mut title = PWSTR::null();
                        let title_str = if s.DocumentTitle(&mut title).is_ok() {
                            take_pwstr(title)
                        } else {
                            String::new()
                        };

                        // A late cancellation must not clear a newer load. Keep the
                        // native error document so Reload retries the actual request.
                        let mut is_success = BOOL(1);
                        if let Some(ref args) = args {
                            let mut navigation_id = 0;
                            args.NavigationId(&mut navigation_id)?;
                            if navigation_id != latest_navigation.get() {
                                return Ok(());
                            }
                            args.IsSuccess(&mut is_success)?;
                        }
                        let ptr = windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(
                            hwnd_parent, windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA,
                        ) as *mut crate::browser::host_window::WindowContext;
                        if !ptr.is_null() {
                            let mut tabs = (*ptr).tab_manager.borrow_mut();
                            tabs.set_loading(tab_id, false);
                            if let Some(tab) = tabs.get_tab_mut(tab_id) {
                                tab.page_issue = if is_success.as_bool() { None } else {
                                    let mut code = COREWEBVIEW2_WEB_ERROR_STATUS::default();
                                    if let Some(ref event) = args { let _ = event.WebErrorStatus(&mut code); }
                                    navigation_issue(code)
                                };
                                if is_success.as_bool(){tab.failed_loads=0}else if tab.page_issue.is_some(){tab.failed_loads=tab.failed_loads.saturating_add(1)}
                            }
                            let active = tabs.active_tab_id() == Some(tab_id);
                            drop(tabs);
                            if active {
                                (*ptr).stop_loader_timer(hwnd_parent);
                            }
                        }

                        // Guard: Never record or sync about:blank or data: URIs
                        if !url_str.is_empty() && url_str != "about:blank" && !url_str.starts_with("data:") {
                            if !ptr.is_null() {
                                let is_active = (*ptr).tab_manager.borrow().active_tab_id() == Some(tab_id);
                                let mut tabs = (*ptr).tab_manager.borrow_mut();
                                if let Some(tab) = tabs.get_tab_mut(tab_id) {
                                    if tab.is_muted {
                                        if s.cast::<ICoreWebView2_8>().and_then(|wv| wv.SetIsMuted(BOOL(1))).is_err() {
                                            let mute_js = crate::media::mute_js_snippet(true);
                                            let wide_mute = windows::core::HSTRING::from(mute_js.as_str());
                                            let _ = s.ExecuteScript(PCWSTR(wide_mute.as_ptr()), None);
                                        }
                                    }
                                    if let Some((sx, sy)) = tab.pending_restore_scroll.take() {
                                        let scroll_js = format!(
                                            "try {{ requestAnimationFrame(() => window.scrollTo({}, {})); }} catch(e) {{}}",
                                            sx, sy
                                        );
                                        let wide_scroll = windows::core::HSTRING::from(scroll_js.as_str());
                                        let _ = s.ExecuteScript(PCWSTR(wide_scroll.as_ptr()), None);
                                    }
                                    if url_str.starts_with("https://") || url_str.starts_with("http://") {
                                        tab.url = url_str.clone();
                                        tab.push_history(&url_str);
                                        if !title_str.trim().is_empty() && title_str != "about:blank" && !title_str.starts_with("data:") {
                                            tab.title = title_str.clone();
                                        }
                                        if is_active {
                                            if let Some(ref chrome) = (*ptr).chrome {
                                                chrome.set_omnibox_text(&url_str);
                                            }
                                        }
                                    }
                                }

                                if is_active {
                                    crate::browser::HostWindow::refresh_bookmark(hwnd_parent, &url_str);

                                    if let Some(ref mut chrome) = (*ptr).chrome {
                                        chrome.set_is_bookmarked(false);
                                    }
                                }

                                drop(tabs);
                                let _ = windows::Win32::Graphics::Gdi::InvalidateRect(hwnd_parent, None, false);

                            }

                            if is_success.as_bool() { crate::storage::ZoomManager::restore(ptr,tab_id,&url_str); }
                                                        if !ptr.is_null() && is_success.as_bool()
                                && (*ptr).tab_manager.borrow().get_tab(tab_id).is_some_and(|tab| !tab.is_private)
                                && (url_str.starts_with("https://") || url_str.starts_with("http://"))
                            {
                                crate::storage::db::enqueue_history_visit(&url_str, &title_str);
                            }

                        }
                    }
                }
            }
            Ok(())
        }));
        let mut completed_token = EventRegistrationToken::default();
        unsafe {
            let _ = webview.add_NavigationCompleted(&completed_handler, &mut completed_token);
        }

        // A player can call window.open from a trusted pause click, so
        // IsUserInitiated alone cannot distinguish it from a deliberate link.
        let last_audio_change = std::rc::Rc::new(Cell::new(None::<std::time::Instant>));
        let audio_change_for_popup = last_audio_change.clone();

        // 5. NewWindowRequested (Intercept target="_blank" and popups -> open as native Nexora tab)
        let new_window_handler = NewWindowRequestedEventHandler::create(Box::new(move |_sender, args| {
            if let Some(args) = args {
                unsafe {
                    let _ = args.SetHandled(true);
                    let mut uri = PWSTR::null();
                    if args.Uri(&mut uri).is_ok() {
                        let target_url = take_pwstr(uri);
                        let mut user_initiated = BOOL(0);
                        args.IsUserInitiated(&mut user_initiated)?;
                        if !user_initiated.as_bool() || !(target_url.starts_with("https://") || target_url.starts_with("http://")) {
                            return Ok(());
                        }
                        // Controller creation pumps messages. Finish this WebView2 callback
                        // first so a frame waiting for window.open can process input again.
                        use crate::browser::host_window::{WindowContext, WM_NEXORA_OPEN_LINK};
                        use windows::Win32::UI::WindowsAndMessaging::{GetWindowLongPtrW, PostMessageW, GWLP_USERDATA};
                        let ptr = GetWindowLongPtrW(hwnd_parent, GWLP_USERDATA) as *mut WindowContext;
                        if !ptr.is_null() {
                            let blocker = &(*ptr).adblock_engine;
                            if blocker.enabled {
                                let tabs = (*ptr).tab_manager.borrow();
                                let Some(tab) = tabs.get_tab(tab_id) else { return Ok(()) };
                                let recently_playing = tab.is_playing_audio || audio_change_for_popup.get()
                                    .is_some_and(|time| time.elapsed() < std::time::Duration::from_secs(3));
                                if blocker.should_block(&target_url).0
                                    || Self::is_player_popup(&args, &tab.url, &target_url, recently_playing)
                                {
                                    return Ok(());
                                }
                            }
                            (*ptr).pending_links.push_back((tab_id, target_url));
                            if PostMessageW(hwnd_parent, WM_NEXORA_OPEN_LINK, WPARAM(0), LPARAM(0)).is_err() {
                                (*ptr).pending_links.pop_back();
                            }
                        }
                    }
                }
            }
            Ok(())
        }));
        let mut new_window_token = EventRegistrationToken::default();
        unsafe {
            let _ = webview.add_NewWindowRequested(&new_window_handler, &mut new_window_token);
        }

        // 6. ProcessFailed (Crash Recovery Hook)
        let crash_controller = std::sync::Arc::new(std::sync::Mutex::new(crate::engine::CrashRecoveryController::default()));
        let process_failed_handler = ProcessFailedEventHandler::create(Box::new(move |sender, args| {
            if let Some(args) = args {
                unsafe {
                    let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
                    args.ProcessFailedKind(&mut kind)?;
                    // A GPU or subframe incident must not reload the whole page.
                    let renderer_exit = kind == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED;
                    if !renderer_exit && kind != COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED {
                        return Ok(());
                    }

                    let ptr = windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(
                        hwnd_parent,
                        windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA,
                    ) as *mut crate::browser::host_window::WindowContext;
                    if !ptr.is_null() {
                        let mut tabs = (*ptr).tab_manager.borrow_mut();
                        tabs.set_loading(tab_id, false);
                        let is_active = tabs.active_tab_id() == Some(tab_id);
                        drop(tabs);
                        if is_active {
                            (*ptr).stop_loader_timer(hwnd_parent);
                        }
                    }

                    let retry = renderer_exit && crash_controller.lock().is_ok_and(|mut ctrl| {
                        matches!(ctrl.handle_failure("current tab", "Renderer exited"),
                            crate::engine::CrashRecoveryAction::SilentReload(_))
                    });
                    if retry && sender.as_ref().is_some_and(|s| s.Reload().is_ok()) { return Ok(()); }
                    if !ptr.is_null() {
                        let mut tabs = (*ptr).tab_manager.borrow_mut();
                        if let Some(tab) = tabs.get_tab_mut(tab_id) {
                            tab.page_issue = Some(crate::tabs::tab::RENDERER_STOPPED);
                            tab.title = "Page stopped · Ctrl+R to retry".into();
                        }
                        drop(tabs);
                        let _ = windows::Win32::Graphics::Gdi::InvalidateRect(hwnd_parent, None, false);
                    }
                }
            }
            Ok(())
        }));
        let mut failed_token = EventRegistrationToken::default();
        unsafe {
            let _ = webview.add_ProcessFailed(&process_failed_handler, &mut failed_token);
        }

        // 7. ContainsFullScreenElementChanged
        let ctl_for_fs = controller.clone();
        let fs_handler = ContainsFullScreenElementChangedEventHandler::create(Box::new(move |sender, _args| {
            if let Some(sender) = sender {
                unsafe {
                    let mut is_fs = BOOL(0);
                    if sender.ContainsFullScreenElement(&mut is_fs).is_ok() {
                        let entering_fs = is_fs.as_bool();
                        log::info!("[Media Engine Tab #{}] HTML5 Fullscreen changed: {}", tab_id, entering_fs);
                        let ptr = windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(
                            hwnd_parent,
                            windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA,
                        ) as *mut crate::browser::host_window::WindowContext;
                        if !ptr.is_null() {
                            if entering_fs {
                                if let Some(ref chrome) = (*ptr).chrome {
                                    chrome.set_omnibox_visible(false);
                                }
                                let (_, _, w, h) = (*ptr).fullscreen.enter_fullscreen(hwnd_parent);
                                (*ptr).layout = crate::ui::layout::BrowserLayout::new(w, h);
                                if let Some(ref chrome) = (*ptr).chrome {
                                    chrome.set_omnibox_visible(false);
                                }
                                let rect = RECT { left: 0, top: 0, right: w, bottom: h };
                                let _ = ctl_for_fs.SetBounds(rect);
                                let _ = ctl_for_fs.NotifyParentWindowPositionChanged();
                                if let Some(ref webview) = (*ptr).webview {
                                    let _ = webview.set_bounds(0, 0, w, h);
                                    webview.notify_parent_position_changed();
                                }
                            } else {
                                let (_, _, w, h) = (*ptr).fullscreen.exit_fullscreen(hwnd_parent);
                                (*ptr).layout = crate::ui::layout::BrowserLayout::new(w, h);
                                if let Some(ref chrome) = (*ptr).chrome {
                                    chrome.set_omnibox_visible(true);
                                    let tab_count = (*ptr).tab_manager.borrow().tab_count();
                                    chrome.layout_controls(&(*ptr).layout, tab_count);
                                }
                                let (wx, wy, ww, wh) = (*ptr).layout.webview_rect();
                                let rect = RECT { left: wx, top: wy, right: wx + ww, bottom: wy + wh };
                                let _ = ctl_for_fs.SetBounds(rect);
                                let _ = ctl_for_fs.NotifyParentWindowPositionChanged();
                                if let Some(ref webview) = (*ptr).webview {
                                    let _ = webview.set_bounds(wx, wy, ww, wh);
                                    webview.notify_parent_position_changed();
                                }
                            }
                            let _ = windows::Win32::Graphics::Gdi::InvalidateRect(hwnd_parent, None, false);
                        }
                    }
                }
            }
            Ok(())
        }));
        let mut fs_token = EventRegistrationToken::default();
        unsafe {
            let _ = webview.add_ContainsFullScreenElementChanged(&fs_handler, &mut fs_token);
        }

        // 8. IsDocumentPlayingAudioChanged
        if let Ok(wv8) = webview.cast::<ICoreWebView2_8>() {
            let audio_handler = IsDocumentPlayingAudioChangedEventHandler::create(Box::new(move |sender, _args| {
                if let Some(sender) = sender {
                    unsafe {
                        if let Ok(wv8_sender) = sender.cast::<ICoreWebView2_8>() {
                            let mut is_audio = BOOL(0);
                            if wv8_sender.IsDocumentPlayingAudio(&mut is_audio).is_ok() {
                                let playing_bool = is_audio.as_bool();
                                last_audio_change.set(Some(std::time::Instant::now()));
                                log::info!("[WebView2 Tab #{}] Audio playing state changed: {}", tab_id, playing_bool);

                                let ptr = windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(
                                    hwnd_parent,
                                    windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA,
                                ) as *mut crate::browser::host_window::WindowContext;
                                if !ptr.is_null() {
                                    let mut tabs = (*ptr).tab_manager.borrow_mut();
                                    tabs.set_audio_playing(tab_id, playing_bool);
                                    drop(tabs);
                                    if playing_bool {crate::browser::HostWindow::focus_audio(ptr,tab_id);}

                                    let _ = windows::Win32::Graphics::Gdi::InvalidateRect(hwnd_parent, None, false);
                                }
                            }
                        }
                    }
                }
                Ok(())
            }));
            let mut audio_token = EventRegistrationToken::default();
            unsafe {
                let _ = wv8.add_IsDocumentPlayingAudioChanged(&audio_handler, &mut audio_token);
            }
        }

        // 9. PermissionRequested
        let perm_handler = PermissionRequestedEventHandler::create(Box::new(move |_sender, args| {
            if let Some(args) = args {
                unsafe {
                    let mut uri = PWSTR::null();
                    let mut kind = COREWEBVIEW2_PERMISSION_KIND::default();
                    if args.Uri(&mut uri).is_ok() && args.PermissionKind(&mut kind).is_ok() {
                        let origin = take_pwstr(uri);
                        let maybe_pk = match kind {
                            COREWEBVIEW2_PERMISSION_KIND_CAMERA => Some(crate::privacy::PermissionKind::Camera),
                            COREWEBVIEW2_PERMISSION_KIND_MICROPHONE => Some(crate::privacy::PermissionKind::Microphone),
                            COREWEBVIEW2_PERMISSION_KIND_GEOLOCATION => Some(crate::privacy::PermissionKind::Geolocation),
                            COREWEBVIEW2_PERMISSION_KIND_NOTIFICATIONS => Some(crate::privacy::PermissionKind::Notifications),
                            COREWEBVIEW2_PERMISSION_KIND_CLIPBOARD_READ => Some(crate::privacy::PermissionKind::ClipboardRead),
                            COREWEBVIEW2_PERMISSION_KIND_AUTOPLAY => Some(crate::privacy::PermissionKind::Autoplay),
                            _ => None,
                        };

                        if let Some(perm_type) = maybe_pk {
                            let default_state = match perm_type {
                                crate::privacy::PermissionKind::Autoplay => crate::privacy::PermissionState::Allow,
                                crate::privacy::PermissionKind::Notifications => crate::privacy::PermissionState::Block,
                                _ => crate::privacy::PermissionState::Prompt,
                            };

                            let ctx = windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(hwnd_parent,
                                windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA) as *mut crate::browser::host_window::WindowContext;
                            let private = ctx.is_null() || (*ctx).tab_manager.try_borrow().ok()
                                .is_none_or(|tabs| tabs.get_tab(tab_id).is_none_or(|tab|tab.is_private));
                            let state = if private { default_state } else if let Ok(conn) = crate::storage::db::shared_db() {
                                let mgr = crate::privacy::PermissionsManager::new(conn);
                                mgr.get_permission(&origin, perm_type).unwrap_or(default_state)
                            } else {
                                default_state
                            };

                            match state {
                                crate::privacy::permissions::PermissionState::Allow => {
                                    let _ = args.SetState(COREWEBVIEW2_PERMISSION_STATE_ALLOW);
                                }
                                crate::privacy::permissions::PermissionState::Block => {
                                    let _ = args.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY);
                                }
                                crate::privacy::permissions::PermissionState::Prompt => {
                                    let _ = args.SetState(COREWEBVIEW2_PERMISSION_STATE_DEFAULT);
                                }
                            }
                        }
                    }
                }
            }
            Ok(())
        }));
        let mut perm_token = EventRegistrationToken::default();
        unsafe {
            let _ = webview.add_PermissionRequested(&perm_handler, &mut perm_token);
        }

        // 10. WebResourceRequested (High-Speed Ad & Tracker Blocker linked to live WindowContext)
        let env_for_adblock = self.environment.clone();
        let adblock_hwnd = self.hwnd;
        // Reuse the window's compiled rules. A detached controller has no requests to filter.
        let fallback_adblock = unsafe {
            let ptr = windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(
                adblock_hwnd, windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA,
            ) as *mut crate::browser::host_window::WindowContext;
            if ptr.is_null() {
                std::sync::Arc::new(crate::privacy::AdBlockEngine::default())
            } else {
                (*ptr).adblock_engine.clone()
            }
        };
        let filters = fallback_adblock.request_filters();
        let adblock_handler = WebResourceRequestedEventHandler::create(Box::new(move |_sender, args| {
            if let Some(args) = args {
                unsafe {
                    if let Ok(req) = args.Request() {
                        let mut uri = PWSTR::null();
                        if req.Uri(&mut uri).is_ok() {
                            let url_str = take_pwstr(uri);

                            // Preserve site-provided referrers and leave stream requests alone.
                            if ["https://www.youtube.com/embed/", "https://youtube.com/embed/",
                                "https://www.youtube-nocookie.com/embed/", "https://youtube-nocookie.com/embed/"]
                                .iter().any(|prefix| url_str.starts_with(prefix)) {
                                if let Ok(headers) = req.Headers() {
                                    let ref_key = windows::core::HSTRING::from("Referer");
                                    let ref_val = windows::core::HSTRING::from("https://www.youtube.com/");
                                    let mut present = BOOL(0);
                                    if headers.Contains(PCWSTR(ref_key.as_ptr()), &mut present).is_ok() && !present.as_bool() {
                                        let _ = headers.SetHeader(PCWSTR(ref_key.as_ptr()), PCWSTR(ref_val.as_ptr()));
                                    }
                                }
                            }

                            let ptr = if !adblock_hwnd.0.is_null() {
                                windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(
                                    adblock_hwnd,
                                    windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA,
                                ) as *mut crate::browser::host_window::WindowContext
                            } else {
                                std::ptr::null_mut()
                            };
                            let adblock = if !ptr.is_null() {
                                (*ptr).adblock_engine.clone()
                            } else {
                                fallback_adblock.clone()
                            };

                            if !ptr.is_null()&&(!(*ptr).filter_exceptions.is_empty()||!(*ptr).temporary_allow.is_empty()){
                                if let Ok(tabs)=(*ptr).tab_manager.try_borrow(){
                                    if let Some(t)=tabs.get_tab(tab_id).filter(|t|!t.is_private){
                                        if crate::browser::host_window::tools::filter_origin(&t.url).is_some_and(|key|(*ptr).filter_exceptions.contains(&key)||(*ptr).temporary_allow.contains(&key)){return Ok(())}
                                    }
                                }
                            }
                            let (should_block, category) = adblock.should_block_mode(&url_str,!ptr.is_null() && (*ptr).extended_rules);
                            if should_block {
                                if !ptr.is_null(){if let Ok(mut tabs)=(*ptr).tab_manager.try_borrow_mut(){
                                    if let Some(t)=tabs.get_tab_mut(tab_id){if !t.is_private{
                                        crate::diagnostics::stats::block();
                                        if let (Some(cat),Ok(u))=(category,url::Url::parse(&url_str)){
                                            if let Some(host)=u.host_str(){
                                                if let Some(index)=match cat.as_str(){"Ad"=>Some(0),"Tracker"=>Some(1),_=>None}{t.block_counts[index]=t.block_counts[index].saturating_add(1);}
                                                let row=format!("{} · {}",cat.as_str(),host.chars().take(48).collect::<String>());
                                                t.blocked_hosts.retain(|v|v!=&row);
                                                if t.blocked_hosts.len()>=10{t.blocked_hosts.remove(0);}
                                                t.blocked_hosts.push(row);
                                            }
                                        }
                                    }t.blocked_count=t.blocked_count.saturating_add(1);}
                                }}
                                let reason = windows::core::HSTRING::from("Blocked by Nexora AdBlock");
                                let headers = windows::core::HSTRING::from("Content-Type: text/plain\r\n");
                                if let Ok(resp) = env_for_adblock.CreateWebResourceResponse(
                                    None,
                                    403,
                                    PCWSTR(reason.as_ptr()),
                                    PCWSTR(headers.as_ptr()),
                                ) {
                                    let _ = args.SetResponse(&resp);
                                }
                            }
                        }
                    }
                }
            }
            Ok(())
        }));
        let mut adblock_token = EventRegistrationToken::default();
        unsafe {
            Self::add_request_filters(webview, filters.into_iter().chain([
                "*youtube.com/embed/*".to_owned(), "*youtube-nocookie.com/embed/*".to_owned(),
            ]));
            let _ = webview.add_WebResourceRequested(&adblock_handler, &mut adblock_token);
        }

        // 11. WebMessageReceived (IPC for internal pages)
        let web_message_handler = WebMessageReceivedEventHandler::create(Box::new(move |sender, args| {
            if let Some(args) = args {
                unsafe {
                    let mut message = PWSTR::null();
                    let got_str = args.TryGetWebMessageAsString(&mut message).is_ok();
                    let msg_str = if got_str && !message.0.is_null() {
                        take_pwstr(message)
                    } else {
                        let mut json_str = PWSTR::null();
                        if args.WebMessageAsJson(&mut json_str).is_ok() && !json_str.0.is_null() {
                            take_pwstr(json_str)
                        } else {
                            String::new()
                        }
                    };

                    if !msg_str.is_empty() {
                        // Ordinary pages can report media state but cannot operate browser settings.
                        let mut source = PWSTR::null();
                        args.Source(&mut source)?;
                        let source = take_pwstr(source);
                        if source != "about:blank" && !source.starts_with("data:text/html") {
                            let data = serde_json::from_str::<serde_json::Value>(&msg_str).unwrap_or_default();
                            if !matches!(data["action"].as_str(),Some("page_metrics"|"page_excerpt"|"form_edited"|"media_active"|"playback"|"pip_state"|"dismiss_update")) {
                                return Ok(());
                            }
                        }
                        Self::handle_ipc_message(hwnd_parent, tab_id, sender.as_ref(), &msg_str);
                    }
                }
            }
            Ok(())
        }));
        let mut msg_token = EventRegistrationToken::default();
        unsafe {
            let _ = webview.add_WebMessageReceived(&web_message_handler, &mut msg_token);
        }

        Ok(())
    }

    pub fn handle_ipc_message(hwnd: HWND, tab_id: usize, sender: Option<&ICoreWebView2>, msg_str: &str) {
        #[derive(serde::Deserialize)]
        struct IpcPayload {
            action: String,
            url: Option<String>,
            title: Option<String>,
            id: Option<i64>,
            key: Option<String>,
            value: Option<serde_json::Value>,
            command: Option<String>,
            download_url: Option<String>,
            version: Option<String>,
        }

        if msg_str.len()>1_048_576{return}
        let parsed: std::result::Result<IpcPayload, _> = serde_json::from_str(msg_str);
        if let Ok(payload)=&parsed{
            if matches!(payload.action.as_str(),"settings_status"|"save_setting"|"compact_wal"|"clear_cache"|"reset_defaults"|"restart_browser"|"save_custom_adblock_rules"|"relaunch_update"|"download_update"|"check_for_updates"|"update_status"){
                unsafe{
                    use windows::Win32::UI::WindowsAndMessaging::{GetWindowLongPtrW,GWLP_USERDATA};
                    let ptr=GetWindowLongPtrW(hwnd,GWLP_USERDATA) as *mut crate::browser::host_window::WindowContext;
                    if ptr.is_null() || (*ptr).private_window{return}
                    let allowed=(*ptr).tab_manager.try_borrow().ok().is_some_and(|tabs|
                        tabs.get_tab(tab_id).is_some_and(|t|!t.is_private && t.url.trim_end_matches('/')=="nexora://settings"));
                    if !allowed{return}
                    if let Some(crate::engine::BrowserEngine::WebView2(engine))=(*ptr).webview.as_deref(){
                        let Some(s)=sender else{return};
                        if !engine.tab_views.try_borrow().ok().is_some_and(|views|views.get(&tab_id).is_some_and(|v|v.is_internal_page && v.current_url.trim_end_matches('/')=="nexora://settings" && &v.webview==s)){return}
                    }
                }
            }
        }
        match parsed {
            Ok(payload) => match payload.action.as_str() {
                "private_address" => unsafe {
                    use windows::Win32::UI::WindowsAndMessaging::*;
                    use crate::browser::host_window::{private_window,WindowContext,WM_TOOL_SHORTCUT};
                    if private_window::is_private(hwnd){
                        let p=GetWindowLongPtrW(hwnd,GWLP_USERDATA) as *mut WindowContext;
                        if !p.is_null() && (*p).tab_manager.borrow().get_active_tab().is_some_and(|t|t.id==tab_id&&Self::home_url(&t.url)){
                            let _=PostMessageW(hwnd,WM_TOOL_SHORTCUT,windows::Win32::Foundation::WPARAM(2),windows::Win32::Foundation::LPARAM(0));
                        }
                    }
                },
                "diagnostic_rows" => unsafe {
                    let ptr = windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(hwnd,
                        windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA) as *mut crate::browser::host_window::WindowContext;
                    if ptr.is_null() { return; }
                    let Some(engine) = (*ptr).webview.as_ref() else {return};
                    let tabs = (*ptr).tab_manager.borrow();
                    if !tabs.get_tab(tab_id).is_some_and(|t|t.url.trim_end_matches('/')=="nexora://diagnostics") {return}
                    let rows = crate::diagnostics::DiagnosticsUi::tab_rows(tabs.tabs(), |id| {
                        use crate::engine::{BrowserEngine, servo_backend::ServoTabHealth};
                        let servo = match engine.as_ref() {
                            BrowserEngine::WebView2(_) => return "WebView2".into(),
                            BrowserEngine::Ultralight(ul) if !ul.is_media_tab(id) => return "Ultralight".into(),
                            BrowserEngine::Ultralight(ul) => ul.media.get(),
                            BrowserEngine::Servo(sv) => Some(sv),
                        };
                        let Some(sv) = servo else { return "Servo unavailable".into() };
                        let state = match sv.tab_health(id) {
                            Some(ServoTabHealth::Healthy) => "Servo",
                            Some(ServoTabHealth::Failed { .. }) => "Servo failed to start · Reload to retry",
                            Some(ServoTabHealth::Crashed { .. }) => "Servo exited · Reload to retry",
                            Some(ServoTabHealth::Stalled { .. }) => "Servo control stalled · Check playback before reloading",
                            None => "Servo · No live view",
                        };
                        if let Some(pid) = sv.tab_pid(id) {
                            if let Some(mib) = crate::performance::memory::renderer_private_mib(pid) {
                                return format!("{state} · PID {pid} · {mib} MiB private commit");
                            }
                        }
                        state.into()
                    });
                    drop(tabs);
                    let script = format!("var list=document.getElementById('tab-activity'); if(list)list.innerHTML={}",serde_json::to_string(&rows).unwrap());
                    let _ = engine.execute_script_tab(tab_id,&script);
                },
                "download_action" => unsafe {
                    let ptr = windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(hwnd,
                        windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA) as *mut crate::browser::host_window::WindowContext;
                    if ptr.is_null() { return; }
                    let Some(s) = sender else { return };
                    let Some(crate::engine::BrowserEngine::WebView2(engine)) = (*ptr).webview.as_deref() else { return };
                    let allowed = engine.tab_views.borrow().get(&tab_id).is_some_and(|v|
                        v.is_internal_page && v.current_url == "nexora://downloads" && &v.webview == s);
                    if !allowed { return; }
                    let transfers = &engine.transfers;
                    let cmd = payload.command.as_deref().unwrap_or("");
                    if cmd=="folder" {
                        if let Some(item)=transfers.manager.get_all().into_iter().find(|i|Some(i.id as i64)==payload.id && i.state==crate::downloads::DownloadState::Completed){
                            if let Some(dir)=item.file_path.parent().filter(|p|matches!(p.components().next(),Some(std::path::Component::Prefix(prefix)) if matches!(prefix.kind(),std::path::Prefix::Disk(_)))&&p.is_absolute()&&p.is_dir()){
                                let _=std::process::Command::new("explorer.exe").arg(dir).spawn();
                            }
                        }
                    } else if cmd == "clear" { transfers.manager.clear_completed(); }
                    else if cmd != "refresh" { transfers.action(payload.id.unwrap_or(0) as u64,cmd); }
                    let rows = crate::downloads::downloads_ui::DownloadsUi::rows(&transfers.manager.get_all());
                    let (slots,rate)=transfers.policy();let script = format!("window.updateTransfers?.({},{slots},{rate})",serde_json::to_string(&rows).unwrap());
                    let js = windows::core::HSTRING::from(script.as_str());
                    let _ = s.ExecuteScript(PCWSTR(js.as_ptr()),None);
                },
                "page_metrics" => unsafe {
                    use windows::Win32::UI::WindowsAndMessaging::{GetWindowLongPtrW,GWLP_USERDATA};
                    let ptr=GetWindowLongPtrW(hwnd,GWLP_USERDATA) as *mut crate::browser::host_window::WindowContext;
                    if !ptr.is_null() {
                        if let Ok(mut tabs)=(*ptr).tab_manager.try_borrow_mut(){
                            if let Some(tab)=tabs.get_tab_mut(tab_id){
                                tab.page_metrics=payload.value.as_ref().and_then(|v|Some((v[0].as_u64()?,v[1].as_u64()?,v[2].as_u64()?)));
                            }
                        }
                    }
                },
                "page_excerpt" => unsafe {
                    use windows::Win32::UI::WindowsAndMessaging::{GetWindowLongPtrW,GWLP_USERDATA};
                    let ptr = GetWindowLongPtrW(hwnd,GWLP_USERDATA) as *mut crate::browser::host_window::WindowContext;
                    if !ptr.is_null() && !(*ptr).private_window {
                        if let Ok(mut tabs) = (*ptr).tab_manager.try_borrow_mut() {
                            if let Some(tab) = tabs.get_tab_mut(tab_id).filter(|t| !t.is_private && !t.is_active() && !t.edited_form) {
                                tab.preview_excerpt = payload.value.as_ref().and_then(|v|v.as_str())
                                    .map(|s|s.chars().filter(|c| !c.is_control()).take(180).collect());
                            }
                        }
                    }
                },
                "form_edited" | "media_active" => unsafe {
                    let mut started=false;
                    let ptr = windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(hwnd,
                        windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA) as *mut crate::browser::host_window::WindowContext;
                    if !ptr.is_null() {
                        if let Some(tab) = (*ptr).tab_manager.borrow_mut().get_tab_mut(tab_id) {
                            let active = payload.value.and_then(|v| v.as_bool()).unwrap_or(false);
                            if payload.action == "form_edited" { tab.edited_form = active; }
                            else {
                                // Give replacement sources and short buffering gaps a grace period.
                                if tab.media_active && !active { tab.touch(); }
                                started=active && !tab.media_active;
                                tab.media_active = active;
                            }
                        }
                    }
                    if started {crate::browser::HostWindow::focus_audio(ptr,tab_id);}
                },
                "playback" => unsafe {
                    let ptr = windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(hwnd,
                        windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA) as *mut crate::browser::host_window::WindowContext;
                    if !ptr.is_null() {
                        if let Some(tab) = (*ptr).tab_manager.borrow_mut().get_tab_mut(tab_id) {
                            tab.playback = payload.value.and_then(|v|serde_json::from_value(v).ok());
                        }
                    }
                },
                "pip_state" => unsafe {
                    let ptr = windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(hwnd,
                        windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA) as *mut crate::browser::host_window::WindowContext;
                    if !ptr.is_null() {
                        (*ptr).tab_manager.borrow_mut().set_tab_pip(tab_id,payload.value.and_then(|v|v.as_bool()).unwrap_or(false));
                    }
                },
                "navigate" => {
                    if let Some(url) = payload.url {
                        log::info!("[IPC Action Tab #{}] Navigating to '{}'", tab_id, url);
                        let ptr = unsafe {
                            windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(
                                hwnd,
                                windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA,
                            ) as *mut crate::browser::host_window::WindowContext
                        };
                        if !ptr.is_null() {
                            unsafe {
                                let is_active = (*ptr).tab_manager.borrow().active_tab_id() == Some(tab_id);
                                if is_active {
                                    if let Some(ref chrome) = (*ptr).chrome {
                                        chrome.set_omnibox_text(&url);
                                    }
                                }
                                let mut tabs = (*ptr).tab_manager.borrow_mut();
                                if let Some(tab) = tabs.get_tab_mut(tab_id) {
                                    tab.url = url.clone();
                                    tab.push_history(&url);
                                }
                                drop(tabs);
                                let _ = windows::Win32::Graphics::Gdi::InvalidateRect(hwnd, None, false);

                                if let Some(ref webview) = (*ptr).webview {
                                    let _ = webview.navigate_tab(tab_id, &url);
                                    return;
                                }
                            }
                        }

                        if let Some(s) = sender {
                            unsafe {
                                let wide = windows::core::HSTRING::from(url.as_str());
                                let _ = s.Navigate(PCWSTR(wide.as_ptr()));
                            }
                        }
                    }
                }
                "move_links"|"rename_folder"|"empty_folder"|"delete_bookmark"|"create_folder"|"edit_bookmark"|"add_bookmark" => unsafe{
                    use windows::Win32::UI::WindowsAndMessaging::*;
                    let p=GetWindowLongPtrW(hwnd,GWLP_USERDATA) as *mut crate::browser::host_window::WindowContext;
                    if p.is_null(){return}
                    let Some(engine)=(*p).webview.clone()else{return};
                    let Some((page,private))=(*p).tab_manager.borrow().get_tab(tab_id).map(|t|(t.url.clone(),t.is_private))else{return};
                    if page.trim_end_matches('/')!="nexora://bookmarks"{return}
                    if private{let _=engine.execute_script_tab(tab_id,"showToast('Manage bookmarks in a regular tab')");return}
                    let ok=crate::storage::db::shared_db().is_ok_and(|db|{
                        use crate::storage::SqliteValue::*;
                        let manager=crate::storage::BookmarkManager::new(db.clone());
                        let title=payload.title.unwrap_or_default();
                        let url=payload.url.unwrap_or_default();
                        let id=payload.id.unwrap_or_default();
                        if payload.action=="empty_folder"{
                            return db.execute_with_params("DELETE FROM bookmarks WHERE id=? AND is_folder=1 AND NOT EXISTS(SELECT 1 FROM bookmarks WHERE parent_id=?)",&[Integer(id),Integer(id)]).is_ok_and(|n|n==1)
                        }
                        if payload.action=="rename_folder"{
                            return !title.trim().is_empty()&&title.len()<=100&&db.execute_with_params("UPDATE bookmarks SET title=? WHERE id=? AND is_folder=1",&[Text(title),Integer(id)]).is_ok_and(|n|n==1)
                        }
                        if payload.action=="move_links"{
                            let Some(ids)=payload.value.as_ref().and_then(|v|v.as_array()).filter(|v|!v.is_empty()&&v.len()<=500)else{return false};
                            let Some(keys)=ids.iter().map(|v|v.as_i64().filter(|n|*n>0)).collect::<Option<Vec<_>>>()else{return false};
                            if id!=0&&!manager.get_all().is_ok_and(|list|list.iter().any(|x|x.id==id&&x.is_folder)){return false}
                            let placeholders=vec!["?";keys.len()].join(",");
                            let mut params=vec![if id==0{Null}else{Integer(id)}];params.extend(keys.into_iter().map(Integer));
                            return db.execute_with_params(&format!("UPDATE bookmarks SET parent_id=? WHERE is_folder=0 AND id IN ({placeholders})"),&params).is_ok()
                        }
                        if payload.action=="delete_bookmark"{
                            return db.execute_with_params("DELETE FROM bookmarks WHERE id=? AND is_folder=0",&[Integer(id)]).is_ok()
                        }
                        if title.trim().is_empty()||title.len()>4096{return false}
                        if payload.action=="create_folder"{return manager.add_folder(&title,None).is_ok()}
                        if !crate::app::application::valid_launch_url(&url)||url::Url::parse(&url).is_err(){return false}
                        let parent=(id>0).then_some(id);
                        if id>0&&!manager.get_all().is_ok_and(|rows|rows.iter().any(|b|b.is_folder&&b.id==id)){return false}
                        if payload.action=="edit_bookmark"{
                            let Some(key)=payload.value.and_then(|v|v.as_i64())else{return false};
                            db.execute_with_params("UPDATE bookmarks SET parent_id=?,title=?,url=? WHERE is_folder=0 AND id=?",&[parent.map(Integer).unwrap_or(Null),Text(title),Text(url),Integer(key)]).is_ok()
                        }else{manager.add_bookmark(&title,&url,parent).is_ok()}
                    });
                    if ok{(*p).refresh_bar(hwnd);let _=engine.navigate_tab(tab_id,"nexora://bookmarks");}
                    else{let _=engine.execute_script_tab(tab_id,"showToast('Unable to update. Check the website and try again.')");}
                },
                "restore_history" => unsafe{
                    use windows::Win32::UI::WindowsAndMessaging::*;
                    let p=GetWindowLongPtrW(hwnd,GWLP_USERDATA)as *mut crate::browser::host_window::WindowContext;
                    if p.is_null()||(*p).private_window||!(*p).tab_manager.borrow().get_active_tab().is_some_and(|t|t.id==tab_id&&!t.is_private&&t.url.trim_end_matches('/')=="nexora://history"){return}
                    let Some(ids)=payload.value.as_ref().and_then(|v|v.as_array()).filter(|a|!a.is_empty()&&a.len()<=12)else{return};
                    let Ok(db)=crate::storage::db::shared_db()else{return};
                    let Ok(entries)=crate::storage::HistoryManager::new(db).get_recent(10000)else{return};
                    for entry in entries.into_iter().filter(|e|ids.iter().any(|i|i.as_i64()==Some(e.id))&&crate::app::application::valid_launch_url(&e.url)).rev(){
                        if GetWindowLongPtrW(hwnd,GWLP_USERDATA)!=p as isize{break}
                        crate::browser::HostWindow::open_tab_at(hwnd,p,false,entry.url);
                    }
                }
                "delete_history_entry" => {
                    if let Some(id) = payload.id {
                        log::info!("[IPC Action] Deleting history entry #{}", id);
                        if let Ok(conn) = crate::storage::db::shared_db() {
                            let hist_mgr = crate::storage::HistoryManager::new(conn);
                            let _ = hist_mgr.delete_entry(id);
                        }
                    }
                }
                "clear_history" => {
                    let result = crate::storage::db::clear_history();
                    if let Err(err) = &result { log::error!("Clear history failed: {err}"); }
                    unsafe {
                        if result.is_ok() { crate::browser::host_window::tools::clear_recent(hwnd); }
                        let ptr = windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(hwnd,
                            windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA) as *mut crate::browser::host_window::WindowContext;
                        if !ptr.is_null() {
                            if let Some(engine) = &(*ptr).webview {
                                let _ = engine.execute_script_tab(tab_id,if result.is_ok() {
                                    "showToast('Browsing history cleared')"
                                } else { "showToast('Could not clear history. Please retry.')" });
                            }
                        }
                    }
                }
                "session_statistics"|"welcome" => unsafe{
                    use windows::Win32::UI::WindowsAndMessaging::*;
                    let p=GetWindowLongPtrW(hwnd,GWLP_USERDATA) as *mut crate::browser::host_window::WindowContext;
                    if p.is_null(){return}
                    let Some(e)=&(*p).webview else{return};
                    let setup=payload.action=="welcome";
                    if !(*p).tab_manager.borrow().get_tab(tab_id).is_some_and(|t|!t.is_private&&if setup{matches!(t.url.trim_end_matches('/'),"nexora://home"|"nexora://newtab")}else{t.url.trim_end_matches('/')=="nexora://settings"}){return}
                    if setup{
                        let Ok(paths)=crate::app::application::ApplicationPaths::resolve()else{return};
                        let mut cfg=crate::app::config::NexoraConfig::load_or_default(&paths.app_data_dir);
                        if !cfg.setup_pending{return}
                        if let Some(v)=payload.value{
                            cfg.theme=match v["theme"].as_str(){Some("Dark")=>crate::app::config::ThemeMode::Dark,Some("Light")=>crate::app::config::ThemeMode::Light,_=>crate::app::config::ThemeMode::System};
                            if let Ok(mode)=serde_json::from_value(v["engine"].clone()){cfg.streaming_engine_mode=mode}
                            cfg.tracker_protection_enabled=v["tracking"].as_bool().unwrap_or(true);
                            cfg.local_statistics=v["stats"].as_bool().unwrap_or(false);
                        }
                        cfg.setup_pending=false;
                        if cfg.save(&paths.app_data_dir).is_ok(){
                            crate::diagnostics::stats::enable(cfg.local_statistics);
                            let _=e.execute_script_tab(tab_id,"document.getElementById('welcome').remove()");
                        }else{let _=e.execute_script_tab(tab_id,"alert('Setup could not be saved. Retry or close this tab.')");}
                    }else{
                        if payload.command.as_deref()==Some("clear"){crate::diagnostics::stats::clear()}
                        let report=serde_json::to_string(&crate::diagnostics::stats::report()).unwrap();
                        let _=e.execute_script_tab(tab_id,&format!("document.getElementById('counts').textContent={report}"));
                    }
                },
                "home_layout" => unsafe {
                    use windows::Win32::UI::WindowsAndMessaging::*;
                    let p=GetWindowLongPtrW(hwnd,GWLP_USERDATA) as *mut crate::browser::host_window::WindowContext;
                    if p.is_null() || !(*p).tab_manager.borrow().get_tab(tab_id).is_some_and(|t| !t.is_private && matches!(t.url.trim_end_matches('/'),"nexora://home"|"nexora://newtab")) {return}
                    if let Some(layout)=payload.value.filter(|v|v.is_object() && v.to_string().len()<=32768){
                        if let Ok(paths)=crate::app::application::ApplicationPaths::resolve(){
                            let mut cfg=crate::app::config::NexoraConfig::load_or_default(&paths.app_data_dir);
                            cfg.home_layout=layout;
                            let _=cfg.save(&paths.app_data_dir);
                        }
                    }
                },
                "local_search" => unsafe {
                    use windows::Win32::UI::WindowsAndMessaging::*;
                    let p=GetWindowLongPtrW(hwnd,GWLP_USERDATA) as *mut crate::browser::host_window::WindowContext;
                    if !p.is_null()&&(*p).tab_manager.borrow().active_tab_id()==Some(tab_id){
                        if let Some(c)=&(*p).chrome{
                            let _=windows::Win32::UI::Input::KeyboardAndMouse::SetFocus(c.hwnd_omnibox);
                            c.set_omnibox_text("");
                        }
                    }
                },
                "settings_status" => Self::settings_result(hwnd,tab_id,"",true),
                "save_setting" => {
                    if let (Some(key), Some(val)) = (payload.key, payload.value) {
                        let ok = Self::apply_and_save_setting(hwnd, &key, &val);
                        Self::settings_result(hwnd,tab_id,&key,ok);
                    }
                }
                "compact_wal" => {
                    log::info!("[IPC Action] Compacting SQLite database WAL...");
                    if let Ok(conn) = crate::storage::db::shared_db() {
                        let _ = conn.execute("PRAGMA wal_checkpoint(TRUNCATE);");
                    }
                }
                "clear_cache" => {
                    if let Some(s) = sender {
                        let page = s.clone();
                        let done = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |result, _| {
                            unsafe {
                                let status = if result.is_ok() { windows::core::w!("window.cacheResult?.(true)") }
                                    else { windows::core::w!("window.cacheResult?.(false)") };
                                let _ = page.ExecuteScript(status, None);
                            }
                            Ok(())
                        }));
                        unsafe {
                            if s.CallDevToolsProtocolMethod(windows::core::w!("Network.clearBrowserCache"),
                                windows::core::w!("{}"), &done).is_err() {
                                let _ = s.ExecuteScript(windows::core::w!("window.cacheResult?.(false)"), None);
                            }
                        }
                    }
                }
                "reset_defaults" => {
                    log::info!("[IPC Action] Resetting configuration to defaults...");
                    if let Ok(paths) = crate::app::application::ApplicationPaths::resolve() {
                        let default_cfg = crate::app::config::NexoraConfig::default();
                        if default_cfg.save(&paths.app_data_dir).is_err(){ Self::settings_result(hwnd,tab_id,"reset_defaults",false);return; }
                        let ptr = unsafe {
                            windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(
                                hwnd,
                                windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA,
                            ) as *mut crate::browser::host_window::WindowContext
                        };
                        if !ptr.is_null() {
                            unsafe {
                                (*ptr).homepage = default_cfg.homepage.clone();
                                (*ptr).default_search_engine = default_cfg.default_search_engine.clone();
                                (*ptr).suspension_engine.enabled = default_cfg.smart_suspension;
                                (*ptr).suspension_engine.base_timeout_minutes = default_cfg.suspension_timeout_minutes;
                                (*ptr).memory_governor.config = default_cfg.memory_governor.clone();
                                (*ptr).profile = default_cfg.profile;
                                (*ptr).layout.orientation = crate::ui::layout::TabOrientation::Horizontal;
                                (*ptr).adblock_engine = std::sync::Arc::new(crate::privacy::AdBlockEngine::new(
                                    default_cfg.ad_block_enabled,
                                    default_cfg.tracker_protection_enabled,
                                ));
                                let default_theme = Self::palette_from_config_theme(default_cfg.theme);
                                Self::settings_result(hwnd,tab_id,"reset_defaults",true);
                                (*ptr).apply_theme(hwnd, default_theme);
                                (*ptr).relayout(hwnd, true);
                            }
                        }
                    }
                }
                "restart_browser" => {
                    log::info!("[IPC Action] Restarting browser on user request...");
                    if let Ok(exe_path) = std::env::current_exe() {
                        let mut command=std::process::Command::new(exe_path);
                        let args:Vec<_>=std::env::args().skip(1).take(2).collect();
                        if crate::app::application::container().is_some(){
                            command.args(args.iter().take(1));
                            if let Some(mode)=args.get(1).filter(|v|matches!(v.as_str(),"standard"|"ultralight"|"servo")){command.arg(mode);}
                        }else if crate::app::application::site_mode().is_some(){
                            command.args(args.iter().take(1));
                        }
                        if command.arg("--restart").spawn().is_err(){return}
                    }else{return
                    }
                    unsafe {
                        let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                            hwnd,
                            windows::Win32::UI::WindowsAndMessaging::WM_CLOSE,
                            windows::Win32::Foundation::WPARAM(0),
                            windows::Win32::Foundation::LPARAM(0),
                        );
                    }
                }
                "save_custom_adblock_rules" => {
                    let rules_str = payload.value.as_ref().and_then(|v| v.as_str()).unwrap_or("");
                    log::info!("[IPC Action] Saving {} bytes of custom AdBlock rules...", rules_str.len());

                    let ptr = unsafe {
                        windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(
                            hwnd,
                            windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA,
                        ) as *mut crate::browser::host_window::WindowContext
                    };
                    if !ptr.is_null() {
                        unsafe {
                            if !(*ptr).tab_manager.borrow().get_tab(tab_id).is_some_and(|t|!t.is_private&&t.url.trim_end_matches('/')=="nexora://settings"){return}
                            let ok=rules_str.len()<=1048576&&crate::app::application::ApplicationPaths::resolve().is_ok_and(|paths|{
                                let temp=paths.app_data_dir.join(format!("rules-{}.tmp",std::process::id()));
                                std::fs::write(&temp,rules_str).and_then(|_|std::fs::rename(temp,paths.app_data_dir.join("custom_rules.txt"))).is_ok()
                            });
                            if !ok{
                                if let Some(e)=&(*ptr).webview{let _=e.execute_script_tab(tab_id,"showToast('Update failed. Previous rules retained.')");}
                                return
                            }
                            let previous = (*ptr).adblock_engine.request_filters();
                            let (doms, pths) = (*ptr).adblock_engine.reload_custom_rules(rules_str);
                            let filters = (*ptr).adblock_engine.request_filters();
                            if let Some(crate::engine::BrowserEngine::WebView2(engine)) = (*ptr).webview.as_deref() {
                                for view in engine.tab_views.borrow().values() {
                                    Self::add_request_filters(&view.webview, filters.difference(&previous).cloned());
                                }
                            }
                            if let Some(e)=&(*ptr).webview{let _=e.execute_script_tab(tab_id,&format!("showToast('Saved {doms} domain and {pths} path rules. Filtering requires Standard.')"));}
                            log::info!("[IPC Action] Reloaded custom adblock rules into host: {} domains, {} paths", doms, pths);
                        }
                    }
                }
                "command_palette_action" => {
                    let cmd_str = payload
                        .command
                        .as_deref()
                        .or_else(|| payload.value.as_ref().and_then(|v| v.as_str()));
                    if let Some(cmd) = cmd_str {
                        log::info!("[IPC Action] Command palette triggered: {}", cmd);
                        let ptr = unsafe {
                            windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(
                                hwnd,
                                windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA,
                            ) as *mut crate::browser::host_window::WindowContext
                        };
                        match cmd {
                            "toggle_theme" => {
                                if !ptr.is_null() {
                                    unsafe {
                                        let is_dark = (*ptr).theme.is_dark;
                                        let next_mode = if is_dark {
                                            crate::app::config::ThemeMode::Light
                                        } else {
                                            crate::app::config::ThemeMode::Dark
                                        };
                                        if let Ok(paths) = crate::app::application::ApplicationPaths::resolve() {
                                            let mut cfg = crate::app::config::NexoraConfig::load_or_default(&paths.app_data_dir);
                                            cfg.theme = next_mode;
                                            let _ = cfg.save(&paths.app_data_dir);
                                        }
                                        let new_theme = Self::palette_from_config_theme(next_mode);
                                        (*ptr).apply_theme(hwnd, new_theme);
                                        if let Some(active_url) = (*ptr).tab_manager.borrow().get_active_tab().map(|t| t.url.clone()) {
                                            if active_url.starts_with("nexora://") {
                                                if let Some(ref webview) = (*ptr).webview {
                                                    let _ = webview.navigate(&active_url);
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            "toggle_vertical_tabs" => {
                                if !ptr.is_null() {
                                    unsafe {
                                        let next_vertical = !matches!(
                                            (*ptr).layout.orientation,
                                            crate::ui::layout::TabOrientation::Vertical { .. }
                                        );
                                        let collapsed = crate::app::application::ApplicationPaths::resolve()
                                            .map(|paths| {
                                                let mut cfg = crate::app::config::NexoraConfig::load_or_default(&paths.app_data_dir);
                                                cfg.vertical_tabs = next_vertical;
                                                let _ = cfg.save(&paths.app_data_dir);
                                                cfg.vertical_tabs_collapsed
                                            })
                                            .unwrap_or(false);
                                        (*ptr).layout.orientation = if next_vertical {
                                            crate::ui::layout::TabOrientation::Vertical { collapsed }
                                        } else {
                                            crate::ui::layout::TabOrientation::Horizontal
                                        };
                                        (*ptr).relayout(hwnd, true);
                                    }
                                }
                            }
                            "suspend_inactive_tabs" | "suspend_tabs" => {
                                if !ptr.is_null() {
                                    unsafe {
                                        let mut tabs = (*ptr).tab_manager.borrow_mut();
                                        let active_id = tabs.active_tab_id();
                                        let mut suspended_ids = Vec::new();
                                        for t in tabs.tabs_mut() {
                                            t.preserve_background_work = (*ptr).webview.as_ref().is_none_or(|engine|engine.protects_background_work(t.id));
                                            if Some(t.id) != active_id && !t.is_suspended() && t.can_be_suspended() && t.suspend() {
                                                suspended_ids.push(t.id);
                                            }
                                        }
                                        drop(tabs);
                                        if let Some(ref webview) = (*ptr).webview {
                                            for tid in suspended_ids {
                                                webview.suspend_tab_view(tid);
                                            }
                                        }
                                        let _ = windows::Win32::Graphics::Gdi::InvalidateRect(hwnd, None, false);
                                    }
                                }
                            }
                            "trim_working_set" => {
                                let _ = crate::performance::memory::trim_working_set();
                            }
                            "new_tab" => if !ptr.is_null(){crate::browser::host_window::HostWindow::action_open_tab(hwnd,ptr,false);},
                            "open_settings" => {
                                if let Some(s) = sender {
                                    let wide = windows::core::HSTRING::from("nexora://settings");
                                    unsafe { let _ = s.Navigate(windows::core::PCWSTR(wide.as_ptr())); }
                                } else if !ptr.is_null() {
                                    unsafe { if let Some(ref wv) = (*ptr).webview { let _ = wv.navigate("nexora://settings"); } }
                                }
                            }
                            "open_bookmarks" => {
                                if let Some(s) = sender {
                                    let wide = windows::core::HSTRING::from("nexora://bookmarks");
                                    unsafe { let _ = s.Navigate(windows::core::PCWSTR(wide.as_ptr())); }
                                } else if !ptr.is_null() {
                                    unsafe { if let Some(ref wv) = (*ptr).webview { let _ = wv.navigate("nexora://bookmarks"); } }
                                }
                            }
                            "open_history" => {
                                if let Some(s) = sender {
                                    let wide = windows::core::HSTRING::from("nexora://history");
                                    unsafe { let _ = s.Navigate(windows::core::PCWSTR(wide.as_ptr())); }
                                } else if !ptr.is_null() {
                                    unsafe { if let Some(ref wv) = (*ptr).webview { let _ = wv.navigate("nexora://history"); } }
                                }
                            }
                            "open_downloads" => {
                                if let Some(s) = sender {
                                    let wide = windows::core::HSTRING::from("nexora://downloads");
                                    unsafe { let _ = s.Navigate(windows::core::PCWSTR(wide.as_ptr())); }
                                } else if !ptr.is_null() {
                                    unsafe { if let Some(ref wv) = (*ptr).webview { let _ = wv.navigate("nexora://downloads"); } }
                                }
                            }
                            _ => {}
                        }
                    }
                }
                "check_for_updates"|"relaunch_update"|"download_update"|"update_status" => unsafe {
                    use windows::Win32::UI::WindowsAndMessaging::{GetWindowLongPtrW,GWLP_USERDATA};
                    let ptr=GetWindowLongPtrW(hwnd,GWLP_USERDATA) as *mut crate::browser::host_window::WindowContext;
                    if ptr.is_null(){return}
                    if matches!(payload.action.as_str(),"download_update"|"relaunch_update") && (*ptr).tab_manager.borrow().active_tab_id()!=Some(tab_id){return}
                    let svc=&(*ptr).update_service;
                    svc.request(&payload.action,payload.version.as_deref());
                    if let Some(engine)=&(*ptr).webview{
                        let _=engine.execute_script_tab(tab_id,&format!("window.updateResult?.({})",svc.snapshot()));
                    }
                }
                other => {
                    log::warn!("[WebView2 IPC] Unhandled action: {}", other);
                }
            },
            Err(e) => {
                log::error!("[WebView2 IPC] Failed to parse message JSON: {} (raw: {})", e, msg_str);
            }
        }
    }

    fn palette_from_config_theme(mode: crate::app::config::ThemeMode) -> crate::ui::theme::ThemePalette {
        let ui_mode = match mode {
            crate::app::config::ThemeMode::System => crate::ui::theme::ThemeMode::System,
            crate::app::config::ThemeMode::Dark => crate::ui::theme::ThemeMode::Dark,
            crate::app::config::ThemeMode::Light => crate::ui::theme::ThemeMode::Light,
        };
        crate::ui::theme::ThemePalette::from_mode(ui_mode)
    }

    fn settings_result(hwnd: HWND, tab_id: usize, key: &str, saved: bool) {
        unsafe {
            let ptr = windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(hwnd,
                windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA) as *mut crate::browser::host_window::WindowContext;
            if ptr.is_null() {return;}
            let Some(engine) = &(*ptr).webview else {return};
            if !(*ptr).tab_manager.borrow().get_tab(tab_id).is_some_and(|t|t.url.starts_with("nexora://settings")){return;}
            let Ok(paths) = crate::app::application::ApplicationPaths::resolve() else {return};
            let config = crate::app::config::NexoraConfig::load_or_default(&paths.app_data_dir);
            let running = (*ptr).streaming_engine_mode.display_name();
            let configured = config.streaming_engine_mode.display_name();
            let policy = (*ptr).profile;
            let suspension = &(*ptr).suspension_engine;
            let monitor = crate::performance::pressure::MemoryPressureMonitor::new();
            let pressure = monitor.current_pressure_level().unwrap_or(crate::performance::pressure::MemoryPressureLevel::Normal);
            let minutes = monitor.calculate_adaptive_timeout(suspension.base_timeout_minutes,pressure);
            let state = serde_json::json!({
                "key":key,"saved":saved,"running":running,"configured":configured,
                "restart":running!=configured,"profile":format!("{policy:?}"),
                "minutes":minutes,"enabled":suspension.enabled,"pressure":format!("{pressure:?}")
            });
            if let Err(err)=engine.execute_script_tab(tab_id,&format!("if (window.settingResult) window.settingResult({state});")) { log::warn!("Settings reply unavailable: {err}"); }
        }
    }

    fn apply_and_save_setting(hwnd: HWND, key: &str, val: &serde_json::Value) -> bool {
        log::info!("[Settings IPC] Applying setting '{}' = {:?}", key, val);
        let paths = match crate::app::application::ApplicationPaths::resolve() {
            Ok(p) => p,
            Err(e) => {
                log::error!("[Settings IPC] Could not resolve paths: {}", e);
                return false;
            }
        };

        let mut config = crate::app::config::NexoraConfig::load_or_default(&paths.app_data_dir);

        match key {
            "adaptive_cache"=>config.adaptive_cache=val.as_bool().unwrap_or(false),
            "homepage" => {
                if let Some(s) = val.as_str() {
                    config.homepage = s.to_string();
                }
            }
            "default_search_engine" => {
                if let Some(s) = val.as_str() {
                    config.default_search_engine = s.to_string();
                }
            }
            "theme" => {
                if let Some(s) = val.as_str() {
                    config.theme = match s {
                        "light" => crate::app::config::ThemeMode::Light,
                        "system" => crate::app::config::ThemeMode::System,
                        _ => crate::app::config::ThemeMode::Dark,
                    };
                }
            }
            "hardware_acceleration" => {
                if let Some(b) = val.as_bool() {
                    config.hardware_acceleration = b;
                }
            }
            "smart_suspension" => {
                if let Some(b) = val.as_bool() {
                    config.smart_suspension = b;
                }
            }
            "suspension_timeout_minutes" => {
                if let Some(n) = val.as_u64() {
                    config.suspension_timeout_minutes = (n as u32).clamp(1, 120);
                }
            }
            "local_statistics"=>config.local_statistics=val.as_bool().unwrap_or(false),
            "ad_block_enabled" => {
                if let Some(b) = val.as_bool() {
                    config.ad_block_enabled = b;
                }
            }
            "tracker_protection_enabled" => {
                if let Some(b) = val.as_bool() {
                    config.tracker_protection_enabled = b;
                }
            }
            "disk_cache_limit_mb" => {
                if let Some(n) = val.as_u64() {
                    config.disk_cache_limit_mb = (n as u32).clamp(32, 4096);
                }
            }
            "media_cache_limit_mb" => {
                if let Some(n) = val.as_u64() {
                    config.media_cache_limit_mb = (n as u32).clamp(16, 2048);
                }
            }
            "streaming_engine_mode" => {
                if let Ok(mode) = serde_json::from_value::<crate::app::config::StreamingEngineMode>(val.clone()) {
                    config.streaming_engine_mode = mode;
                } else if let Some(s) = val.as_str() {
                    config.streaming_engine_mode = match s {
                        "ultralight" | "ultra" => crate::app::config::StreamingEngineMode::Ultralight,
                        "servo" => crate::app::config::StreamingEngineMode::Servo,
                        _ => crate::app::config::StreamingEngineMode::Standard,
                    };
                }
            }
            "vertical_tabs" => {
                if let Some(b) = val.as_bool() {
                    config.vertical_tabs = b;
                }
            }
            "angle_backend" => {
                if let Some(s) = val.as_str() {
                    config.angle_backend = match s {
                        "d3d11" => crate::app::config::AngleBackend::D3D11,
                        "d3d11on12" => crate::app::config::AngleBackend::D3D11on12,
                        "d3d9" => crate::app::config::AngleBackend::D3D9,
                        "vulkan" => crate::app::config::AngleBackend::Vulkan,
                        "warp" => crate::app::config::AngleBackend::Warp,
                        _ => crate::app::config::AngleBackend::Default,
                    };
                }
            }
            "raster_threads" => {
                if let Some(n) = val.as_u64() {
                    config.raster_threads = (n as u32).clamp(0, 16);
                }
            }
            "memory_governor_enabled" => {
                if let Some(b) = val.as_bool() {
                    config.memory_governor.enabled = b;
                }
            }
            "pressure_threshold_percent" => {
                if let Some(n) = val.as_u64() {
                    config.memory_governor.pressure_threshold_percent = (n as u32).clamp(5, 50);
                }
            }
            "auto_trim_working_set" => {
                if let Some(b) = val.as_bool() {
                    config.memory_governor.auto_trim_working_set = b;
                }
            }
            unknown => {
                log::warn!("[Settings IPC] Unrecognized configuration key: {}", unknown);
                return false;
            }
        }

        if let Err(e) = config.save(&paths.app_data_dir) {
            log::error!("[Settings IPC] Failed to save config for key '{}': {}", key, e);
            return false;
        } else {
            log::info!("[Settings IPC] Successfully persisted '{}' = {:?} to config.json", key, val);
        }

        if key=="local_statistics"{crate::diagnostics::stats::enable(config.local_statistics);}
        // Dynamically update live WindowContext
        let ptr = unsafe {
            windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(
                hwnd,
                windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA,
            ) as *mut crate::browser::host_window::WindowContext
        };
        if !ptr.is_null() {
            unsafe {
                match key {
                    "homepage" => {
                        (*ptr).homepage = config.homepage.clone();
                    }
                    "default_search_engine" => {
                        (*ptr).default_search_engine = config.default_search_engine.clone();
                    }
                    "theme" => {
                        let new_theme = Self::palette_from_config_theme(config.theme);
                        (*ptr).apply_theme(hwnd, new_theme);
                        if let Some(active_url) = (*ptr).tab_manager.borrow().get_active_tab().map(|t| t.url.clone()) {
                            if active_url.starts_with("nexora://") {
                                if let Some(ref webview) = (*ptr).webview {
                                    let _ = webview.navigate(&active_url);
                                }
                            }
                        }
                    }
                    "vertical_tabs" => {
                        (*ptr).layout.orientation = if config.vertical_tabs {
                            crate::ui::layout::TabOrientation::Vertical {
                                collapsed: config.vertical_tabs_collapsed,
                            }
                        } else {
                            crate::ui::layout::TabOrientation::Horizontal
                        };
                        (*ptr).relayout(hwnd, true);
                    }
                    "smart_suspension" => {
                        (*ptr).suspension_engine.enabled = config.smart_suspension;
                    }
                    "suspension_timeout_minutes" => {
                        (*ptr).suspension_engine.base_timeout_minutes = (*ptr).profile.policy(config.suspension_timeout_minutes).0;
                    }
                    "memory_governor_enabled" => {
                        (*ptr).memory_governor.config.enabled = config.memory_governor.enabled;
                    }
                    "pressure_threshold_percent" => {
                        (*ptr).memory_governor.config.pressure_threshold_percent = config.memory_governor.pressure_threshold_percent;
                    }
                    "auto_trim_working_set" => {
                        (*ptr).memory_governor.config.auto_trim_working_set = config.memory_governor.auto_trim_working_set;
                    }
                    "ad_block_enabled" | "tracker_protection_enabled" => {
                        let eng = crate::privacy::AdBlockEngine::new(
                            config.ad_block_enabled,
                            config.tracker_protection_enabled,
                        );
                        if let Ok(rules_txt) = std::fs::read_to_string(paths.app_data_dir.join("custom_rules.txt")) {
                            let _ = eng.reload_custom_rules(&rules_txt);
                        }
                        (*ptr).adblock_engine = std::sync::Arc::new(eng);
                    }
                    // Changing the default leaves the running engine unchanged until restart.
                    _ => {}
                }
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browser::HostWindow;

    #[test]
    #[ignore = "requires the Windows desktop and WebView2 runtime"]
    fn restored_tab_hover_and_navigation() {
        use crate::app::config::StreamingEngineMode::Standard;
        use crate::engine::BrowserEngine;
        use crate::performance::baseline::{pump_messages_for, BenchmarkFixtureServer};
        use crate::ui::{layout::TOP_CHROME_HEIGHT, theme::ThemePalette};
        use std::time::{Duration, Instant};
        use windows::Win32::Foundation::{LPARAM, WPARAM};
        use windows::Win32::Graphics::Gdi::{GetDC, GetPixel, GetUpdateRect, ReleaseDC, UpdateWindow};
        use windows::Win32::UI::WindowsAndMessaging::{DestroyWindow, SendMessageW, WM_MOUSEMOVE};

        let fixture = BenchmarkFixtureServer::start().unwrap();
        let root = format!("{}/", fixture.base_url);
        let tabs = std::rc::Rc::new(RefCell::new(crate::tabs::TabManager::new()));
        let first = tabs.borrow_mut().create_tab("nexora://home", None);
        let id = tabs.borrow_mut().create_tab(&root, None);
        let window = HostWindow::new(
            "Nexora restore test", 960, 640, ThemePalette::dark(),
            &root, "Google", tabs.clone(), true, 10, Standard,
        ).unwrap();
        window.init_chrome().unwrap();
        let hwnd = window.hwnd();
        let paths = crate::app::application::ApplicationPaths::resolve().unwrap();
        let bounds = RECT { left: 0, top: TOP_CHROME_HEIGHT, right: 960, bottom: 640 };
        let engine = std::rc::Rc::new(BrowserEngine::new_for_tab(
            Standard, hwnd, &paths.engine_data_dir, id, &root, bounds,
        ).unwrap());
        window.set_webview(engine.clone());
        window.show();
        assert!(!engine.has_tab_view(first) && engine.has_tab_view(id));
        let BrowserEngine::WebView2(view) = engine.as_ref() else { unreachable!() };
        let wait_for = |url: &str| {
            let deadline = Instant::now() + Duration::from_secs(25);
            loop {
                pump_messages_for(Duration::from_millis(25));
                let source = view.get_source().unwrap();
                let title = view.get_title().unwrap();
                let state = tabs.borrow();
                let tab = state.get_tab(id).unwrap();
                if !tab.is_loading && tab.url == url && source == url && !title.is_empty() {
                    break;
                }
                assert!(Instant::now() < deadline, "Expected {url}, got {source}, {title}, {}", tab.url);
            }
        };
        wait_for(&root);
        // Load uncached resources while a video is playing. Count UI-thread
        // interceptions independently of network timing and machine speed.
        let ctx = unsafe { windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(
            hwnd, windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA,
        ) as *mut crate::browser::host_window::WindowContext };
        let blocker = unsafe { (*ctx).adblock_engine.clone() };
        let wv = view.tab_views.borrow()[&id].webview.clone();
        let measure = |label: &str| {
            blocker.reset_stats();
            view.execute_script(&format!("window.runLabel = '{label}'")).unwrap();
            view.execute_script(r#"(async () => {
                document.title = 'starting video';
                document.querySelector('video')?.remove();
                const clip = document.createElement('video');
                clip.muted = clip.loop = true;
                clip.src = '/clip.webm';
                document.body.prepend(clip);
                await clip.play();
                const before = clip.getVideoPlaybackQuality();
                document.title = 'fetching';
                const start = performance.now();
                await Promise.all(Array.from({length: 100}, (_, i) =>
                    fetch('/asset/' + i).then(r => r.text())));
                const elapsed = Math.round(performance.now() - start);
                const status = await fetch('/AdS/banner/test').then(r => r.status, () => 'blocked');
                const after = clip.getVideoPlaybackQuality();
                const frames = after.totalVideoFrames - before.totalVideoFrames;
                const dropped = after.droppedVideoFrames - before.droppedVideoFrames;
                document.title = window.runLabel + ' ' + elapsed + 'ms frames=' + frames +
                    ' dropped=' + dropped + ' ' + status;
            })().catch(e => document.title = 'error ' + String(e));
            "#).unwrap();
            let deadline = Instant::now() + Duration::from_secs(25);
            loop {
                pump_messages_for(Duration::from_millis(25));
                let title = view.get_title().unwrap();
                assert!(!title.starts_with("error "), "{title} {:?}", blocker.get_stats());
                if title.starts_with(label) {
                    println!("{title}, {:?}", blocker.get_stats());
                    assert!(title.ends_with(" 403") || title.ends_with(" blocked"));
                    assert_eq!(blocker.get_stats().blocked_ads, 1);
                    break;
                }
                assert!(Instant::now() < deadline, "Resource load timed out: {title}, {:?}", blocker.get_stats());
            }
        };
        pump_messages_for(Duration::from_millis(500));
        WebViewEngine::add_request_filters(&wv, std::iter::once("*".to_owned()));
        measure("broad");
        assert!(blocker.get_stats().total_inspected >= 101);
        unsafe {
            wv.RemoveWebResourceRequestedFilter(
                windows::core::w!("*"), COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
            ).unwrap();
        }
        measure("filtered");
        assert_eq!(blocker.get_stats().total_inspected, 1);
        drop(wv);
        unsafe {
            let _ = UpdateWindow(hwnd);
            let dc = GetDC(hwnd);
            for i in 0..200 {
                let x = if i % 2 == 0 { 20 } else { 85 };
                let _ = SendMessageW(hwnd, WM_MOUSEMOVE, WPARAM(0), LPARAM(x | (57 << 16)));
                let mut dirty = RECT::default();
                let changed = GetUpdateRect(hwnd, Some(&mut dirty), false).as_bool();
                assert!(changed || i == 0);
                assert!(dirty.bottom <= TOP_CHROME_HEIGHT);
                let _ = UpdateWindow(hwnd);
                assert_eq!(GetPixel(dc, 620, 16), ThemePalette::dark().tab_bar_bg);
            }
            let _ = ReleaseDC(hwnd, dc);
        }
        engine.navigate_tab(id, &format!("{root}slow")).unwrap();
        pump_messages_for(Duration::from_millis(100));
        let article = format!("{root}article");
        engine.navigate_tab(id, &article).unwrap();
        wait_for(&article);
        view.hard_suspend_tab_view(id);
        engine.navigate_tab(id, &root).unwrap();
        wait_for(&root);
        let wait = |label:&str, check: &dyn Fn()->bool| {
            let until = Instant::now()+Duration::from_secs(30);
            while !check() {
                assert!(Instant::now()<until,"Timed out waiting for {label}");
                pump_messages_for(Duration::from_millis(25));
            }
        };
        let stale = tabs.borrow_mut().create_tab(&root,None);
        view.activate(&engine,stale,bounds).unwrap();
        view.close_tab_view(stale);
        tabs.borrow_mut().close_tab(stale);
        let next = tabs.borrow_mut().create_tab(&format!("{root}slow"),None);
        view.activate(&engine,next,bounds).unwrap();
        view.navigate_tab(next,&root).unwrap();
        wait("latest navigation",&||view.active_tab_id()==Some(next) && view.get_title().unwrap()=="Fixture Root");
        assert!(!view.has_tab_view(stale));
        view.execute_script(r#"localStorage.setItem("keep","yes"); document.cookie="keep=yes";
            indexedDB.open("keep",1).onsuccess = () => document.title="stored";"#).unwrap();
        wait("site data",&||view.get_title().unwrap()=="stored");
        // Only the settings document may clear the cache. Keep the website open
        // in a different tab to verify its cookies and databases survive.
        let settings=tabs.borrow_mut().create_tab("nexora://settings",None);
        view.activate(&engine,settings,bounds).unwrap();
        wait("settings document",&||view.active_tab_id()==Some(settings) &&
            view.get_title().unwrap_or_default().contains("Settings"));
        view.execute_script(r#"window.cacheResult=ok=>document.title=ok?'cleared':'failed';
            window.chrome.webview.postMessage(JSON.stringify({action:'clear_cache'}));"#).unwrap();
        wait("cache clear",&||view.get_title().unwrap()=="cleared");
        view.close_tab_view(settings);
        tabs.borrow_mut().close_tab(settings);
        tabs.borrow_mut().switch_tab(next);
        view.activate(&engine,next,bounds).unwrap();
        wait("return to stored site",&||view.get_title().unwrap()=="stored");
        view.execute_script(r#"const db=indexedDB.open("keep",1); let missing=false;
            db.onupgradeneeded=()=>missing=true;
            db.onsuccess=()=>{if(!missing && localStorage.keep==="yes" && document.cookie.includes("keep=yes")) document.title="preserved"}"#).unwrap();
        wait("preserved site data",&||view.get_title().unwrap()=="preserved");
        let download = "let a=document.createElement('a');a.href='/download';a.download='fixture.txt';document.body.append(a);a.click();";
        view.execute_script(download).unwrap();
        wait("real download",&||view.transfers.manager.get_all().iter().any(|i|i.state==crate::downloads::DownloadState::Completed));
        let dir = paths.app_data_dir.parent().unwrap();
        assert_eq!(std::fs::read(dir.join("public.txt")).unwrap(),b"Nexora!");
        let interrupted = tabs.borrow_mut().create_tab(&root,None);
        view.activate(&engine,interrupted,bounds).unwrap();
        wait("interrupted transfer tab",&||view.active_tab_id()==Some(interrupted) && view.get_title().unwrap()=="Fixture Root");
        view.navigate_tab(interrupted,&format!("{root}incomplete")).unwrap();
        wait("interrupted download",&||view.transfers.manager.get_all().iter()
            .any(|i|i.state==crate::downloads::DownloadState::Failed && i.error.is_some()));
        view.close_tab_view(interrupted);
        tabs.borrow_mut().close_tab(interrupted);
        assert!(crate::downloads::DownloadManager::load_public().get_all().iter().any(|i|i.state==crate::downloads::DownloadState::Completed));
        let count = view.transfers.manager.get_all().len();
        let private = tabs.borrow_mut().create_private_tab(&root,None);
        view.activate(&engine,private,bounds).unwrap();
        wait("private document",&||view.active_tab_id()==Some(private) && view.get_title().unwrap()=="Fixture Root");
        view.execute_script(download).unwrap();
        wait("private download",&||std::fs::read(dir.join("private.txt")).is_ok_and(|v|v==b"Nexora!"));
        assert_eq!(view.transfers.manager.get_all().len(),count);
        assert!(!std::fs::read_to_string(paths.data_dir.join("downloads.json")).unwrap().contains("private.txt"));
        engine.close_tab_view(private);
        tabs.borrow_mut().close_tab(private);
        let reopen = tabs.borrow_mut().create_tab(&root,None);
        tabs.borrow_mut().close_tab(reopen);
        let tool = crate::browser::host_window::WM_TOOL_SHORTCUT;
        unsafe { let _ = SendMessageW(hwnd,tool,WPARAM(1),LPARAM(0)); }
        let restored = tabs.borrow().active_tab_id().unwrap();
        assert_ne!(restored, next);
        wait("reopen closed tab",&||view.active_tab_id()==Some(restored) && view.get_title().unwrap()=="Fixture Root");
        unsafe {
            let _ = SendMessageW(hwnd,tool,WPARAM(2),LPARAM(0));
            assert_eq!(windows::Win32::UI::Input::KeyboardAndMouse::GetFocus(), (*ctx).chrome.as_ref().unwrap().hwnd_omnibox);
        }
        engine.close_tab_view(restored);
        engine.close_tab_view(next);
        engine.close_tab_view(id);
        unsafe { DestroyWindow(hwnd).unwrap(); }
    }

    #[test]
    #[ignore = "requires the Windows desktop and WebView2 runtime"]
    fn iframe_controls_after_popup_and_tab_switch() {
        use crate::performance::baseline::{pump_messages_for, BenchmarkFixtureServer};
        use std::rc::Rc;
        use std::time::{Duration, Instant};

        let fixture = BenchmarkFixtureServer::start().unwrap();
        let tabs = Rc::new(RefCell::new(crate::tabs::TabManager::new()));
        let id = tabs.borrow_mut().create_tab("nexora://home", None);
        let window = HostWindow::new(
            "Nexora iframe test", 960, 640, crate::ui::theme::ThemePalette::dark(),
            "nexora://home", "Google", tabs.clone(), true, 10,
            crate::app::config::StreamingEngineMode::Standard,
        ).unwrap();
        window.init_chrome().unwrap();
        let paths = crate::app::application::ApplicationPaths::resolve().unwrap();
        let engine = Rc::new(crate::engine::BrowserEngine::WebView2(
            WebViewEngine::new(window.hwnd(), &paths.engine_data_dir, "nexora://home").unwrap()
        ));
        window.set_webview(engine.clone());
        window.show();
        let crate::engine::BrowserEngine::WebView2(view) = engine.as_ref() else { unreachable!() };
        let wait_for = |expected: &str| {
            let deadline = Instant::now() + Duration::from_secs(15);
            while tabs.borrow().get_tab(id).unwrap().title != expected {
                assert!(Instant::now() < deadline, "Waiting for {expected}, got {}", tabs.borrow().get_tab(id).unwrap().title);
                pump_messages_for(Duration::from_millis(25));
            }
        };
        let click = |x: i32| {
            let wv = view.tab_views.borrow()[&id].webview.clone();
            for event in ["mousePressed", "mouseReleased"] {
                let params = serde_json::json!({
                    "type": event, "button": "left", "clickCount": 1, "x": x, "y": 30
                }).to_string();
                unsafe {
                    wv.CallDevToolsProtocolMethod(
                        windows::core::w!("Input.dispatchMouseEvent"),
                        &windows::core::HSTRING::from(params.as_str()), None,
                    ).unwrap();
                }
            }
        };
        wait_for("Nexora Home");
        view.navigate_to_string(&format!(r#"<body style="margin:0">
            <iframe style="border:0;width:600px;height:400px" src="{}/frame-test"></iframe>
            <script>onmessage = e => document.title = e.data</script>"#, fixture.base_url)).unwrap();
        wait_for("playing");
        click(50);
        wait_for("paused");
        click(50);
        wait_for("playing");
        click(200);
        let deadline = Instant::now() + Duration::from_secs(15);
        while tabs.borrow().tab_count() != 2 || !engine.has_tab_view(id + 1) {
            assert!(Instant::now() < deadline, "Popup failed to open");
            pump_messages_for(Duration::from_millis(25));
        }
        tabs.borrow_mut().switch_tab(id);
        engine.switch_to_tab(id, view.bounds.get()).unwrap();
        // Cross several five-second suspension checks while the embedded video loops.
        pump_messages_for(Duration::from_secs(17));
        click(50);
        wait_for("paused");
        click(50);
        wait_for("playing");
        engine.close_tab_view(id + 1);
        engine.close_tab_view(id);
        unsafe { windows::Win32::UI::WindowsAndMessaging::DestroyWindow(window.hwnd()).unwrap(); }
    }

    #[test]
    fn test_webview_engine_initialization() {
        let tab_mgr = std::rc::Rc::new(std::cell::RefCell::new(crate::tabs::TabManager::new()));
        let theme = crate::ui::theme::ThemePalette::dark();
        let window = HostWindow::new(
            "Nexora Engine Test Window",
            800,
            600,
            theme,
            "https://www.google.com",
            "Google",
            tab_mgr,
            true,
            10,
            crate::app::config::StreamingEngineMode::Standard,
        )
        .expect("HostWindow creation failed in test");

        let temp_dir = std::env::temp_dir().join(format!("nexora_test_udf_{}", std::process::id()));
        let engine = WebViewEngine::new(window.hwnd(), &temp_dir, "https://www.google.com");

        assert!(engine.is_ok(), "WebViewEngine creation should succeed: {:?}", engine.err());
        let engine = engine.unwrap();

        let (left, top, w, h) = window.get_client_bounds();
        let bounds_res = engine.set_bounds(left, top, w, h);
        assert!(bounds_res.is_ok(), "Setting bounds should succeed");

        // Clean up temp dir
        let _ = std::fs::remove_dir_all(&temp_dir);

        // Clean up window
        unsafe {
            let _ = windows::Win32::UI::WindowsAndMessaging::DestroyWindow(window.hwnd());
        }
    }

    #[test]
    fn test_settings_ipc_save_and_persist() {
        let tabs = std::rc::Rc::new(std::cell::RefCell::new(crate::tabs::TabManager::new()));
        let settings = tabs.borrow_mut().create_tab("nexora://settings", Some("Settings"));
        let external = tabs.borrow_mut().create_tab("https://example.org", None);
        tabs.borrow_mut().switch_tab(settings);
        let window = HostWindow::new("Settings IPC", 800, 600, crate::ui::theme::ThemePalette::dark(),
            "nexora://settings", "Google", tabs, true, 10,
            crate::app::config::StreamingEngineMode::Standard).unwrap();
        let hwnd = window.hwnd();
        let msg = r#"{"action":"save_setting","key":"homepage","value":"https://duckduckgo.com"}"#;
        let paths = crate::app::application::ApplicationPaths::resolve().expect("paths");
        let before = crate::app::config::NexoraConfig::load_or_default(&paths.app_data_dir);
        WebViewEngine::handle_ipc_message(hwnd, external, None, msg);
        assert_eq!(crate::app::config::NexoraConfig::load_or_default(&paths.app_data_dir).homepage, before.homepage);
        WebViewEngine::handle_ipc_message(hwnd, settings, None, msg);
        let config = crate::app::config::NexoraConfig::load_or_default(&paths.app_data_dir);
        assert_eq!(config.homepage, "https://duckduckgo.com");

        // Test theme setting
        let msg_theme = r#"{"action":"save_setting","key":"theme","value":"dark"}"#;
        WebViewEngine::handle_ipc_message(hwnd, settings, None, msg_theme);
        let config2 = crate::app::config::NexoraConfig::load_or_default(&paths.app_data_dir);
        assert_eq!(config2.theme, crate::app::config::ThemeMode::Dark);

        // Test timeout setting
        let msg_timeout = r#"{"action":"save_setting","key":"suspension_timeout_minutes","value":25}"#;
        WebViewEngine::handle_ipc_message(hwnd, settings, None, msg_timeout);
        let config3 = crate::app::config::NexoraConfig::load_or_default(&paths.app_data_dir);
        assert_eq!(config3.suspension_timeout_minutes, 25);

        // Test streaming_engine_mode setting with ultralight
        let msg_streaming = r#"{"action":"save_setting","key":"streaming_engine_mode","value":"ultralight"}"#;
        WebViewEngine::handle_ipc_message(hwnd, settings, None, msg_streaming);
        let config4 = crate::app::config::NexoraConfig::load_or_default(&paths.app_data_dir);
        assert_eq!(config4.streaming_engine_mode, crate::app::config::StreamingEngineMode::Ultralight);

        // Test streaming_engine_mode setting with servo
        let msg_servo = r#"{"action":"save_setting","key":"streaming_engine_mode","value":"servo"}"#;
        WebViewEngine::handle_ipc_message(hwnd, settings, None, msg_servo);
        let config5 = crate::app::config::NexoraConfig::load_or_default(&paths.app_data_dir);
        assert_eq!(config5.streaming_engine_mode, crate::app::config::StreamingEngineMode::Servo);

        // Test streaming_engine_mode setting back to standard
        let msg_std = r#"{"action":"save_setting","key":"streaming_engine_mode","value":"standard"}"#;
        WebViewEngine::handle_ipc_message(hwnd, settings, None, msg_std);
        let config6 = crate::app::config::NexoraConfig::load_or_default(&paths.app_data_dir);
        assert_eq!(config6.streaming_engine_mode, crate::app::config::StreamingEngineMode::Standard);

        // Reset to default
        let reset_msg = r#"{"action":"reset_defaults"}"#;
        WebViewEngine::handle_ipc_message(hwnd, settings, None, reset_msg);
        let config_def = crate::app::config::NexoraConfig::load_or_default(&paths.app_data_dir);
        assert_eq!(config_def.homepage, "nexora://home");
        assert_eq!(config_def.suspension_timeout_minutes, 10);
        unsafe {windows::Win32::UI::WindowsAndMessaging::DestroyWindow(hwnd).unwrap();}
    }
}
impl WebViewEngine {
    pub(crate) unsafe fn devtools(&self, id: usize) -> bool {
        let Some(page) = self.tab_views.borrow().get(&id).map(|v| v.webview.clone()) else {
            return false;
        };
        let Ok(settings) = page.Settings() else {
            return false;
        };
        if settings.SetAreDevToolsEnabled(true).is_err() {
            return false;
        }
        page.OpenDevToolsWindow().is_ok()
    }
}
impl WebViewEngine {
    pub(crate) unsafe fn read_text(&self, id: usize, selection: bool) -> Option<String> {
        let page = self.tab_views.try_borrow().ok()?.get(&id)?.webview.clone();
        let source = if selection {
            "String(window.getSelection()||'').slice(0,12000)"
        } else {
            "(document.querySelector('article,main')||document.body)?.innerText.slice(0,12000)"
        };
        let (tx, rx) = channel();
        let cb = ExecuteScriptCompletedHandler::create(Box::new(move |status, value| {
            let _ = tx.send(if status.is_ok() {
                serde_json::from_str::<String>(&value).ok()
            } else {
                None
            });
            Ok(())
        }));
        page.ExecuteScript(&windows::core::HSTRING::from(source), &cb)
            .ok()?;
        wait_with_pump(rx).ok()?
    }
}
