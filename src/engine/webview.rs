use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::Path;
use std::sync::mpsc::channel;
use windows::core::{Interface, PCWSTR, PWSTR};
use windows::Win32::Foundation::{BOOL, HWND, RECT};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::System::WinRT::EventRegistrationToken;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::*;

use crate::core::error::{NexoraError, Result};

pub struct TabView {
    pub tab_id: usize,
    pub controller: ICoreWebView2Controller,
    pub webview: ICoreWebView2,
    pub is_internal_page: bool,
    pub current_url: String,
    pub current_title: String,
}

pub struct WebViewEngine {
    pub hwnd: HWND,
    environment: ICoreWebView2Environment,
    active_tab_id: Cell<Option<usize>>,
    bounds: Cell<RECT>,
    tab_views: RefCell<HashMap<usize, TabView>>,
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
        unsafe {
            // Initialize COM for UI apartment thread
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }

        std::fs::create_dir_all(user_data_dir)?;
        let udata_str = user_data_dir.to_string_lossy().to_string();
        let udata_wide = pwstr_from_str(&udata_str);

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

        let disk_bytes = (cfg.disk_cache_limit_mb as u64).clamp(32, 4096) * 1024 * 1024;
        let media_bytes = (cfg.media_cache_limit_mb as u64).clamp(16, 2048) * 1024 * 1024;
        browser_args_vec.push(format!("--disk-cache-size={}", disk_bytes));
        browser_args_vec.push(format!("--media-cache-size={}", media_bytes));

        if let Some(angle_sw) = cfg.angle_backend.as_chromium_switch() {
            browser_args_vec.push(angle_sw.to_string());
        }

        if cfg.raster_threads > 0 {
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

        let browser_args = browser_args_vec.join(" ");

        log::info!("Configuring Microsoft WebView2 Environment:");
        log::info!("  UserDataFolder: {}", udata_str);
        log::info!("  Arguments:      {}", browser_args);

        let options = CoreWebView2EnvironmentOptions::default();
        unsafe {
            options.set_additional_browser_arguments(browser_args);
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
                PCWSTR(udata_wide.0),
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

        let default_bounds = RECT {
            left: 0,
            top: 78,
            right: 1280,
            bottom: 800,
        };

        let engine = Self {
            hwnd,
            environment,
            active_tab_id: Cell::new(Some(1)),
            bounds: Cell::new(default_bounds),
            tab_views: RefCell::new(HashMap::new()),
        };

        // Create the initial tab view for tab #1
        engine.create_tab_view(1, initial_url, default_bounds, true)?;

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

        unsafe {
            self.environment.CreateCoreWebView2Controller(self.hwnd, &ctl_handler)
                .map_err(|e| NexoraError::Engine(format!("Failed to invoke CreateCoreWebView2Controller for tab #{}: {}", tab_id, e)))?;
        }

        let (res_ctl, ctl_opt) = wait_with_pump(rx_ctl)
            .map_err(|e| NexoraError::Engine(format!("Controller pump failed for tab #{}: {}", tab_id, e)))?;
        res_ctl.map_err(|e| NexoraError::Engine(format!("Controller creation returned error for tab #{}: {}", tab_id, e)))?;
        let controller = ctl_opt.ok_or_else(|| NexoraError::Engine(format!("Null WebView2 Controller returned for tab #{}", tab_id)))?;

        let webview = unsafe {
            controller.CoreWebView2()
                .map_err(|e| NexoraError::Engine(format!("Failed to get CoreWebView2 from controller for tab #{}: {}", tab_id, e)))?
        };

        unsafe {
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
                let _ = settings.SetIsBuiltInErrorPageEnabled(false);
            }
        }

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
            tab_id,
            controller,
            webview,
            is_internal_page: is_internal,
            current_url: initial_url.to_string(),
            current_title: initial_title,
        };

        self.tab_views.borrow_mut().insert(tab_id, tab_view);

        // Perform initial navigation
        self.navigate_tab(tab_id, initial_url)?;

        if make_active {
            // Guarantee all other tab controllers are hidden
            for (&id, view) in self.tab_views.borrow().iter() {
                if id != tab_id {
                    unsafe {
                        let _ = view.controller.SetIsVisible(false);
                    }
                }
            }
            self.active_tab_id.set(Some(tab_id));
        }

