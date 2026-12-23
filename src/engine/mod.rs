// Multi-Engine Abstraction (WebView2 Standard, Ultralight C SDK, Standalone Servo)
pub mod crash_handler;
pub mod servo_backend;
pub mod servo_embed;
pub mod servo_policy;
pub mod ultralight_backend;
pub mod web_polyfills;
pub mod webview;

pub use crash_handler::{CrashRecoveryAction, CrashRecoveryController};
pub use servo_backend::ServoBackend;
pub use ultralight_backend::UltralightBackend;
pub use webview::WebViewEngine;

use std::path::Path;
use windows::Win32::Foundation::{HWND, RECT};

use crate::app::config::StreamingEngineMode;
use crate::core::error::Result;

/// Unified Browser Engine dispatching to Standard (WebView2), Option 1 (Ultralight C SDK),
/// or Option 2 (Standalone Servo Child Process).
pub enum BrowserEngine {
    WebView2(WebViewEngine),
    Ultralight(UltralightBackend),
    Servo(ServoBackend),
}

impl BrowserEngine {
    pub fn new_for_mode(
        mode: StreamingEngineMode,
        hwnd: HWND,
        user_data_dir: &Path,
        initial_url: &str,
        initial_bounds: RECT,
    ) -> Result<Self> {
        Self::new_for_tab(mode, hwnd, user_data_dir, 1, initial_url, initial_bounds)
    }

    pub fn new_for_tab(
        mode: StreamingEngineMode,
        hwnd: HWND,
        user_data_dir: &Path,
        initial_tab_id: usize,
        initial_url: &str,
        initial_bounds: RECT,
    ) -> Result<Self> {
        match mode {
            StreamingEngineMode::Standard => {
                log::info!("[BrowserEngine] Booting Standard Multi-Controller Engine (WebView2)");
                Ok(Self::WebView2(WebViewEngine::new_for_tab(hwnd, user_data_dir, initial_tab_id, initial_url, initial_bounds)?))
            }
            StreamingEngineMode::Ultralight => {
                log::info!("[BrowserEngine] Booting Option 1: Native Ultralight C SDK FFI (No WebView2)");
                let ul = UltralightBackend::new(hwnd, initial_bounds, &user_data_dir.to_path_buf())?;
                ul.create_tab_view(initial_tab_id, initial_url, initial_bounds, true)?;
                Ok(Self::Ultralight(ul))
            }
            StreamingEngineMode::Servo => {
                log::info!("[BrowserEngine] Booting Option 2: Standalone Servo WebRender Child Engine (No WebView2)");
                match ServoBackend::new(hwnd, initial_bounds, user_data_dir, true) {
                    Ok(sv) => {
                        sv.create_tab_view(initial_tab_id, initial_url, initial_bounds, true)?;
                        Ok(Self::Servo(sv))
                    }
                    Err(e) => Err(e),
                }
            }
        }
    }

    pub fn create_tab_view(
        &self,
        tab_id: usize,
        initial_url: &str,
        bounds: RECT,
        make_active: bool,
    ) -> Result<()> {
        match self {
            Self::WebView2(e) => e.create_tab_view(tab_id, initial_url, bounds, make_active),
            Self::Ultralight(e) => e.create_tab_view(tab_id, initial_url, bounds, make_active),
            Self::Servo(e) => e.create_tab_view(tab_id, initial_url, bounds, make_active),
        }
    }

    pub fn close_tab_view(&self, tab_id: usize) {
        match self {
            Self::WebView2(e) => e.close_tab_view(tab_id),
            Self::Ultralight(e) => e.close_tab_view(tab_id),
            Self::Servo(e) => e.close_tab_view(tab_id),
        }
    }

    pub fn suspend_tab_view(&self, tab_id: usize) {
        match self {
            Self::WebView2(e) => e.suspend_tab_view(tab_id),
            Self::Ultralight(e) => e.suspend_tab_view(tab_id),
            Self::Servo(e) => e.suspend_tab_view(tab_id),
        }
    }