        log::info!("[TabView] Tab #{} initialized successfully.", tab_id);
        Ok(())
    }

    /// Performs instantaneous tab switching (< 15ms) via `SetIsVisible` toggling.
    /// Strictly guarantees that ONLY `tab_id` is visible, and all other controllers are hidden.
    pub fn switch_to_tab(&self, tab_id: usize, bounds: RECT) -> Result<()> {
        self.active_tab_id.set(Some(tab_id));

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

        // 2. Hide ALL other tab view controllers and display ONLY tab_id
        for (&id, view) in self.tab_views.borrow().iter() {
            unsafe {
                if id == tab_id {
                    let _ = view.controller.SetBounds(bounds);
                    let _ = view.controller.SetIsVisible(true);
                    let _ = view.controller.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
                } else {
                    let _ = view.controller.SetIsVisible(false);
                }
            }
        }

        Ok(())
    }

    /// Closes a tab view and releases its WebView2 controller resources.
    pub fn close_tab_view(&self, tab_id: usize) {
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

    /// Suspends a tab view under memory pressure, closing controller while tab state remains in TabManager.
    pub fn suspend_tab_view(&self, tab_id: usize) {
        if let Some(view) = self.tab_views.borrow_mut().remove(&tab_id) {
            unsafe {
                let _ = view.controller.SetIsVisible(false);
                let _ = view.controller.Close();
            }
            log::info!("[TabView] Tab #{} suspended: controller closed to reclaim physical memory.", tab_id);
        }
    }

    pub fn has_tab_view(&self, tab_id: usize) -> bool {
        self.tab_views.borrow().contains_key(&tab_id)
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
        let clean_url = target_url.trim_end_matches('/');

        let is_internal = clean_url == "nexora://home"
            || clean_url == "nexora://newtab"
            || clean_url == "nexora:"
            || clean_url == "nexora://settings"
            || clean_url == "nexora://diagnostics"
            || clean_url == "nexora://bookmarks"
            || clean_url == "nexora://history"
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
                    let is_active = tabs.active_tab_id() == Some(tab_id);
                    drop(tabs);
                    if is_active {
                        (*ptr).reset_loader(self.hwnd);
                    }
                }
            }
            let html = self.render_internal_page(clean_url);
            let views = self.tab_views.borrow();
            if let Some(view) = views.get(&tab_id) {
                log::info!("[TabView] Rendering internal page '{}' for Tab #{} ({} bytes)", clean_url, tab_id, html.len());
                let wide = pwstr_from_str(&html);
                unsafe {
                    view.webview.NavigateToString(PCWSTR(wide.0))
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
            let wide = pwstr_from_str(&normalized);
            unsafe {
                view.webview.Navigate(PCWSTR(wide.0))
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
                let wide = pwstr_from_str(html_content);
                unsafe {
                    view.webview.NavigateToString(PCWSTR(wide.0))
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
                    return Ok(string_from_pcwstr(&PCWSTR(uri.0)));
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
                    return Ok(string_from_pcwstr(&PCWSTR(title.0)));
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
            let wide = pwstr_from_str(script);
            unsafe {
                view.webview.ExecuteScript(PCWSTR(wide.0), None)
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
                    let _ = wv8.SetIsMuted(BOOL(if muted { 1 } else { 0 }));
                }
            }
            let script = format!(
                "try {{ document.querySelectorAll('audio, video').forEach(el => {{ el.muted = {}; }}); }} catch(e) {{}}",
                muted
            );
            let wide = pwstr_from_str(&script);
            unsafe {
                let _ = view.webview.ExecuteScript(PCWSTR(wide.0), None);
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

    /// Renders an internal `nexora://` URL statically without requiring a WebView2 instance
    /// (shared across WebView2, Ultralight, and Servo backends).
    pub fn resolve_internal_page(clean_url: &str) -> Option<String> {
        let clean = clean_url.trim_end_matches('/');
        if clean == "nexora://home" || clean == "nexora://newtab" || clean == "nexora:" || clean.is_empty() {
            let app_data_dir = crate::app::application::ApplicationPaths::resolve()
                .map(|p| p.app_data_dir)
                .unwrap_or_else(|_| std::env::temp_dir());
            let config = crate::app::config::NexoraConfig::load_or_default(&app_data_dir);
            let data_dir = crate::app::application::ApplicationPaths::resolve()
                .map(|p| p.data_dir)
                .unwrap_or_else(|_| std::env::temp_dir());
            let db_path = data_dir.join("nexora.db");
            let bookmarks = if let Ok(conn) = crate::storage::SqliteConnection::open(&db_path) {
                let bm_mgr = crate::storage::BookmarkManager::new(std::sync::Arc::new(conn));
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
            let app_data_dir = crate::app::application::ApplicationPaths::resolve()
                .map(|p| p.data_dir)
                .unwrap_or_else(|_| std::env::temp_dir());
            let db_path = app_data_dir.join("nexora.db");
            let bookmarks = if let Ok(conn) = crate::storage::SqliteConnection::open(&db_path) {
                let bm_mgr = crate::storage::BookmarkManager::new(std::sync::Arc::new(conn));
                bm_mgr.get_all().unwrap_or_default()
            } else {
                Vec::new()
            };
            Some(crate::storage::BookmarksUi::render_html(&bookmarks))
        } else if clean == "nexora://history" {
            let app_data_dir = crate::app::application::ApplicationPaths::resolve()
                .map(|p| p.data_dir)
                .unwrap_or_else(|_| std::env::temp_dir());
            let db_path = app_data_dir.join("nexora.db");
            let history = if let Ok(conn) = crate::storage::SqliteConnection::open(&db_path) {
                let hist_mgr = crate::storage::HistoryManager::new(std::sync::Arc::new(conn));
                hist_mgr.get_recent(200).unwrap_or_default()
            } else {
                Vec::new()
            };
            Some(crate::storage::HistoryUi::render_html(&history))
        } else if clean == "nexora://downloads" {
            let items = Vec::new();
            Some(crate::downloads::downloads_ui::DownloadsUi::render_html(&items))
        } else {
            None
        }
    }

    fn render_internal_page(&self, clean_url: &str) -> String {
        let clean = clean_url.trim_end_matches('/');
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
            let snapshot = crate::diagnostics::DiagnosticsSnapshot::capture(
                total_tabs,
                &active_title,
                &active_url,
                suspended_tabs,
                resident_views,
                adblock_stats,
                false,
            );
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
        let clean_code = if error_code.is_empty() { "ERR_CONNECTION_FAILED" } else { error_code };
        let shared_css = crate::ui::design_system::DesignTokens::shared_css(
            crate::ui::design_system::DesignTokens::current_is_dark(),
        );
        let offline_icon = crate::ui::icons::LucideIcon::WifiOff.to_svg(16, 1.5, "currentColor");
        let retry_icon = crate::ui::icons::LucideIcon::RotateCw.to_svg(16, 1.5, "currentColor");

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
                <div class="title">Unable to Connect</div>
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
                <div>Ensure your local firewall or proxy permits outbound traffic</div>
            </div>
        </div>
        <div class="actions">
            <button class="btn btn-primary" onclick="window.location.reload()">
                {retry_icon}
                Try Again
            </button>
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

    fn setup_tab_event_handlers(&self, tab_id: usize, controller: &ICoreWebView2Controller, webview: &ICoreWebView2, hwnd: HWND) -> Result<()> {
        let hwnd_parent = hwnd;

        // 1. NavigationStarting
        let starting_handler = NavigationStartingEventHandler::create(Box::new(move |_sender, args| {
            if let Some(args) = args {
                unsafe {
                    let mut uri = PWSTR::null();
                    if args.Uri(&mut uri).is_ok() {
                        let url_str = string_from_pcwstr(&PCWSTR(uri.0));
                        log::info!("[WebView2 Tab #{}] Navigation Starting: {}", tab_id, url_str);

                        // Strict Guard: Never overwrite omnibox or tab state with about:blank or data: URIs
                        if url_str.is_empty() || url_str == "about:blank" || url_str.starts_with("data:") {
                            return Ok(());
                        }

                        let ptr = windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(
                            hwnd_parent,
                            windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA,
                        ) as *mut crate::browser::host_window::WindowContext;
                        if !ptr.is_null() {
                            let is_active = (*ptr).tab_manager.borrow().active_tab_id() == Some(tab_id);
                            let mut tabs = (*ptr).tab_manager.borrow_mut();
                            tabs.set_loading(tab_id, true);
                            if let Some(tab) = tabs.get_tab_mut(tab_id) {
                                if !tab.url.starts_with("nexora://") {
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
                        let url_str = string_from_pcwstr(&PCWSTR(uri.0));
                        log::info!("[WebView2 Tab #{}] Source Changed: {}", tab_id, url_str);

                        // Strict Guard: Never overwrite omnibox or tab state with about:blank or data: URIs
                        if url_str.is_empty() || url_str == "about:blank" || url_str.starts_with("data:") {
                            return Ok(());
                        }

                        let ptr = windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(
                            hwnd_parent,
                            windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA,
                        ) as *mut crate::browser::host_window::WindowContext;
                        if !ptr.is_null() {
                            let is_active = (*ptr).tab_manager.borrow().active_tab_id() == Some(tab_id);
                            let mut tabs = (*ptr).tab_manager.borrow_mut();
                            tabs.set_loading(tab_id, false);
                            if let Some(tab) = tabs.get_tab_mut(tab_id) {
                                if !tab.url.starts_with("nexora://") {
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
                            if is_active {
                                (*ptr).stop_loader_timer(hwnd_parent);
                            }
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
                        let title_str = string_from_pcwstr(&PCWSTR(title.0));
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
            let _ = webview.add_DocumentTitleChanged(&title_handler, &mut title_token);
        }

        // 4. NavigationCompleted
        let completed_handler = NavigationCompletedEventHandler::create(Box::new(move |sender, args| {
            if let Some(s) = sender {
                unsafe {
                    let mut uri = PWSTR::null();
                    if s.Source(&mut uri).is_ok() {
                        let url_str = string_from_pcwstr(&PCWSTR(uri.0));
                        let mut title = PWSTR::null();
                        let title_str = if s.DocumentTitle(&mut title).is_ok() {
                            string_from_pcwstr(&PCWSTR(title.0))
                        } else {
                            String::new()
                        };

                        // Check navigation status: if failed and not canceled by user, render custom dark error page
                        let mut is_success = BOOL(1);
                        let mut web_status = COREWEBVIEW2_WEB_ERROR_STATUS(0);
                        if let Some(ref args) = args {
                            let _ = args.IsSuccess(&mut is_success);
                            let _ = args.WebErrorStatus(&mut web_status);
                        }

                        if !is_success.as_bool() && web_status.0 != 1 && !url_str.starts_with("nexora://") && !url_str.is_empty() && url_str != "about:blank" {
                            let err_name = match web_status.0 {
                                1 => "OPERATION_CANCELED",
                                2 => "ERR_CERTIFICATE_COMMON_NAME_INVALID",
                                3 => "ERR_CERTIFICATE_DATE_INVALID",
                                4 => "ERR_CERTIFICATE_AUTHORITY_INVALID",
                                5 => "ERR_CERTIFICATE_INVALID",
                                6 => "ERR_CONNECTION_ABORTED",
                                7 => "ERR_CONNECTION_RESET",
                                8 => "ERR_DISCONNECTED",
                                9 => "ERR_CONNECTION_TIMED_OUT",
                                10 => "ERR_CONNECTION_FAILED",
                                11 => "ERR_NAME_NOT_RESOLVED",
                                12 => "ERR_INTERNET_DISCONNECTED",
                                13 => "ERR_SSL_PROTOCOL_ERROR",
                                14 => "ERR_HTTP_INVALID_SERVER_RESPONSE",
                                15 => "ERR_CONNECTION_REFUSED",
                                _ => "ERR_NAME_NOT_RESOLVED",
                            };
                            log::warn!("[WebView2 Tab #{}] Navigation failed: {} ({})", tab_id, url_str, err_name);
                            let error_html = WebViewEngine::render_error_page(&url_str, err_name);
                            let wide_err = pwstr_from_str(&error_html);
                            let _ = s.NavigateToString(PCWSTR(wide_err.0));
                        }

                        // Guard: Never record or sync about:blank or data: URIs
                        if !url_str.is_empty() && url_str != "about:blank" && !url_str.starts_with("data:") {
                            let ptr = windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(
                                hwnd_parent,
                                windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA,
                            ) as *mut crate::browser::host_window::WindowContext;
                            if !ptr.is_null() {
                                let is_active = (*ptr).tab_manager.borrow().active_tab_id() == Some(tab_id);
                                let mut tabs = (*ptr).tab_manager.borrow_mut();
                                tabs.set_loading(tab_id, false);
                                if let Some(tab) = tabs.get_tab_mut(tab_id) {
                                    if tab.is_muted {
                                        if let Ok(wv8) = s.cast::<ICoreWebView2_8>() {
                                            let _ = wv8.SetIsMuted(BOOL(1));
                                        }
                                        let mute_js = crate::media::mute_js_snippet(true);
                                        let wide_mute = pwstr_from_str(&mute_js);
                                        let _ = s.ExecuteScript(PCWSTR(wide_mute.0), None);
                                    }
                                    if let Some((sx, sy)) = tab.pending_restore_scroll.take() {
                                        let scroll_js = format!(
                                            "try {{ requestAnimationFrame(() => window.scrollTo({}, {})); }} catch(e) {{}}",
                                            sx, sy
                                        );
                                        let wide_scroll = pwstr_from_str(&scroll_js);
                                        let _ = s.ExecuteScript(PCWSTR(wide_scroll.0), None);
                                    }
                                    if !tab.url.starts_with("nexora://") {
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
                                    let is_bm = if !url_str.starts_with("nexora://") {
                                        if let Ok(paths) = crate::app::application::ApplicationPaths::resolve() {
                                            let db_path = paths.data_dir.join("nexora.db");
                                            if let Ok(conn) = crate::storage::SqliteConnection::open(&db_path) {
                                                let bm_mgr = crate::storage::BookmarkManager::new(std::sync::Arc::new(conn));
                                                bm_mgr.is_bookmarked(&url_str).unwrap_or(false)
                                            } else { false }
                                        } else { false }
                                    } else { false };

                                    if let Some(ref mut chrome) = (*ptr).chrome {
                                        chrome.set_is_bookmarked(is_bm);
                                    }
                                }

                                drop(tabs);
                                if is_active {
                                    (*ptr).stop_loader_timer(hwnd_parent);
                                }
                                let _ = windows::Win32::Graphics::Gdi::InvalidateRect(hwnd_parent, None, false);

                                // Auto-inject update banner if a new release is available and active
                                if let Some(ref release) = (*ptr).update_service.cached_update() {
                                    if !(*ptr).update_service.is_dismissed() {
                                        let script = crate::updater::UpdateBanner::script_show(release);
                                        let wide_up = pwstr_from_str(&script);
                                        let _ = s.ExecuteScript(PCWSTR(wide_up.0), None);
                                    }
                                }
                            }

                            if !url_str.starts_with("nexora://") {
                                if let Ok(paths) = crate::app::application::ApplicationPaths::resolve() {
                                    let db_path = paths.data_dir.join("nexora.db");
                                    if let Ok(conn) = crate::storage::SqliteConnection::open(&db_path) {
                                        let hist_mgr = crate::storage::HistoryManager::new(std::sync::Arc::new(conn));
                                        let _ = hist_mgr.add_visit(&url_str, &title_str);
                                    }
                                }
                            }

                            let _ = crate::performance::memory::trim_child_processes();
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

        // 5. NewWindowRequested (Intercept target="_blank" and popups -> open as native Nexora tab)
        let new_window_handler = NewWindowRequestedEventHandler::create(Box::new(move |_sender, args| {
            if let Some(args) = args {
                unsafe {
                    let _ = args.SetHandled(true);
                    let mut uri = PWSTR::null();
                    if args.Uri(&mut uri).is_ok() {
                        let target_url = string_from_pcwstr(&PCWSTR(uri.0));
                        log::info!("[WebView2 Tab #{}] NewWindowRequested for '{}' -> Opening as tab in Nexora", tab_id, target_url);

                        let ptr = windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(
                            hwnd_parent,
                            windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA,
                        ) as *mut crate::browser::host_window::WindowContext;
                        if !ptr.is_null() {
                            let new_tab_id = {
                                let mut tabs = (*ptr).tab_manager.borrow_mut();
                                let id = tabs.create_tab(&target_url, None);
                                tabs.switch_tab(id);
                                id
                            };
                            let tab_count = (*ptr).tab_manager.borrow().tab_count();

                            let (x, y, w, h) = (*ptr).layout.webview_rect();
                            let bounds = RECT { left: x, top: y, right: x + w, bottom: y + h };

                            if let Some(ref webview_eng) = (*ptr).webview {
                                let _ = webview_eng.create_tab_view(new_tab_id, &target_url, bounds, true);
                                let _ = webview_eng.switch_to_tab(new_tab_id, bounds);
                            }
                            if let Some(ref chrome) = (*ptr).chrome {
                                chrome.set_omnibox_text(&target_url);
                                chrome.layout_controls(&(*ptr).layout, tab_count);
                            }
                            let _ = windows::Win32::Graphics::Gdi::InvalidateRect(hwnd_parent, None, false);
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
                    let _ = args.ProcessFailedKind(&mut kind);

                    let mut uri_str = String::from("about:blank");
                    if let Some(ref s) = sender {
                        let mut uri = PWSTR::null();
                        if s.Source(&mut uri).is_ok() {
                            uri_str = string_from_pcwstr(&PCWSTR(uri.0));
                        }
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

                    let should_reload = if let Ok(mut ctrl) = crash_controller.lock() {
                        matches!(ctrl.handle_failure(&uri_str, &format!("{:?}", kind)), crate::engine::CrashRecoveryAction::SilentReload(_))
                    } else {
                        false
                    };

                    if should_reload {
                        if let Some(ref s) = sender {
                            let _ = s.Reload();
                        }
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
                                log::info!("[WebView2 Tab #{}] Audio playing state changed: {}", tab_id, playing_bool);

                                let ptr = windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(
                                    hwnd_parent,
                                    windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA,
                                ) as *mut crate::browser::host_window::WindowContext;
                                if !ptr.is_null() {
                                    let mut tabs = (*ptr).tab_manager.borrow_mut();
                                    tabs.set_audio_playing(tab_id, playing_bool);
                                    drop(tabs);

                                    if playing_bool {
                                        let _ = crate::performance::memory::trim_child_processes();
                                    }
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
                        let origin = string_from_pcwstr(&PCWSTR(uri.0));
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

                            let state = if let Ok(paths) = crate::app::application::ApplicationPaths::resolve() {
                                let db_path = paths.data_dir.join("nexora.db");
                                if let Ok(conn) = crate::storage::SqliteConnection::open(&db_path) {
                                    let mgr = crate::privacy::PermissionsManager::new(std::sync::Arc::new(conn));
                                    mgr.get_permission(&origin, perm_type).unwrap_or(default_state)
                                } else {
                                    default_state
                                }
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
        let fallback_adblock = std::sync::Arc::new({
            let cfg = crate::app::application::ApplicationPaths::resolve()
                .map(|p| crate::app::config::NexoraConfig::load_or_default(&p.app_data_dir))
                .unwrap_or_default();
            let eng = crate::privacy::AdBlockEngine::new(cfg.ad_block_enabled, cfg.tracker_protection_enabled);
            if let Ok(paths) = crate::app::application::ApplicationPaths::resolve() {
                if let Ok(rules_txt) = std::fs::read_to_string(paths.app_data_dir.join("custom_rules.txt")) {
                    let _ = eng.reload_custom_rules(&rules_txt);
                }
            }
            eng
        });
        let adblock_handler = WebResourceRequestedEventHandler::create(Box::new(move |_sender, args| {
            if let Some(args) = args {
                unsafe {
                    if let Ok(req) = args.Request() {
                        let mut uri = PWSTR::null();
                        if req.Uri(&mut uri).is_ok() {
                            let url_str = string_from_pcwstr(&PCWSTR(uri.0));

                            // Ensure YouTube iframe embeds always receive a valid Referer header in WebView2
                            if url_str.contains("youtube.com") || url_str.contains("youtube-nocookie.com") || url_str.contains("googlevideo.com") {
                                if let Ok(headers) = req.Headers() {
                                    let ref_key = pwstr_from_str("Referer");
                                    let ref_val = pwstr_from_str("https://www.youtube.com/");
                                    let _ = headers.SetHeader(PCWSTR(ref_key.0), PCWSTR(ref_val.0));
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

                            let (should_block, category) = adblock.should_block(&url_str);
                            if should_block {
                                log::info!("[AdBlock Intercept Tab #{}] Blocked {:?}: {}", tab_id, category, url_str);
                                let reason = pwstr_from_str("Blocked by Nexora AdBlock");
                                let headers = pwstr_from_str("Content-Type: text/plain\r\n");
                                if let Ok(resp) = env_for_adblock.CreateWebResourceResponse(
                                    None,
                                    403,
                                    PCWSTR(reason.0),
                                    PCWSTR(headers.0),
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
            let filter_all = pwstr_from_str("*");
            let _ = webview.AddWebResourceRequestedFilter(
                PCWSTR(filter_all.0),
                COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
            );
            let _ = webview.add_WebResourceRequested(&adblock_handler, &mut adblock_token);
        }

        // 11. WebMessageReceived (IPC for internal pages)
        let web_message_handler = WebMessageReceivedEventHandler::create(Box::new(move |sender, args| {
            if let Some(args) = args {
                unsafe {
                    let mut message = PWSTR::null();
                    let got_str = args.TryGetWebMessageAsString(&mut message).is_ok();
                    let msg_str = if got_str && !message.0.is_null() {
                        string_from_pcwstr(&PCWSTR(message.0))
                    } else {
                        let mut json_str = PWSTR::null();
                        if args.WebMessageAsJson(&mut json_str).is_ok() && !json_str.0.is_null() {
                            string_from_pcwstr(&PCWSTR(json_str.0))
                        } else {
                            String::new()
                        }
                    };

                    if !msg_str.is_empty() {
                        log::info!("[WebView2 IPC Tab #{}] Received WebMessage: {}", tab_id, msg_str);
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

        let parsed: std::result::Result<IpcPayload, _> = serde_json::from_str(msg_str);
        match parsed {
            Ok(payload) => match payload.action.as_str() {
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
                                let wide = pwstr_from_str(&url);
                                let _ = s.Navigate(PCWSTR(wide.0));
                            }
                        }
                    }
                }
                "delete_bookmark" => {
                    if let Some(id) = payload.id {
                        log::info!("[IPC Action] Deleting bookmark #{}", id);
                        if let Ok(paths) = crate::app::application::ApplicationPaths::resolve() {
                            let db_path = paths.data_dir.join("nexora.db");
                            if let Ok(conn) = crate::storage::SqliteConnection::open(&db_path) {
                                let bm_mgr = crate::storage::BookmarkManager::new(std::sync::Arc::new(conn));
                                let _ = bm_mgr.delete_bookmark(id);
                            }
                        }
                    }
                }
                "add_bookmark" => {
                    if let (Some(title), Some(url)) = (payload.title, payload.url) {
                        log::info!("[IPC Action] Adding bookmark '{}' ({})", title, url);
                        if let Ok(paths) = crate::app::application::ApplicationPaths::resolve() {
                            let db_path = paths.data_dir.join("nexora.db");
                            if let Ok(conn) = crate::storage::SqliteConnection::open(&db_path) {
                                let bm_mgr = crate::storage::BookmarkManager::new(std::sync::Arc::new(conn));
                                let _ = bm_mgr.add_bookmark(&title, &url, None);
                            }
                        }
                    }
                }
                "delete_history_entry" => {
                    if let Some(id) = payload.id {
                        log::info!("[IPC Action] Deleting history entry #{}", id);
                        if let Ok(paths) = crate::app::application::ApplicationPaths::resolve() {
                            let db_path = paths.data_dir.join("nexora.db");
                            if let Ok(conn) = crate::storage::SqliteConnection::open(&db_path) {
                                let hist_mgr = crate::storage::HistoryManager::new(std::sync::Arc::new(conn));
                                let _ = hist_mgr.delete_entry(id);
                            }
                        }
                    }
                }
                "clear_history" => {
                    log::info!("[IPC Action] Clearing all browsing history...");
                    if let Ok(paths) = crate::app::application::ApplicationPaths::resolve() {
                        let db_path = paths.data_dir.join("nexora.db");
                        if let Ok(conn) = crate::storage::SqliteConnection::open(&db_path) {
                            let hist_mgr = crate::storage::HistoryManager::new(std::sync::Arc::new(conn));
                            let _ = hist_mgr.clear_all();
                        }
                    }
                }
                "save_setting" => {
                    if let (Some(key), Some(val)) = (payload.key, payload.value) {
                        Self::apply_and_save_setting(hwnd, &key, &val);
                    }
                }
                "compact_wal" => {
                    log::info!("[IPC Action] Compacting SQLite database WAL...");
                    if let Ok(paths) = crate::app::application::ApplicationPaths::resolve() {
                        let db_path = paths.data_dir.join("nexora.db");
                        if let Ok(conn) = crate::storage::SqliteConnection::open(&db_path) {
                            let _ = conn.execute("PRAGMA wal_checkpoint(TRUNCATE);");
                        }
                    }
                }
                "clear_cache" => {
                    log::info!("[IPC Action] Clearing browser HTTP & disk cache...");
                    if let Some(s) = sender {
                        let method = pwstr_from_str("Network.clearBrowserCache");
                        let params = pwstr_from_str("{}");
                        unsafe {
                            let _ = s.CallDevToolsProtocolMethod(
                                windows::core::PCWSTR(method.0),
                                windows::core::PCWSTR(params.0),
                                None,
                            );
                        }
                    }
                    if let Ok(paths) = crate::app::application::ApplicationPaths::resolve() {
                        let _ = crate::storage::CacheManager::clear_cache(&paths.engine_data_dir);
                    }
                }
                "reset_defaults" => {
                    log::info!("[IPC Action] Resetting configuration to defaults...");
                    if let Ok(paths) = crate::app::application::ApplicationPaths::resolve() {
                        let default_cfg = crate::app::config::NexoraConfig::default();
                        let _ = default_cfg.save(&paths.app_data_dir);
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
                                (*ptr).streaming_engine_mode = default_cfg.streaming_engine_mode;
                                (*ptr).layout.orientation = crate::ui::layout::TabOrientation::Horizontal;
                                (*ptr).adblock_engine = std::sync::Arc::new(crate::privacy::AdBlockEngine::new(
                                    default_cfg.ad_block_enabled,
                                    default_cfg.tracker_protection_enabled,
                                ));
                                let default_theme = Self::palette_from_config_theme(default_cfg.theme);
                                (*ptr).apply_theme(hwnd, default_theme);
                                (*ptr).relayout(hwnd, true);
                            }
                        }
                    }
                }
                "restart_browser" => {
                    log::info!("[IPC Action] Restarting browser on user request...");
                    if let Ok(exe_path) = std::env::current_exe() {
                        let _ = std::process::Command::new(exe_path).spawn();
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
                    if let Ok(paths) = crate::app::application::ApplicationPaths::resolve() {
                        let _ = std::fs::write(paths.app_data_dir.join("custom_rules.txt"), rules_str);
                    }
                    let ptr = unsafe {
                        windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(
                            hwnd,
                            windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA,
                        ) as *mut crate::browser::host_window::WindowContext
                    };
                    if !ptr.is_null() {
                        unsafe {
                            let (doms, pths) = (*ptr).adblock_engine.reload_custom_rules(rules_str);
                            log::info!("[IPC Action] Reloaded custom adblock rules into host: {} domains, {} paths", doms, pths);
                        }
                    }
                }
                "open_file" => {
                    if let Some(target) = payload.url.or_else(|| payload.value.as_ref().and_then(|v| v.as_str()).map(String::from)) {
                        log::info!("[IPC Action] Opening file via ShellExecute: {}", target);
                        let wide_target = pwstr_from_str(&target);
                        let wide_op = pwstr_from_str("open");
                        unsafe {
                            windows::Win32::UI::Shell::ShellExecuteW(
                                hwnd,
                                windows::core::PCWSTR(wide_op.0),
                                windows::core::PCWSTR(wide_target.0),
                                windows::core::PCWSTR::null(),
                                windows::core::PCWSTR::null(),
                                windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL,
                            );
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
                                            if Some(t.id) != active_id && !t.is_pinned && !t.is_playing_audio && !t.is_suspended() {
                                                t.suspend();
                                                suspended_ids.push(t.id);
                                            }
                                        }
                                        drop(tabs);
                                        if let Some(ref webview) = (*ptr).webview {
                                            for tid in suspended_ids {
                                                webview.suspend_tab_view(tid);
                                            }
                                        }
                                        let _ = crate::performance::memory::trim_working_set();
                                        let _ = windows::Win32::Graphics::Gdi::InvalidateRect(hwnd, None, false);
                                    }
                                }
                            }
                            "trim_working_set" => {
                                let _ = crate::performance::memory::trim_working_set();
                            }
                            "new_tab" => {
                                if !ptr.is_null() {
                                    unsafe {
                                        let homepage = (*ptr).homepage.clone();
                                        let title = if homepage == "nexora://home" || homepage == "nexora://newtab" {
                                            "Nexora Home"
                                        } else {
                                            "New Tab"
                                        };
                                        (*ptr).tab_manager.borrow_mut().create_tab(&homepage, Some(title));
                                        if let Some(ref webview) = (*ptr).webview {
                                            let _ = webview.navigate(&homepage);
                                        }
                                        if let Some(ref chrome) = (*ptr).chrome {
                                            chrome.set_omnibox_text(&homepage);
                                        }
                                        (*ptr).relayout(hwnd, false);
                                    }
                                }
                            }
                            "open_settings" => {
                                if let Some(s) = sender {
                                    let wide = pwstr_from_str("nexora://settings");
                                    unsafe { let _ = s.Navigate(windows::core::PCWSTR(wide.0)); }
                                } else if !ptr.is_null() {
                                    unsafe { if let Some(ref wv) = (*ptr).webview { let _ = wv.navigate("nexora://settings"); } }
                                }
                            }
                            "open_bookmarks" => {
                                if let Some(s) = sender {
                                    let wide = pwstr_from_str("nexora://bookmarks");
                                    unsafe { let _ = s.Navigate(windows::core::PCWSTR(wide.0)); }
                                } else if !ptr.is_null() {
                                    unsafe { if let Some(ref wv) = (*ptr).webview { let _ = wv.navigate("nexora://bookmarks"); } }
                                }
                            }
                            "open_history" => {
                                if let Some(s) = sender {
                                    let wide = pwstr_from_str("nexora://history");
                                    unsafe { let _ = s.Navigate(windows::core::PCWSTR(wide.0)); }
                                } else if !ptr.is_null() {
                                    unsafe { if let Some(ref wv) = (*ptr).webview { let _ = wv.navigate("nexora://history"); } }
                                }
                            }
                            "open_downloads" => {
                                if let Some(s) = sender {
                                    let wide = pwstr_from_str("nexora://downloads");
                                    unsafe { let _ = s.Navigate(windows::core::PCWSTR(wide.0)); }
                                } else if !ptr.is_null() {
                                    unsafe { if let Some(ref wv) = (*ptr).webview { let _ = wv.navigate("nexora://downloads"); } }
                                }
                            }
                            _ => {}
                        }
                    }
                }
                "trigger_update" => {
                    log::info!("[IPC Action] User confirmed update installation. Initiating native in-place self-updater...");
                    let ptr = unsafe {
                        windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(
                            hwnd,
                            windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA,
                        ) as *mut crate::browser::host_window::WindowContext
                    };
                    if !ptr.is_null() {
                        let update_service = unsafe { (*ptr).update_service.clone() };
                        let target_url = payload.download_url
                            .or_else(|| update_service.cached_update().and_then(|r| r.download_url))
                            .unwrap_or_default();

                        if target_url.is_empty() {
                            log::error!("[Update IPC] Cannot update: No asset download URL found");
                            return;
                        }

                        let hwnd_raw = hwnd.0 as isize;
                        update_service.apply_update_async(
                            target_url,
                            move |percent, status_msg| {
                                let script = crate::updater::UpdateBanner::script_update_progress(percent, &status_msg);
                                crate::browser::HostWindow::post_execute_script(hwnd_raw, script);
                            },
                            move |err_msg| {
                                log::error!("[Update IPC] Update error: {}", err_msg);
                                let script = crate::updater::UpdateBanner::script_update_progress(0.0, &format!("Update failed: {}", err_msg));
                                crate::browser::HostWindow::post_execute_script(hwnd_raw, script);
                            },
                        );
                    }
                }
                "dismiss_update" => {
                    log::info!("[IPC Action] Update banner dismissed by user.");
                    let ptr = unsafe {
                        windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(
                            hwnd,
                            windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA,
                        ) as *mut crate::browser::host_window::WindowContext
                    };
                    if !ptr.is_null() {
                        unsafe {
                            (*ptr).update_service.dismiss();
                        }
                    }
                }
                "check_for_updates" => {
                    log::info!("[IPC Action] Manual check for updates requested by user.");
                    let ptr = unsafe {
                        windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(
                            hwnd,
                            windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA,
                        ) as *mut crate::browser::host_window::WindowContext
                    };
                    if !ptr.is_null() {
                        let update_service = unsafe { (*ptr).update_service.clone() };
                        let hwnd_raw = hwnd.0 as isize;
                        update_service.check_in_background_with_outcome(true, move |outcome| {
                            let escape_js = |s: &str| -> String {
                                s.replace('\\', "\\\\")
                                    .replace('\'', "\\'")
                                    .replace('\n', " ")
                                    .replace('\r', "")
                            };
                            match outcome {
                                crate::updater::UpdateCheckOutcome::UpdateAvailable(release) => {
                                    let banner_script = crate::updater::UpdateBanner::script_show(&release);
                                    crate::browser::HostWindow::post_execute_script(hwnd_raw, banner_script);
                                    let ui_script = format!(
                                        "if (window.__nexora_on_update_check_result) {{ window.__nexora_on_update_check_result('available', 'v{} available', '{}'); }}",
                                        escape_js(&release.version),
                                        escape_js(&release.version)
                                    );
                                    crate::browser::HostWindow::post_execute_script(hwnd_raw, ui_script);
                                }
                                crate::updater::UpdateCheckOutcome::UpToDate { current, latest } => {
                                    let detail = match latest {
                                        Some(ref l) => format!("Current v{} (GitHub latest: v{})", current, l),
                                        None => format!("Current v{} (no releases found)", current),
                                    };
                                    let ui_script = format!(
                                        "if (window.__nexora_on_update_check_result) {{ window.__nexora_on_update_check_result('uptodate', '{}', '{}'); }}",
                                        escape_js(&detail),
                                        escape_js(&current)
                                    );
                                    crate::browser::HostWindow::post_execute_script(hwnd_raw, ui_script);
                                }
                                crate::updater::UpdateCheckOutcome::Error(err) => {
                                    let ui_script = format!(
                                        "if (window.__nexora_on_update_check_result) {{ window.__nexora_on_update_check_result('error', '{}', ''); }}",
                                        escape_js(&err)
                                    );
                                    crate::browser::HostWindow::post_execute_script(hwnd_raw, ui_script);
                                }
                            }
                        });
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

    fn apply_and_save_setting(hwnd: HWND, key: &str, val: &serde_json::Value) {
        log::info!("[Settings IPC] Applying setting '{}' = {:?}", key, val);
        let paths = match crate::app::application::ApplicationPaths::resolve() {
            Ok(p) => p,
            Err(e) => {
                log::error!("[Settings IPC] Could not resolve paths: {}", e);
                return;
            }
        };

        let mut config = crate::app::config::NexoraConfig::load_or_default(&paths.app_data_dir);

        match key {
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
                return;
            }
        }

        if let Err(e) = config.save(&paths.app_data_dir) {
            log::error!("[Settings IPC] Failed to save config for key '{}': {}", key, e);
        } else {
            log::info!("[Settings IPC] Successfully persisted '{}' = {:?} to config.json", key, val);
        }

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
                        (*ptr).suspension_engine.base_timeout_minutes = config.suspension_timeout_minutes;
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
                    "disk_cache_limit_mb" => {
                        let _ = crate::storage::CacheManager::enforce_boundary(
                            &paths.engine_data_dir,
                            config.disk_cache_limit_mb,
                        );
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
                    "streaming_engine_mode" => {
                        (*ptr).streaming_engine_mode = config.streaming_engine_mode;
                    }
                    _ => {}
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browser::HostWindow;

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
        let dummy_hwnd = HWND::default();
        let msg = r#"{"action":"save_setting","key":"homepage","value":"https://duckduckgo.com"}"#;
        WebViewEngine::handle_ipc_message(dummy_hwnd, 1, None, msg);

        let paths = crate::app::application::ApplicationPaths::resolve().expect("paths");
        let config = crate::app::config::NexoraConfig::load_or_default(&paths.app_data_dir);
        assert_eq!(config.homepage, "https://duckduckgo.com");

        // Test theme setting
        let msg_theme = r#"{"action":"save_setting","key":"theme","value":"dark"}"#;
        WebViewEngine::handle_ipc_message(dummy_hwnd, 1, None, msg_theme);
        let config2 = crate::app::config::NexoraConfig::load_or_default(&paths.app_data_dir);
        assert_eq!(config2.theme, crate::app::config::ThemeMode::Dark);

        // Test timeout setting
        let msg_timeout = r#"{"action":"save_setting","key":"suspension_timeout_minutes","value":25}"#;
        WebViewEngine::handle_ipc_message(dummy_hwnd, 1, None, msg_timeout);
        let config3 = crate::app::config::NexoraConfig::load_or_default(&paths.app_data_dir);
        assert_eq!(config3.suspension_timeout_minutes, 25);

        // Test streaming_engine_mode setting with ultralight
        let msg_streaming = r#"{"action":"save_setting","key":"streaming_engine_mode","value":"ultralight"}"#;
        WebViewEngine::handle_ipc_message(dummy_hwnd, 1, None, msg_streaming);
        let config4 = crate::app::config::NexoraConfig::load_or_default(&paths.app_data_dir);
        assert_eq!(config4.streaming_engine_mode, crate::app::config::StreamingEngineMode::Ultralight);

        // Test streaming_engine_mode setting with servo
        let msg_servo = r#"{"action":"save_setting","key":"streaming_engine_mode","value":"servo"}"#;
        WebViewEngine::handle_ipc_message(dummy_hwnd, 1, None, msg_servo);
        let config5 = crate::app::config::NexoraConfig::load_or_default(&paths.app_data_dir);
        assert_eq!(config5.streaming_engine_mode, crate::app::config::StreamingEngineMode::Servo);

        // Test streaming_engine_mode setting back to standard
        let msg_std = r#"{"action":"save_setting","key":"streaming_engine_mode","value":"standard"}"#;
        WebViewEngine::handle_ipc_message(dummy_hwnd, 1, None, msg_std);
        let config6 = crate::app::config::NexoraConfig::load_or_default(&paths.app_data_dir);
        assert_eq!(config6.streaming_engine_mode, crate::app::config::StreamingEngineMode::Standard);

        // Reset to default
        let reset_msg = r#"{"action":"reset_defaults"}"#;
        WebViewEngine::handle_ipc_message(dummy_hwnd, 1, None, reset_msg);
        let config_def = crate::app::config::NexoraConfig::load_or_default(&paths.app_data_dir);
        assert_eq!(config_def.homepage, "nexora://home");
        assert_eq!(config_def.suspension_timeout_minutes, 10);
    }
}