    pub fn hard_suspend_tab_view(&self, tab_id: usize) {
        match self {
            Self::WebView2(e) => e.hard_suspend_tab_view(tab_id),
            Self::Ultralight(e) => e.suspend_tab_view(tab_id),
            Self::Servo(e) => e.suspend_tab_view(tab_id),
        }
    }

    pub fn protects_background_work(&self, id: usize) -> bool {
        match self {
            Self::WebView2(_) => false,
            Self::Ultralight(e) => e.media.get().is_some_and(|media| media.protects_work(id)),
            Self::Servo(e) => e.protects_work(id),
        }
    }

    pub fn hibernate_idle_tabs(&self, max_warm: usize, min_idle_secs: u64) -> usize {
        match self {
            Self::WebView2(_) => 0,
            Self::Ultralight(e) => {
                let mut total = e.hibernate_idle_views(max_warm, min_idle_secs);
                if let Some(media) = e.media.get() {
                    total += media.hibernate_idle_tabs(if max_warm > 4 { 2 } else { 1 }, if max_warm > 4 { min_idle_secs } else { min_idle_secs.min(45) });
                }
                total
            }
            Self::Servo(e) => e.hibernate_idle_tabs((max_warm / 2).max(1), if max_warm > 4 { min_idle_secs } else { min_idle_secs.min(45) }),
        }
    }

    pub fn has_tab_view(&self, tab_id: usize) -> bool {
        match self {
            Self::WebView2(e) => e.has_tab_view(tab_id),
            Self::Ultralight(e) => e.has_tab_view(tab_id),
            Self::Servo(e) => e.has_tab_view(tab_id),
        }
    }

    pub fn switch_to_tab(&self, tab_id: usize, bounds: RECT) -> Result<()> {
        match self {
            Self::WebView2(e) => e.switch_to_tab(tab_id, bounds),
            Self::Ultralight(e) => e.switch_to_tab(tab_id, bounds),
            Self::Servo(e) => e.switch_to_tab(tab_id, bounds),
        }
    }

    pub fn set_bounds(&self, x: i32, y: i32, width: i32, height: i32) -> Result<()> {
        match self {
            Self::WebView2(e) => e.set_bounds(x, y, width, height),
            Self::Ultralight(e) => e.set_bounds(x, y, width, height),
            Self::Servo(e) => e.set_bounds(x, y, width, height),
        }
    }

    pub fn notify_parent_position_changed(&self) {
        match self {
            Self::WebView2(e) => e.notify_parent_position_changed(),
            Self::Ultralight(e) => e.notify_parent_position_changed(),
            Self::Servo(e) => e.notify_parent_position_changed(),
        }
    }

    pub fn navigate(&self, target_url: &str) -> Result<()> {
        match self {
            Self::WebView2(e) => e.navigate(target_url),
            Self::Ultralight(e) => e.navigate(target_url),
            Self::Servo(e) => e.navigate(target_url),
        }
    }

    pub fn navigate_tab(&self, tab_id: usize, target_url: &str) -> Result<()> {
        match self {
            Self::WebView2(e) => e.navigate_tab(tab_id, target_url),
            Self::Ultralight(e) => e.navigate_tab(tab_id, target_url),
            Self::Servo(e) => e.navigate_tab(tab_id, target_url),
        }
    }

    pub fn reload(&self) -> Result<()> {
        match self {
            Self::WebView2(e) => e.reload(),
            Self::Ultralight(e) => e.reload(),
            Self::Servo(e) => e.reload(),
        }
    }

    pub fn reload_tab(&self, tab_id: usize) -> Result<()> {
        match self {
            Self::WebView2(e) => e.reload_tab(tab_id),
            Self::Ultralight(e) => e.reload_tab(tab_id),
            Self::Servo(e) => e.reload_tab(tab_id),
        }
    }

    pub fn trigger_pip(&self) -> Result<()> {
        match self {
            Self::WebView2(e) => e.trigger_pip(),
            Self::Ultralight(e) => e.execute_script(crate::media::PipWindow::generate_pip_script()),
            Self::Servo(e) => e.execute_script(crate::media::PipWindow::generate_pip_script()),
        }
    }

    pub fn execute_script(&self, script: &str) -> Result<()> {
        match self {
            Self::WebView2(e) => e.execute_script(script),
            Self::Ultralight(e) => e.execute_script(script),
            Self::Servo(e) => e.execute_script(script),
        }
    }

    pub fn set_tab_muted(&self, tab_id: usize, muted: bool) {
        match self {
            Self::WebView2(e) => e.set_tab_muted(tab_id, muted),
            Self::Ultralight(e) => e.set_tab_muted(tab_id, muted),
            Self::Servo(e) => e.set_tab_muted(tab_id, muted),
        }
    }

    pub fn is_tab_muted(&self, tab_id: usize) -> bool {
        match self {
            Self::WebView2(e) => e.get_tab_muted(tab_id),
            Self::Ultralight(e) => e.is_tab_muted(tab_id),
            Self::Servo(e) => e.is_tab_muted(tab_id),
        }
    }

    pub fn set_tab_zoom(&self, tab_id: usize, zoom: f64) -> Result<()> {
        match self {
            Self::WebView2(e) => e.set_tab_zoom(tab_id, zoom),
            Self::Ultralight(e) => e.set_tab_zoom(tab_id, zoom),
            Self::Servo(e) => e.set_tab_zoom(tab_id, zoom),
        }
    }

    pub fn get_tab_zoom(&self, tab_id: usize) -> f64 {
        match self {
            Self::WebView2(e) => e.get_tab_zoom(tab_id),
            Self::Ultralight(e) => e.get_tab_zoom(tab_id),
            Self::Servo(e) => e.get_tab_zoom(tab_id),
        }
    }

    pub fn can_go_back_tab(&self, tab_id: usize) -> bool {
        match self {
            Self::WebView2(e) => e.can_go_back_tab(tab_id),
            Self::Ultralight(e) => e.can_go_back_tab(tab_id),
            Self::Servo(e) => e.can_go_back_tab(tab_id),
        }
    }

    pub fn can_go_forward_tab(&self, tab_id: usize) -> bool {
        match self {
            Self::WebView2(e) => e.can_go_forward_tab(tab_id),
            Self::Ultralight(e) => e.can_go_forward_tab(tab_id),
            Self::Servo(e) => e.can_go_forward_tab(tab_id),
        }
    }

    pub fn go_back_tab(&self, tab_id: usize) -> Result<bool> {
        match self {
            Self::WebView2(e) => e.go_back_tab(tab_id),
            Self::Ultralight(e) => e.go_back_tab(tab_id),
            Self::Servo(e) => e.go_back_tab(tab_id),
        }
    }

    pub fn go_forward_tab(&self, tab_id: usize) -> Result<bool> {
        match self {
            Self::WebView2(e) => e.go_forward_tab(tab_id),
            Self::Ultralight(e) => e.go_forward_tab(tab_id),
            Self::Servo(e) => e.go_forward_tab(tab_id),
        }
    }

    pub fn execute_script_tab(&self, tab_id: usize, script: &str) -> Result<()> {
        match self {
            Self::WebView2(e) => e.execute_script_tab(tab_id, script),
            Self::Ultralight(e) => e.execute_script_tab(tab_id, script),
            Self::Servo(e) => e.execute_script_tab(tab_id, script),
        }
    }

    pub fn set_tab_private(&self, tab_id: usize, is_private: bool) {
        match self {
            Self::WebView2(_) => {}
            Self::Ultralight(e) => e.set_tab_private(tab_id, is_private),
            Self::Servo(e) => e.set_tab_private(tab_id, is_private),
        }
    }

    pub fn attach_child_hwnd(&self, child_hwnd_raw: isize, tab_id: usize) {
        match self {
            Self::Servo(sv) => sv.attach_child_hwnd(child_hwnd_raw, tab_id),
            Self::Ultralight(ul) => ul.attach_media_window(child_hwnd_raw, tab_id),
            Self::WebView2(_) => {}
        }
    }
}
