use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::DwmExtendFrameIntoClientArea;
use windows::Win32::Graphics::Gdi::{
    BeginPaint, ClientToScreen, CreateSolidBrush, DeleteObject, EndPaint, InvalidateRect, SetBkColor, SetTextColor,
    HBRUSH, HDC, PAINTSTRUCT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, SetFocus, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT,
    VK_ADD, VK_CONTROL, VK_ESCAPE, VK_F11, VK_F5, VK_F9, VK_LEFT, VK_MENU, VK_RIGHT, VK_SHIFT, VK_SUBTRACT, VK_TAB,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW,
    GetClientRect, GetMessageW, GetWindowLongPtrW, GetWindowRect, IsZoomed, KillTimer,
    PostQuitMessage, RegisterClassExW, SendMessageW, SetTimer, SetWindowLongPtrW, SetWindowPos, ShowWindow,
    TranslateMessage, CW_USEDEFAULT, GWLP_USERDATA, MSG, NCCALCSIZE_PARAMS,
    SM_CXPADDEDBORDER, SM_CXSIZEFRAME, SM_CYSIZEFRAME, SW_MAXIMIZE,
    SW_MINIMIZE, SW_RESTORE, SW_SHOW, SWP_FRAMECHANGED, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
    WINDOW_EX_STYLE, WM_CLOSE, WM_CTLCOLOREDIT, WM_CTLCOLORSTATIC, WM_DESTROY, WM_DPICHANGED,
    WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
    WM_MOUSEWHEEL, WM_MOVE, WM_NCCALCSIZE, WM_NCHITTEST, WM_NCLBUTTONDOWN, WM_PAINT, WM_RBUTTONUP, WM_SIZE,
    WM_TIMER, WNDCLASSEXW, WS_CLIPCHILDREN, WS_OVERLAPPEDWINDOW,
    HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT, HTCAPTION, HTCLIENT, HTLEFT, HTRIGHT, HTTOP,
    HTTOPLEFT, HTTOPRIGHT,
};

pub const WM_MOUSELEAVE: u32 = 0x02A3;
pub const WM_ENTERSIZEMOVE: u32 = 0x0231;
pub const WM_EXITSIZEMOVE: u32 = 0x0232;
pub const EM_SETSEL: u32 = 0x00B1;
pub const WM_SETICON: u32 = 0x0080;
pub const ICON_BIG: usize = 1;
pub const ICON_SMALL: usize = 0;

pub const VK_OEM_PLUS: u16 = 0xBB;
pub const VK_OEM_MINUS: u16 = 0xBD;

pub const IDM_NEW_TAB: usize = 2001;
pub const IDM_BOOKMARKS: usize = 2002;
pub const IDM_HISTORY: usize = 2003;
pub const IDM_SETTINGS: usize = 2004;
pub const IDM_DIAGNOSTICS: usize = 2005;
pub const IDM_EXIT: usize = 2006;
pub const IDM_NEW_PRIVATE_TAB: usize = 2007;

pub const IDM_TAB_DUPLICATE: usize = 3001;
pub const IDM_TAB_PIN: usize = 3002;
pub const IDM_TAB_UNPIN: usize = 3003;
pub const IDM_TAB_MUTE: usize = 3004;
pub const IDM_TAB_UNMUTE: usize = 3005;
pub const IDM_TAB_MUTE_OTHERS: usize = 3006;
pub const IDM_TAB_UNMUTE_ALL: usize = 3007;
pub const IDM_TAB_CLOSE_TAB: usize = 3008;
pub const IDM_TAB_CLOSE_OTHERS: usize = 3009;
pub const IDM_TAB_CLOSE_RIGHT: usize = 3010;

pub const IDM_PERM_CAMERA_ALLOW: usize = 4001;
pub const IDM_PERM_CAMERA_ASK: usize = 4002;
pub const IDM_PERM_CAMERA_BLOCK: usize = 4003;
pub const IDM_PERM_MIC_ALLOW: usize = 4004;
pub const IDM_PERM_MIC_ASK: usize = 4005;
pub const IDM_PERM_MIC_BLOCK: usize = 4006;
pub const IDM_PERM_GEO_ALLOW: usize = 4007;
pub const IDM_PERM_GEO_ASK: usize = 4008;
pub const IDM_PERM_GEO_BLOCK: usize = 4009;
pub const IDM_PERM_NOTIF_ALLOW: usize = 4010;
pub const IDM_PERM_NOTIF_ASK: usize = 4011;
pub const IDM_PERM_NOTIF_BLOCK: usize = 4012;
pub const IDM_PERM_AUTOPLAY_ALLOW: usize = 4013;
pub const IDM_PERM_AUTOPLAY_ASK: usize = 4014;
pub const IDM_PERM_AUTOPLAY_BLOCK: usize = 4015;
pub const IDM_PERM_RESET_SITE: usize = 4016;

use crate::core::error::{NexoraError, Result};
use crate::engine::BrowserEngine;
use crate::navigation::Omnibox;
use crate::performance::SmartSuspensionEngine;
use crate::tabs::TabManager;
use crate::ui::chrome::{BrowserChrome, ChromeHitResult};
use crate::ui::layout::BrowserLayout;
use crate::ui::theme::ThemePalette;

pub const IDT_SUSPENSION_TIMER: usize = 1001;
pub const IDT_TAB_HOVER_PREVIEW: usize = 1002;
pub const IDT_PAGE_LOADER: usize = 1003;
pub const WM_NEXORA_ATTACH_CHILD: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 102;
pub const WM_NEXORA_IPC_MESSAGE: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 103;
pub const WM_NEXORA_SYNC_TAB_META: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 104;
pub const WM_NEXORA_OPEN_LINK: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 106;
pub const WM_NEXORA_MEDIA_PAGE: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 105;

const ZOOM_LEVELS: [f64; 11] = [0.50, 0.67, 0.75, 0.80, 0.90, 1.00, 1.10, 1.25, 1.50, 1.75, 2.00];

#[path="surface.rs"]
pub(crate) mod surface;
#[path="personalize.rs"]
mod personalize;
#[path="tab_peek.rs"]
mod tab_peek;
#[path="rail.rs"]
pub mod rail;
#[path="bindings.rs"]
pub mod bindings;
#[path="private_window.rs"]
pub(crate) mod private_window;
pub struct WindowContext {
    pub(crate) private_window:bool,
    extras:Vec<HWND>, stacked:bool,division:i32,tile_area:RECT,sync_scroll:bool,
    pub(crate) side: Option<HWND>,
    parent_pane: Option<HWND>,
    before_split: RECT,
    was_zoomed: bool,
    pub layout: BrowserLayout,
    pub theme: ThemePalette,
    pub tab_manager: Rc<RefCell<TabManager>>,
    pub chrome: Option<BrowserChrome>,
    pub webview: Option<Rc<BrowserEngine>>,
    pub homepage: String,
    pub default_search_engine: String,
    pub is_closing: Arc<AtomicBool>,
    pub(crate) profile: tools::Profile,
    limits: crate::performance::limits::Limits,
    gaming: bool,
    budget_reason: &'static str,
    pub suspension_engine: SmartSuspensionEngine,
    pub recovery_manager: Option<Arc<crate::storage::CrashRecoveryManager>>,
    pub pending_links: std::collections::VecDeque<(usize, String)>,
    timeline_clock:Option<std::time::Instant>,
    last_checkpoint: Option<(Option<usize>, Vec<crate::storage::recovery::CheckpointTab>)>,
    checkpoint_worker: Option<std::thread::JoinHandle<bool>>,
    pub session_manager: Option<Arc<crate::storage::SessionManager>>,
    pub omnibox_brush: HBRUSH,
    pub fullscreen: crate::media::FullscreenController,
    pub adblock_engine: Arc<crate::privacy::AdBlockEngine>,
    pub drag_start_x: i32,
    pub drag_start_y: i32,
    pub is_dragging_tab: bool,
    pub drag_tab_idx: Option<usize>,
    floating:Option<floating::Floating>,
    audio_focus:bool,
    bindings:bindings::Bindings,
    gesture:Option<(i32,i32)>,gesture_path:Vec<(i32,i32)>,
    library:rail::Library,
    media_sidebar:bool,
    media_page:usize,
    media_hits:std::cell::RefCell<Vec<(usize,RECT)>>,
    rail_hover:Option<usize>,
    preview_window: HWND,
    pub hovered_tab_id: Option<usize>,
    pub hover_timer_active: bool,
    pub bookmark_bar:Option<Vec<crate::storage::BookmarkEntry>>,
    pub website_profiles:std::collections::BTreeMap<String,(u16,bool,bool)>,
    pub https_only:bool,
    pub extended_rules:bool,
    pub temporary_allow:std::collections::BTreeSet<String>,
    pub filter_exceptions: std::collections::BTreeSet<String>,
    auto_routes: std::collections::BTreeMap<String,crate::app::config::StreamingEngineMode>,
    site_modes: std::collections::BTreeMap<String,crate::app::config::StreamingEngineMode>,
    pub streaming_engine_mode: crate::app::config::StreamingEngineMode,
    pub is_interactive_resizing: bool,
    pub last_resize_time: Option<std::time::Instant>,
    pub memory_governor: crate::performance::pressure::MemoryGovernor,
    pub update_service: Arc<crate::updater::UpdateService>,
}

impl WindowContext {
    pub fn current_webview_rect(&self) -> (i32, i32, i32, i32) {
        let fs=self.fullscreen.is_fullscreen();
        let (x,y,w,h)=self.layout.webview_rect_for(fs);
        let w=(w-self.tools_width()).max(1);
        if self.bookmark_bar.is_some()&&!fs{(x,y+30,w,(h-30).max(0))}else{(x,y,w,h)}
    }
    pub fn refresh_bar(&mut self,hwnd:HWND){
        crate::navigation::local::invalidate();
        if self.bookmark_bar.is_some(){
            self.bookmark_bar=Some(crate::storage::db::shared_db().ok().and_then(|db|crate::storage::BookmarkManager::new(db).get_bookmarks(None).ok()).unwrap_or_default().into_iter().filter(|b|b.is_folder||crate::app::application::valid_launch_url(&b.url)).collect());
            self.invalidate_chrome(hwnd);
        }
    }

    fn invalidate_chrome(&self, hwnd: HWND) {
        let (left, top, _, _) = self.current_webview_rect();
        let strip = RECT { left: 0, top: 0, right: self.layout.window_width, bottom: top };
        unsafe {
            let _ = InvalidateRect(hwnd, Some(&strip), false);
            if left > 0 {
                let sidebar = RECT { left: 0, top, right: left, bottom: self.layout.window_height };
                let _ = InvalidateRect(hwnd, Some(&sidebar), false);
            }
        }
    }

    pub fn loader_invalidate_rect(&self) -> RECT {
        let bottom = match self.layout.orientation {
            crate::ui::layout::TabOrientation::Horizontal => crate::ui::layout::TOP_CHROME_HEIGHT,
            crate::ui::layout::TabOrientation::Vertical { .. } => crate::ui::layout::TOOLBAR_HEIGHT,
        };
        RECT {
            left: self.layout.vertical_sidebar_width(),
            top: bottom - 2,
            right: self.layout.window_width,
            bottom,
        }
    }

    pub fn relayout(&self, hwnd: HWND, erase_bg: bool) {
        let is_fs = self.fullscreen.is_fullscreen();
        let tab_count = self.tab_manager.borrow().tab_count();
        if let Some(ref chrome) = self.chrome {
            chrome.set_omnibox_visible(!is_fs);
            if !is_fs {
                chrome.layout_controls(&self.layout, tab_count);
            }
        }
        if let Some(ref webview) = self.webview {
            let (wx, wy, ww, wh) = self.current_webview_rect();
            let _ = webview.set_bounds(wx, wy, ww, wh);
            webview.notify_parent_position_changed();
        }
        unsafe {
            let _ = InvalidateRect(hwnd, None, erase_bg);
        }
    }

    pub fn apply_theme(&mut self, hwnd: HWND, new_theme: ThemePalette) {
        self.theme = new_theme;
        if let Some(ref mut chrome) = self.chrome {
            chrome.set_theme(new_theme);
        }
        unsafe {
            if !self.omnibox_brush.is_invalid() {
                let _ = DeleteObject(self.omnibox_brush);
            }
            self.omnibox_brush = CreateSolidBrush(new_theme.omnibox_bg);
            ThemePalette::apply_to_window(hwnd, new_theme.is_dark);
            let _ = InvalidateRect(hwnd, None, true);
        }
    }

    pub fn start_loader_timer(&mut self, hwnd: HWND) {
        if let Some(ref mut chrome) = self.chrome {
            chrome.start_loading();
        }
        unsafe {
            let _ = windows::Win32::UI::WindowsAndMessaging::SetTimer(
                hwnd,
                IDT_PAGE_LOADER,
                16,
                None,
            );
        }
    }

    pub fn stop_loader_timer(&mut self, hwnd: HWND) {
        if let Some(ref mut chrome) = self.chrome {
            chrome.finish_loading();
        }
        unsafe {
            let _ = windows::Win32::UI::WindowsAndMessaging::SetTimer(
                hwnd,
                IDT_PAGE_LOADER,
                16,
                None,
            );
        }
    }

    pub fn reset_loader(&mut self, hwnd: HWND) {
        if let Some(ref mut chrome) = self.chrome {
            chrome.reset_loader();
        }
        unsafe {
            let _ = windows::Win32::UI::WindowsAndMessaging::KillTimer(hwnd, IDT_PAGE_LOADER);
            let rect = self.loader_invalidate_rect();
            let _ = windows::Win32::Graphics::Gdi::InvalidateRect(hwnd, Some(&rect), false);
        }
    }

    pub fn sync_tab_loader(&mut self, hwnd: HWND, tab_id: usize) {
        let is_loading = self.tab_manager.borrow().get_tab(tab_id).map(|t| t.is_loading).unwrap_or(false);
        if is_loading {
            self.start_loader_timer(hwnd);
        } else {
            self.reset_loader(hwnd);
        }
    }
}

pub struct HostWindow {
    hwnd: HWND,
    is_closing: Arc<AtomicBool>,
}

pub(crate) const WM_TOOL_SHORTCUT: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 108;
const WM_BOOKMARK_READY: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 107;
static BOOKMARK_REV: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

#[path = "tools.rs"]
pub mod tools;
#[path="shields.rs"]
mod shields;
#[path="profiles.rs"]
mod profiles;
#[path="actions.rs"]
mod actions;
#[path="floating.rs"]mod floating;
#[path="automation.rs"]
mod automation;
#[path="migration.rs"]mod migration;
#[path="webapp.rs"]mod webapp;
#[path="local_ai.rs"]mod local_ai;
#[path="sync.rs"]
mod library_sync;
#[path="addons.rs"]
pub(crate) mod addons;

impl HostWindow {
    pub(crate) fn refresh_bookmark(hwnd: HWND, url: &str) {
        use std::sync::{OnceLock, mpsc, atomic::Ordering::SeqCst};
        static TX: OnceLock<mpsc::Sender<(usize, usize, String)>> = OnceLock::new();
        let rev = BOOKMARK_REV.fetch_add(1, SeqCst).wrapping_add(1);
        if url.is_empty() || url.starts_with("nexora://") || url == "about:blank" { return; }
        let tx = TX.get_or_init(|| {
            let (tx, rx) = mpsc::channel::<(usize, usize, String)>();
            std::thread::spawn(move || {
                for (window, revision, url) in rx {
                    if BOOKMARK_REV.load(SeqCst) != revision { continue; }
                    if let Ok(conn) = crate::storage::db::shared_db() {
                        let marked = crate::storage::BookmarkManager::new(conn).is_bookmarked(&url).unwrap_or(false);
                        unsafe {
                            let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                                HWND(window as *mut _), WM_BOOKMARK_READY, WPARAM(revision), LPARAM(marked as isize));
                        }
                    }
                }
            });
            tx
        });
        let _ = tx.send((hwnd.0 as usize, rev, url.to_owned()));
    }

    pub fn new(
        title: &str,
        width: i32,
        height: i32,
        theme: ThemePalette,
        homepage: &str,
        default_search: &str,
        tab_manager: Rc<RefCell<TabManager>>,
        smart_suspension: bool,
        suspension_timeout_minutes: u32,
        streaming_engine_mode: crate::app::config::StreamingEngineMode,
    ) -> Result<Self> {
        let is_closing = Arc::new(AtomicBool::new(false));

        unsafe {
            let hinstance: HINSTANCE = GetModuleHandleW(None)
                .map_err(|e| NexoraError::Win32(format!("Failed to get module handle: {}", e)))?
                .into();

            let class_name = crate::app::application::window_class();

            // Window background brush
            let bg_brush: HBRUSH = CreateSolidBrush(theme.window_bg);

            // Load application icon (Official Orbital Ribbon N)
            let mut hicon = windows::Win32::UI::WindowsAndMessaging::LoadIconW(
                hinstance,
                PCWSTR(1 as *const u16),
            )
            .unwrap_or_default();

            if hicon.is_invalid() {
                if let Ok(exe_path) = std::env::current_exe() {
                    let candidates = [
                        std::path::PathBuf::from("assets/branding/icon.ico"),
                        exe_path.parent().map(|p| p.join("assets/branding/icon.ico")).unwrap_or_default(),
                        exe_path.parent().and_then(|p| p.parent()).and_then(|p| p.parent()).map(|p| p.join("assets/branding/icon.ico")).unwrap_or_default(),
                    ];
                    for path in &candidates {
                        if path.exists() {
                            let path_wide: Vec<u16> = path.to_string_lossy().encode_utf16().chain(std::iter::once(0)).collect();
                            if let Ok(handle) = windows::Win32::UI::WindowsAndMessaging::LoadImageW(
                                None,
                                PCWSTR(path_wide.as_ptr()),
                                windows::Win32::UI::WindowsAndMessaging::IMAGE_ICON,
                                0,
                                0,
                                windows::Win32::UI::WindowsAndMessaging::LR_LOADFROMFILE | windows::Win32::UI::WindowsAndMessaging::LR_DEFAULTSIZE,
                            ) {
                                hicon = windows::Win32::UI::WindowsAndMessaging::HICON(handle.0);
                                break;
                            }
                        }
                    }
                }
            }

            let hicon_sm = if !hicon.is_invalid() {
                windows::Win32::UI::WindowsAndMessaging::CopyImage(
                    windows::Win32::Foundation::HANDLE(hicon.0),
                    windows::Win32::UI::WindowsAndMessaging::IMAGE_ICON,
                    windows::Win32::UI::WindowsAndMessaging::GetSystemMetrics(windows::Win32::UI::WindowsAndMessaging::SM_CXSMICON),
                    windows::Win32::UI::WindowsAndMessaging::GetSystemMetrics(windows::Win32::UI::WindowsAndMessaging::SM_CYSMICON),
                    windows::Win32::UI::WindowsAndMessaging::IMAGE_FLAGS(0),
                ).map(|h| windows::Win32::UI::WindowsAndMessaging::HICON(h.0)).unwrap_or(hicon)
            } else {
                hicon
            };

            let wnd_class = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                style: windows::Win32::UI::WindowsAndMessaging::WNDCLASS_STYLES(0),
                lpfnWndProc: Some(Self::wnd_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinstance,
                hIcon: hicon,
                hCursor: windows::Win32::UI::WindowsAndMessaging::LoadCursorW(
                    None,
                    windows::Win32::UI::WindowsAndMessaging::IDC_ARROW,
                )
                .unwrap_or_default(),
                hbrBackground: bg_brush,
                lpszMenuName: PCWSTR::null(),
                lpszClassName: class_name,
                hIconSm: hicon_sm,
            };

            let _ = RegisterClassExW(&wnd_class);

            let wide_title: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();

            let hwnd = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                class_name,
                PCWSTR(wide_title.as_ptr()),
                WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                width,
                height,
                None,
                None,
                hinstance,
                None,
            )
            .map_err(|e| NexoraError::Win32(format!("Failed to create host window: {}", e)))?;

            // Set window and taskbar icons (Big for Alt+Tab/Taskbar, Small for Titlebar)
            if !hicon.is_invalid() {
                let _ = SendMessageW(hwnd, WM_SETICON, WPARAM(ICON_BIG), LPARAM(hicon.0 as isize));
                let _ = SendMessageW(hwnd, WM_SETICON, WPARAM(ICON_SMALL), LPARAM(hicon_sm.0 as isize));
            }

            // Apply native dark title bar if theme is dark
            ThemePalette::apply_to_window(hwnd, theme.is_dark);

            // Extend frame into client area by 1px at the top so DWM handles frameless window shadows and transitions properly
            let margins = MARGINS {
                cxLeftWidth: 0,
                cxRightWidth: 0,
                cyTopHeight: 1,
                cyBottomHeight: 0,
            };
            let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);

            // Recompute frame immediately so default Windows caption is completely stripped
            let _ = SetWindowPos(
                hwnd,
                None,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED,
            );

            let mut layout = BrowserLayout::new(width, height);
            let app_cfg = crate::app::application::ApplicationPaths::resolve()
                .map(|p| crate::app::config::NexoraConfig::load_or_default(&p.app_data_dir))
                .unwrap_or_default();
            layout.appearance=app_cfg.appearance;
            if crate::app::application::web_app(){layout.appearance.hidden=14;layout.appearance.compact=true;}
            let theme=layout.appearance.apply(theme);
            ThemePalette::apply_to_window(hwnd,theme.is_dark);
            if app_cfg.vertical_tabs {
                layout.orientation = crate::ui::layout::TabOrientation::Vertical {
                    collapsed: app_cfg.vertical_tabs_collapsed,
                };
            }
            let adblock_instance = crate::privacy::AdBlockEngine::new(
                app_cfg.ad_block_enabled,
                app_cfg.tracker_protection_enabled,
            );
            if let Ok(paths) = crate::app::application::ApplicationPaths::resolve() {
                if let Ok(rules_txt) = std::fs::read_to_string(paths.app_data_dir.join("custom_rules.txt")) {
                    let _ = adblock_instance.reload_custom_rules(&rules_txt);
                }
            }
            let memory_governor = crate::performance::pressure::MemoryGovernor::new(app_cfg.memory_governor);
            let suspension_engine = SmartSuspensionEngine::new(app_cfg.profile.policy(suspension_timeout_minutes).0, smart_suspension);
            let omnibox_brush = CreateSolidBrush(theme.omnibox_bg);

            let context = Box::new(WindowContext {
                private_window:false,extras:Vec::new(),stacked:false,division:50,tile_area:RECT::default(),sync_scroll:false,side:None,parent_pane:None,before_split:RECT::default(),was_zoomed:false,
                layout,
                theme,
                tab_manager,
                chrome: None,
                webview: None,
                homepage: homepage.to_string(),
                default_search_engine: default_search.to_string(),
                is_closing: is_closing.clone(),
                profile: app_cfg.profile,
                limits: app_cfg.limits,
                gaming: false,
                budget_reason: "Normal",
                suspension_engine,
                recovery_manager: None,
                session_manager: None,
                last_checkpoint: None,timeline_clock:None,
                checkpoint_worker: None,
                pending_links: Default::default(),
                omnibox_brush,
                fullscreen: crate::media::FullscreenController::new(),
                adblock_engine: Arc::new(adblock_instance),
                drag_start_x: 0,
                drag_start_y: 0,
                is_dragging_tab: false,
                drag_tab_idx: None,
                floating:None,audio_focus:false,bindings:app_cfg.bindings,gesture:None,gesture_path:Vec::new(),
                library:app_cfg.library,rail_hover:None,
                media_sidebar:false,media_page:0,media_hits:Default::default(),
                preview_window: HWND::default(),
                hovered_tab_id: None,
                hover_timer_active: false,
                bookmark_bar:None,website_profiles:app_cfg.website_profiles,https_only:app_cfg.https_only,extended_rules:app_cfg.extended_rules,temporary_allow:Default::default(),filter_exceptions:app_cfg.filter_exceptions,auto_routes:app_cfg.auto_routes,site_modes: app_cfg.site_modes,
                streaming_engine_mode,
                is_interactive_resizing: false,
                last_resize_time: None,
                memory_governor,
                update_service: Arc::new(crate::updater::UpdateService::default()),
            });


            SetWindowLongPtrW(hwnd, GWLP_USERDATA, Box::into_raw(context) as isize);
            private_window::register(hwnd);

            // Start 5-second periodic timer for memory pressure, working set trimming & smart tab suspension
            let _ = SetTimer(hwnd, IDT_SUSPENSION_TIMER, 5_000, None);



            log::info!("Native Win32 Host Window created (HWND: {:?}, size: {}x{})", hwnd.0, width, height);

            Ok(Self { hwnd, is_closing })
        }
    }

    /// Posts an embed child HWND notification (used by standalone Servo child engine) to UI thread.
    pub fn post_attach_child(hwnd_raw: isize, child_hwnd_raw: isize, tab_id: usize) {
        if hwnd_raw == 0 || child_hwnd_raw == 0 {
            return;
        }
        let hwnd = HWND(hwnd_raw as *mut _);
        unsafe {
            let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                hwnd,
                WM_NEXORA_ATTACH_CHILD,
                WPARAM(child_hwnd_raw as usize),
                LPARAM(tab_id as isize),
            );
        }
    }

    /// Posts an IPC JSON string from a local engine micro-bridge onto HostWindow's UI thread.
    pub fn post_ipc_message(hwnd_raw: isize, tab_id: usize, msg: String) {
        if hwnd_raw == 0 {
            return;
        }
        let boxed_ptr = Box::into_raw(Box::new(msg));
        let hwnd = HWND(hwnd_raw as *mut _);
        let res = unsafe {
            windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                hwnd,
                WM_NEXORA_IPC_MESSAGE,
                WPARAM(boxed_ptr as usize),
                LPARAM(tab_id as isize),
            )
        };
        if res.is_err() {
            unsafe {
                let _ = Box::from_raw(boxed_ptr);
            }
        }
    }

    /// Posts updated tab URL/title from an out-of-process engine (Servo WebDriver) to UI thread.
    pub fn post_tab_meta(hwnd_raw: isize, tab_id: usize, url: String, title: String) {
        if hwnd_raw == 0 {
            return;
        }
        let payload = Box::into_raw(Box::new((url, title)));
        let hwnd = HWND(hwnd_raw as *mut _);
        let res = unsafe {
            windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                hwnd,
                WM_NEXORA_SYNC_TAB_META,
                WPARAM(payload as usize),
                LPARAM(tab_id as isize),
            )
        };
        if res.is_err() {
            unsafe {
                let _ = Box::from_raw(payload);
            }
        }
    }

    pub fn set_recovery_manager(
        &self,
        recovery: Arc<crate::storage::CrashRecoveryManager>,
        session: Arc<crate::storage::SessionManager>,
    ) {
        unsafe {
            let ptr = GetWindowLongPtrW(self.hwnd, GWLP_USERDATA) as *mut WindowContext;
            if !ptr.is_null() {
                (*ptr).recovery_manager = Some(recovery);
                (*ptr).session_manager = Some(session);
            }
        }
    }

    pub fn hwnd(&self) -> HWND {
        self.hwnd
    }

    pub fn show(&self) {
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_SHOW);
        }
    }

    pub fn init_chrome(&self) -> Result<()> {
        unsafe {
            let ptr = GetWindowLongPtrW(self.hwnd, GWLP_USERDATA) as *mut WindowContext;
            if ptr.is_null() {
                return Err(NexoraError::Other("Window context is null".into()));
            }

            let hwnd_parent = self.hwnd;
            let chrome = BrowserChrome::new(
                self.hwnd,
                (*ptr).theme,
                move |text| {
                    let ptr = GetWindowLongPtrW(hwnd_parent, GWLP_USERDATA) as *mut WindowContext;
                    if !ptr.is_null() {
                        if Self::rail_input(hwnd_parent,ptr,&text)||tools::workspace::rename(hwnd_parent,ptr,&text){return}
                        let target = Omnibox::parse_input(&text, &(*ptr).default_search_engine);
                        let dest_url = match target {
                            crate::navigation::NavigationTarget::Url(u) if (*ptr).extended_rules=>shields::clean(u),
                            crate::navigation::NavigationTarget::Url(u) => u,
                            crate::navigation::NavigationTarget::Search { url, .. } => url,
                            crate::navigation::NavigationTarget::Internal(u) => u,
                        };

                        let Some(active_id) = (*ptr).tab_manager.borrow().active_tab_id() else { return };
                        let Some(webview) = (*ptr).webview.clone() else { return };
                        if Self::auto_address(hwnd_parent,ptr,&dest_url) || Self::route_site(hwnd_parent,ptr, &dest_url) {
                            if let (Some(chrome),Some(tab)) = (&(*ptr).chrome,(*ptr).tab_manager.borrow().get_active_tab()) { chrome.set_omnibox_text(&tab.url); }
                            return;
                        }
                        if let Err(err) = webview.navigate_tab(active_id, &dest_url) {
                            log::error!("Navigation rejected for tab #{active_id}: {err}");
                            (*ptr).reset_loader(hwnd_parent);
                            if let Some(tab) = (*ptr).tab_manager.borrow().get_active_tab() {
                                if let Some(chrome) = &(*ptr).chrome {
                                    chrome.set_omnibox_text(&tab.url);
                                }
                            }
                            return;
                        }
                        // External pages commit through renderer events after redirects.
                        if dest_url.starts_with("nexora://") && !matches!(webview.as_ref(),BrowserEngine::WebView2(_)) {
                            if let Some(tab) = (*ptr).tab_manager.borrow_mut().get_tab_mut(active_id) {
                                tab.url=dest_url.clone();
                                tab.push_history(&dest_url);
                            }
                        }
                        let _ = InvalidateRect(hwnd_parent, None, false);
                    }
                },
            )?;

            let tab_count = (*ptr).tab_manager.borrow().tab_count();
            chrome.layout_controls(&(*ptr).layout, tab_count);
            (*ptr).chrome = Some(chrome);

            Ok(())
        }
    }

    pub fn set_webview(&self, webview: Rc<BrowserEngine>) {
        unsafe {
            let ptr = GetWindowLongPtrW(self.hwnd, GWLP_USERDATA) as *mut WindowContext;
            if !ptr.is_null() {
                let (x, y, w, h) = (*ptr).current_webview_rect();
                let _ = webview.set_bounds(x, y, w, h);
                (*ptr).webview = Some(webview);
            }
        }
    }

    pub fn update_omnibox_url(&self, url: &str) {
        unsafe {
            let ptr = GetWindowLongPtrW(self.hwnd, GWLP_USERDATA) as *mut WindowContext;
            if !ptr.is_null() {
                if let Some(ref chrome) = (*ptr).chrome {
                    chrome.set_omnibox_text(url);
                }
            }
        }
    }

    pub fn update_active_tab_title(&self, title: &str) {
        unsafe {
            let ptr = GetWindowLongPtrW(self.hwnd, GWLP_USERDATA) as *mut WindowContext;
            if !ptr.is_null() {
                let mut tabs = (*ptr).tab_manager.borrow_mut();
                if let Some(active_id) = tabs.active_tab_id() {
                    tabs.update_title(active_id, title);
                }
                drop(tabs);
                let _ = InvalidateRect(self.hwnd, None, false);
            }
        }
    }

    pub fn refresh_chrome(&self) {
        unsafe {
            let _ = InvalidateRect(self.hwnd, None, false);
        }
    }

    pub fn get_client_bounds(&self) -> (i32, i32, i32, i32) {
        unsafe {
            let mut rect = RECT::default();
            let _ = GetClientRect(self.hwnd, &mut rect);
            (rect.left, rect.top, rect.right - rect.left, rect.bottom - rect.top)
        }
    }

    pub fn is_closing(&self) -> bool {
        self.is_closing.load(Ordering::SeqCst)
    }

    pub fn run_message_loop(&self) {
        unsafe {
            let mut msg = MSG::default();
            log::info!("Starting native Win32 message pump...");
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                if msg.message==WM_KEYDOWN {
                    use windows::Win32::UI::WindowsAndMessaging::{GetAncestor,GA_ROOT,GetClassNameW,IsDialogMessageW};
                    let root=GetAncestor(msg.hwnd,GA_ROOT);
                    let mut name=[0u16;32];let count=GetClassNameW(root,&mut name);
                    if String::from_utf16_lossy(&name[..count as usize])=="NexoraTasks"{
                        match msg.wParam.0{
                            27=>{let _=SendMessageW(root,WM_CLOSE,WPARAM(0),LPARAM(0));continue}
                            13=>{let id=windows::Win32::UI::WindowsAndMessaging::GetDlgCtrlID(msg.hwnd);
                                SendMessageW(root,windows::Win32::UI::WindowsAndMessaging::WM_COMMAND,WPARAM(if (1..=3).contains(&id){id as usize}else{1}),LPARAM(0));continue}
                            9 if IsDialogMessageW(root,&msg).as_bool()=>continue,
                            _=>{}
                        }
                    }
                }
                if msg.message==WM_MOUSEWHEEL && msg.wParam.0&12==0 {
                    use windows::Win32::UI::WindowsAndMessaging::{GetAncestor,GA_ROOT};
                    if let Some(h)=private_window::target(GetAncestor(msg.hwnd,GA_ROOT)){
                        tools::workspace::scroll(h,(msg.wParam.0>>16) as i16);
                    }
                }
                if msg.message == WM_KEYDOWN {
                    if matches!(msg.wParam.0,13|27|38|40) && tools::palette::key(windows::Win32::UI::WindowsAndMessaging::GetAncestor(msg.hwnd,windows::Win32::UI::WindowsAndMessaging::GA_ROOT),msg.wParam.0){continue;}
                    if let Some(action) = Self::tool_shortcut(msg.wParam.0 as u32) {
                        if msg.lParam.0 & (1<<30)==0 {use windows::Win32::UI::WindowsAndMessaging::{GetAncestor,GA_ROOT};
                            let root=GetAncestor(msg.hwnd,GA_ROOT);
                            let Some(target)=private_window::target(root) else {let _=TranslateMessage(&msg);DispatchMessageW(&msg);continue};
                            let _ = SendMessageW(target,WM_TOOL_SHORTCUT,WPARAM(action),LPARAM(0));}
                        continue;
                    }
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            log::info!("Native Win32 message pump exited.");
        }
    }

    unsafe extern "system" fn wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut WindowContext;

        match msg {
            windows::Win32::UI::WindowsAndMessaging::WM_MEASUREITEM if wparam.0==0 && surface::measure(lparam)=>LRESULT(1),
            windows::Win32::UI::WindowsAndMessaging::WM_DRAWITEM if wparam.0==0 && !ptr.is_null() && surface::draw(lparam,(*ptr).theme.is_dark)=>LRESULT(1),
            windows::Win32::UI::WindowsAndMessaging::WM_APPCOMMAND if !ptr.is_null() => {
                let cmd=match (lparam.0>>16)&0xfff{11=>"forward",12=>"back",13|47=>"pause",14=>"toggle",46=>"play",_=>return DefWindowProcW(hwnd,msg,wparam,lparam)};
                let id={let tabs=(*ptr).tab_manager.borrow();tabs.tabs().iter().filter(|t|!t.is_suspended()&&(t.media_active||t.is_playing_audio||t.has_active_pip)).max_by_key(|t|Some(t.id)==tabs.active_tab_id()).or_else(||tabs.get_active_tab()).map(|t|t.id)};
                if let (Some(id),Some(engine))=(id,(*ptr).webview.clone()){
                    if engine.execute_script_tab(id,&format!("({})('{}');",include_str!("media_control.js"),cmd)).is_ok(){return LRESULT(1)}
                }
                return DefWindowProcW(hwnd,msg,wparam,lparam)
            }
            WM_NCCALCSIZE => {
                if wparam.0 != 0 {
                    // When maximized (not F11 fullscreen), inset by the invisible OS sizing border
                    // so the tab bar and caption buttons are never clipped off the top/right edges.
                    let is_fs = !ptr.is_null() && (*ptr).fullscreen.is_fullscreen();
                    if !is_fs && IsZoomed(hwnd).as_bool() {
                        let params = &mut *(lparam.0 as *mut NCCALCSIZE_PARAMS);
                        let dpi = GetDpiForWindow(hwnd);
                        let fx = GetSystemMetricsForDpi(SM_CXSIZEFRAME, dpi)
                            + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi);
                        let fy = GetSystemMetricsForDpi(SM_CYSIZEFRAME, dpi)
                            + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi);
                        params.rgrc[0].left += fx;
                        params.rgrc[0].top += fy;
                        params.rgrc[0].right -= fx;
                        params.rgrc[0].bottom -= fy;
                    }
                    return LRESULT(0);
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_NCHITTEST => {
                if !ptr.is_null() && (*ptr).fullscreen.is_fullscreen() {
                    return LRESULT(HTCLIENT as isize);
                }
                let sx = (lparam.0 & 0xffff) as i16 as i32;
                let sy = ((lparam.0 >> 16) & 0xffff) as i16 as i32;

                let is_zoomed = IsZoomed(hwnd).as_bool();
                if !is_zoomed {
                    let mut rect = RECT::default();
                    if GetWindowRect(hwnd, &mut rect).is_ok() {
                        const BORDER: i32 = 6;
                        let on_left = sx < rect.left + BORDER;
                        let on_right = sx >= rect.right - BORDER;
                        let on_top = sy < rect.top + BORDER;
                        let on_bottom = sy >= rect.bottom - BORDER;

                        if on_top && on_left {
                            return LRESULT(HTTOPLEFT as isize);
                        }
                        if on_top && on_right {
                            return LRESULT(HTTOPRIGHT as isize);
                        }
                        if on_bottom && on_left {
                            return LRESULT(HTBOTTOMLEFT as isize);
                        }
                        if on_bottom && on_right {
                            return LRESULT(HTBOTTOMRIGHT as isize);
                        }
                        if on_top {
                            return LRESULT(HTTOP as isize);
                        }
                        if on_bottom {
                            return LRESULT(HTBOTTOM as isize);
                        }
                        if on_left {
                            return LRESULT(HTLEFT as isize);
                        }
                        if on_right {
                            return LRESULT(HTRIGHT as isize);
                        }
                    }
                }
                LRESULT(HTCLIENT as isize)
            }
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let hdc = BeginPaint(hwnd, &mut ps);
                if !ptr.is_null() {
                    let ctx = &*ptr;
                    let (left, top, _, _) = ctx.current_webview_rect();
                    // Clear only exposed page pixels. The tab strip and toolbar are
                    // presented from the back buffer without an intermediate erase.
                    let page = RECT {
                        left: ps.rcPaint.left.max(left),
                        top: ps.rcPaint.top.max(top),
                        ..ps.rcPaint
                    };
                    if page.right > page.left && page.bottom > page.top {
                        let brush = CreateSolidBrush(ctx.theme.window_bg);
                        windows::Win32::Graphics::Gdi::FillRect(hdc, &page, brush);
                        if let (Some(engine),Ok(tabs)) = (ctx.webview.as_deref(),ctx.tab_manager.try_borrow()) {
                            if let Some(tab) = tabs.get_active_tab() {
                                if !engine.has_tab_view(tab.id) {
                                    let pending = match engine {
                                        BrowserEngine::WebView2(view) => view.is_pending(tab.id),
                                        _ => tab.page_issue.is_none(),
                                    };
                                    let (_,_,w,h)=ctx.current_webview_rect();
                                    surface::restore_card(hdc, surface::rect(left,top,w,h), tab, pending, ctx.theme.is_dark);
                                }
                            }
                        }
                        let _ = DeleteObject(brush);
                    }
                    if ps.rcPaint.top < top || ps.rcPaint.left < left {
                        if let Some(ref chrome) = ctx.chrome {
                            let tabs = ctx.tab_manager.borrow();
                            chrome.render(hdc, &ctx.layout, tabs.tabs(), tabs.active_tab_id(), IsZoomed(hwnd).as_bool(), ps.rcPaint);
                        }
                    }
                }
                if !ptr.is_null()&&!(*ptr).fullscreen.is_fullscreen(){
                    use windows::Win32::Graphics::Gdi::*;
                    let ctx=&*ptr;
                    ctx.draw_tools(hdc);
                    if let Some(items)=&ctx.bookmark_bar{
                        let (left,bottom,w,_)=ctx.current_webview_rect();
                        let mut r=RECT{left,top:bottom-30,right:left+w,bottom};
                        let brush=CreateSolidBrush(ctx.theme.omnibox_bg);
                        FillRect(hdc,&r,brush);let _=DeleteObject(brush);
                        SetTextColor(hdc,ctx.theme.omnibox_text);SetBkMode(hdc,TRANSPARENT);
                        let old=SelectObject(hdc,GetStockObject(DEFAULT_GUI_FONT));
                        for i in 0..(w/140).max(1) as usize{
                            let mark=items.get(i).filter(|_|i+1<(w/140).max(1)as usize);
                            let title=mark.map(|b|if b.is_folder{format!("▸ {}",b.title)}else{b.title.clone()}).unwrap_or_else(||"All bookmarks…".into());
                            let mut label:Vec<_>=title.encode_utf16().collect();
                            r.left=left+i as i32*140+8;r.right=(r.left+124).min(left+w);if mark.is_some_and(|b|crate::ui::favicon::cached(hwnd,hdc,&b.url,r.left,bottom-23)){r.left+=21;}
                            DrawTextW(hdc,&mut label,&mut r,DT_VCENTER|DT_LEFT|DT_SINGLELINE|DT_END_ELLIPSIS|DT_NOPREFIX);
                            if i>=items.len(){break}
                        }
                        SelectObject(hdc,old);
                    }
                }
                let _ = EndPaint(hwnd, &ps);
                LRESULT(0)
            }
            WM_ENTERSIZEMOVE => {
                if !ptr.is_null() {
                    (*ptr).is_interactive_resizing = true;
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_EXITSIZEMOVE => {
                if !ptr.is_null() {
                    (*ptr).is_interactive_resizing = false;
                    tools::workspace::resized(hwnd,ptr);
                    let mut rect = RECT::default();
                    if GetClientRect(hwnd, &mut rect).is_ok() {
                        let width = rect.right - rect.left;
                        let height = rect.bottom - rect.top;
                        let orient = (*ptr).layout.orientation;
                        (*ptr).layout = BrowserLayout{window_width:width.max(400),window_height:height.max(200),orientation:orient,..(*ptr).layout};
                        (*ptr).relayout(hwnd, false);
                    }
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_SIZE => {
                if !ptr.is_null() {
                    let mut rect = RECT::default();
                    if GetClientRect(hwnd, &mut rect).is_ok() {
                        let width = rect.right - rect.left;
                        let height = rect.bottom - rect.top;
                        let orient = (*ptr).layout.orientation;
                        (*ptr).layout = BrowserLayout{window_width:width.max(400),window_height:height.max(200),orientation:orient,..(*ptr).layout};

                        let is_fs = (*ptr).fullscreen.is_fullscreen();
                        let tab_count = (*ptr).tab_manager.borrow().tab_count();

                        if let Some(ref chrome) = (*ptr).chrome {
                            if is_fs {
                                chrome.set_omnibox_visible(false);
                            } else {
                                chrome.set_omnibox_visible(true);
                                chrome.layout_controls(&(*ptr).layout, tab_count);
                            }
                        }

                        // Throttle webview bounds updates during interactive dragging to prevent GPU swapchain stalls
                        let should_update_webview = if (*ptr).is_interactive_resizing {
                            let now = std::time::Instant::now();
                            let elapsed = (*ptr).last_resize_time.map(|t| now.duration_since(t)).unwrap_or(std::time::Duration::from_millis(50));
                            if elapsed >= std::time::Duration::from_millis(16) {
                                (*ptr).last_resize_time = Some(now);
                                true
                            } else {
                                false
                            }
                        } else {
                            true
                        };

                        if should_update_webview {
                            if let Some(ref webview) = (*ptr).webview {
                                let (wx, wy, ww, wh) = (*ptr).current_webview_rect();
                                let _ = webview.set_bounds(wx, wy, ww, wh);
                                webview.notify_parent_position_changed();
                            }
                        }

                        let _ = InvalidateRect(hwnd, None, false);
                    }
                }
                LRESULT(0)
            }
            WM_MOVE => {
                if !ptr.is_null() {
                    if let Some(ref webview) = (*ptr).webview {
                        webview.notify_parent_position_changed();
                    }
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_MOUSEMOVE => {
                if !ptr.is_null()&&(*ptr).gesture.is_some(){
                    let point=(lparam.0 as i16 as i32,(lparam.0>>16) as i16 as i32);
                    let path=&mut (*ptr).gesture_path;
                    if path.len()<512&&path.last().is_none_or(|&(x,y)|(x-point.0).abs()+(y-point.1).abs()>=4){path.push(point)}
                }
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                let _ = TrackMouseEvent(&mut tme);

                if !ptr.is_null() {
                    if (*ptr).fullscreen.is_fullscreen() {
                        return LRESULT(0);
                    }
                    let x = (lparam.0 & 0xffff) as i16 as i32;
                    let y = ((lparam.0 >> 16) & 0xffff) as i16 as i32;

                    if (*ptr).layout.appearance.auto_hide && x<48 && matches!((*ptr).layout.orientation,crate::ui::TabOrientation::Vertical{collapsed:true}){
                        (*ptr).layout.orientation=crate::ui::TabOrientation::Vertical{collapsed:false};
                        (*ptr).relayout(hwnd,false);
                    }
                    let tool=(*ptr).tool_at(x,y);
                    if tool!=(*ptr).rail_hover{
                        (*ptr).rail_hover=tool;
                        let layout=(*ptr).layout;
                        let rect=RECT{left:layout.window_width-(*ptr).tools_width(),right:layout.window_width,top:layout.toolbar_y()+40,bottom:layout.window_height};
                        let _=InvalidateRect(hwnd,Some(&rect),false);
                    }
                    // Tab Drag and Drop handling
                    if let Some(from_idx) = (*ptr).drag_tab_idx {
                        let is_vertical = matches!((*ptr).layout.orientation, crate::ui::layout::TabOrientation::Vertical { .. });
                        let delta = if is_vertical {
                            (y - (*ptr).drag_start_y).abs()
                        } else {
                            (x - (*ptr).drag_start_x).abs()
                        };
                        if delta > 6 || (x-(*ptr).drag_start_x).abs()>12 || (y-(*ptr).drag_start_y).abs()>12 || (*ptr).is_dragging_tab {
                            (*ptr).is_dragging_tab = true;
                            let tabs = (*ptr).tab_manager.borrow();
                            let pinned_count = tabs.pinned_tab_count();
                            let is_source_pinned = from_idx < pinned_count;

                            let mut insert_idx = from_idx;
                            if is_vertical {
                                let vrects = (*ptr).layout.visible_vertical(tabs.tabs());
                                for (i, (_tx, ty, _tw, th)) in vrects.iter().enumerate() {
                                    let mid = ty + th / 2;
                                    if y < mid {
                                        insert_idx = i;
                                        break;
                                    } else {
                                        insert_idx = i + 1;
                                    }
                                }
                            } else {
                                let tab_rects = (*ptr).layout.calculate_tab_rects_for_tabs(tabs.tabs());
                                for (i, (tx, _ty, tw, _th)) in tab_rects.iter().enumerate() {
                                    let mid = tx + tw / 2;
                                    if x < mid {
                                        insert_idx = i;
                                        break;
                                    } else {
                                        insert_idx = i + 1;
                                    }
                                }
                            }

                            if is_source_pinned {
                                if insert_idx > pinned_count {
                                    insert_idx = pinned_count;
                                }
                            } else {
                                if insert_idx < pinned_count {
                                    insert_idx = pinned_count;
                                }
                            }

                            if let Some(ref mut chrome) = (*ptr).chrome {
                                chrome.drag_source_idx = Some(from_idx);
                                chrome.drag_insert_idx = Some(insert_idx);
                            }
                            (*ptr).invalidate_chrome(hwnd);
                            return LRESULT(0);
                        }
                    }

                    if let Some(ref mut chrome) = (*ptr).chrome {
                        let tabs = (*ptr).tab_manager.borrow();
                        let hit = chrome.hit_test(x, y, &(*ptr).layout, tabs.tabs());

                        // Tab Hover Preview timer
                        if let ChromeHitResult::Tab(tab_id) = hit {
                            if (*ptr).hovered_tab_id != Some(tab_id) {
                                tab_peek::hide(ptr);
                                (*ptr).hovered_tab_id = Some(tab_id);
                                let _ = SetTimer(hwnd, IDT_TAB_HOVER_PREVIEW, 450, None);
                                (*ptr).hover_timer_active = true;
                            }
                        } else if (*ptr).hovered_tab_id.is_some() {
                            tab_peek::hide(ptr);
                            let _ = KillTimer(hwnd, IDT_TAB_HOVER_PREVIEW);
                            (*ptr).hover_timer_active = false;
                            (*ptr).hovered_tab_id = None;
                        }

                        if chrome.update_hover(hit) {
                            (*ptr).invalidate_chrome(hwnd);
                        }
                    }
                }
                LRESULT(0)
            }
            WM_MOUSELEAVE => {
                if !ptr.is_null() {
                    if (*ptr).layout.appearance.auto_hide && !(*ptr).is_dragging_tab && matches!((*ptr).layout.orientation,crate::ui::TabOrientation::Vertical{collapsed:false}){
                        (*ptr).layout.orientation=crate::ui::TabOrientation::Vertical{collapsed:true};
                        (*ptr).relayout(hwnd,false);
                    }
                    if (*ptr).hovered_tab_id.is_some() {
                        tab_peek::hide(ptr);
                        let _ = KillTimer(hwnd, IDT_TAB_HOVER_PREVIEW);
                        (*ptr).hover_timer_active = false;
                        (*ptr).hovered_tab_id = None;
                    }
                    if let Some(ref mut chrome) = (*ptr).chrome {
                        if chrome.update_hover(ChromeHitResult::None) {
                            (*ptr).invalidate_chrome(hwnd);
                        }
                    }
                }
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                if !ptr.is_null() {
                    tab_peek::hide(ptr);
                    let _=KillTimer(hwnd,IDT_TAB_HOVER_PREVIEW);
                    (*ptr).hovered_tab_id=None;
                    if (*ptr).fullscreen.is_fullscreen() {
                        return LRESULT(0);
                    }
                    let x = (lparam.0 & 0xffff) as i16 as i32;
                    let y = ((lparam.0 >> 16) & 0xffff) as i16 as i32;

                    if let Some(n)=(*ptr).tool_at(x,y){Self::rail_action(hwnd,ptr,n);return LRESULT(0)}
                    if let Some(items)=&(*ptr).bookmark_bar{
                        let (left,bottom,w,_)=(*ptr).current_webview_rect();
                        if x>=left&&y>=bottom-30&&y<bottom{
                            let i=((x-left)/140)as usize;
                            let mark=items.get(i).filter(|_|i+1<(w/140).max(1) as usize).cloned();
                            let url=if let Some(folder)=mark.filter(|b|b.is_folder){
                                let entries=crate::storage::db::shared_db().ok().and_then(|db|crate::storage::BookmarkManager::new(db).get_bookmarks(Some(folder.id)).ok()).unwrap_or_default().into_iter().filter(|e|!e.is_folder&&crate::app::application::valid_launch_url(&e.url)).collect::<Vec<_>>();
                                let mut labels=vec!["Manage bookmarks".to_owned()];labels.extend(entries.iter().map(|e|tools::menu_text(&e.title)));
                                let n=Self::choose(hwnd,&tools::menu_text(&folder.title),&labels);
                                if n==0||GetWindowLongPtrW(hwnd,GWLP_USERDATA)!=ptr as isize{return LRESULT(0)}
                                entries.get(n.wrapping_sub(2)).map(|e|e.url.clone()).unwrap_or_else(||"nexora://bookmarks".into())
                            }else{items.get(i).filter(|_|i+1<(w/140).max(1)as usize).map(|b|b.url.clone()).unwrap_or_else(||"nexora://bookmarks".into())};
                            let private=(*ptr).tab_manager.borrow().get_active_tab().is_some_and(|t|t.is_private);
                            Self::open_tab_at(hwnd,ptr,private,url);
                            return LRESULT(0)
                        }
                    }
                    let hit = if let Some(ref chrome) = (*ptr).chrome {
                        let tabs = (*ptr).tab_manager.borrow();
                        chrome.hit_test(x, y, &(*ptr).layout, tabs.tabs())
                    } else {
                        ChromeHitResult::None
                    };

                    match hit {
                        ChromeHitResult::BrandLogo => {
                            let homepage = (*ptr).homepage.clone();
                            let title = if homepage == "nexora://home" || homepage == "nexora://newtab" {
                                "Nexora Home"
                            } else {
                                "New Tab"
                            };
                            let full_title = format!("{} - Nexora", title);
                            let wide_title: Vec<u16> = full_title.encode_utf16().chain(std::iter::once(0)).collect();
                            let _ = windows::Win32::UI::WindowsAndMessaging::SetWindowTextW(
                                hwnd,
                                windows::core::PCWSTR(wide_title.as_ptr()),
                            );

                            let mut tabs = (*ptr).tab_manager.borrow_mut();
                            if let Some(active) = tabs.get_active_tab_mut() {
                                active.url = homepage.clone();
                                active.title = title.to_string();
                            }
                            drop(tabs);

                            if let Some(ref mut chrome) = (*ptr).chrome {
                                chrome.set_omnibox_text(&homepage);
                                chrome.set_is_bookmarked(false);
                            }

                            if let Some(ref webview) = (*ptr).webview {
                                let _ = webview.navigate(&homepage);
                            }

                            let _ = InvalidateRect(hwnd, None, false);
                        }
                        ChromeHitResult::ToggleSidebar => {
                            if let crate::ui::layout::TabOrientation::Vertical { collapsed } = (*ptr).layout.orientation {
                                let next_collapsed = !collapsed;
                                (*ptr).layout.orientation = crate::ui::layout::TabOrientation::Vertical { collapsed: next_collapsed };
                                if let Ok(paths) = crate::app::application::ApplicationPaths::resolve() {
                                    let mut cfg = crate::app::config::NexoraConfig::load_or_default(&paths.app_data_dir);
                                    cfg.vertical_tabs = true;
                                    cfg.vertical_tabs_collapsed = next_collapsed;
                                    let _ = cfg.save(&paths.app_data_dir);
                                }
                                (*ptr).relayout(hwnd, true);
                            }
                        }
                        ChromeHitResult::CaptionMinimize => {
                            let _ = ShowWindow(hwnd, SW_MINIMIZE);
                        }
                        ChromeHitResult::CaptionMaximize => {
                            let is_zoomed = IsZoomed(hwnd).as_bool();
                            if is_zoomed {
                                let _ = ShowWindow(hwnd, SW_RESTORE);
                            } else {
                                let _ = ShowWindow(hwnd, SW_MAXIMIZE);
                            }
                            let _ = InvalidateRect(hwnd, None, false);
                        }
                        ChromeHitResult::CaptionClose => {
                            let _ = SendMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
                        }
                        ChromeHitResult::TitleBarDrag => {
                            let _ = ReleaseCapture();
                            let _ = SendMessageW(
                                hwnd,
                                WM_NCLBUTTONDOWN,
                                WPARAM(HTCAPTION as usize),
                                LPARAM(0),
                            );
                        }
                        ChromeHitResult::BtnBack => {
                            Self::action_go_back(hwnd, ptr);
                        }
                        ChromeHitResult::BtnForward => {
                            Self::action_go_forward(hwnd, ptr);
                        }
                        ChromeHitResult::BtnReload => {
                            Self::action_reload(hwnd, ptr);
                        }
                        ChromeHitResult::PrivateTab => Self::action_open_tab(hwnd,ptr,true),
                        ChromeHitResult::Stats => Self::tasks(hwnd,ptr),
                        ChromeHitResult::Downloads => {
                            if !matches!((*ptr).webview.as_deref(),Some(BrowserEngine::WebView2(e)) if e.download_popover()){
                                Self::open_tab_at(hwnd,ptr,false,"nexora://downloads".into());
                            }
                        }
                        ChromeHitResult::BtnHome => {
                            let homepage = (*ptr).homepage.clone();
                            let title = if homepage == "nexora://home" || homepage == "nexora://newtab" {
                                "Nexora Home"
                            } else {
                                "Home"
                            };
                            let mut tabs = (*ptr).tab_manager.borrow_mut();
                            if let Some(active) = tabs.get_active_tab_mut() {
                                let active_id = active.id;
                                active.url = homepage.clone();
                                active.title = title.to_string();
                                active.push_history(&homepage);
                                drop(tabs);
                                if !homepage.starts_with("nexora://") {
                                    (*ptr).start_loader_timer(hwnd);
                                } else {
                                    (*ptr).reset_loader(hwnd);
                                }
                                if let Some(ref webview) = (*ptr).webview {
                                    let _ = webview.navigate_tab(active_id, &homepage);
                                }
                                if let Some(ref chrome) = (*ptr).chrome {
                                    chrome.set_omnibox_text(&homepage);
                                }
                                let _ = InvalidateRect(hwnd, None, false);
                            }
                        }
                        ChromeHitResult::BtnBookmark => {
                            let tabs = (*ptr).tab_manager.borrow();
                            let (current_url, current_title) = if let Some(active) = tabs.get_active_tab().filter(|t|!t.is_private) {
                                (active.url.clone(), active.title.clone())
                            } else {
                                (String::new(), String::new())
                            };
                            drop(tabs);

                            if !current_url.is_empty() && !current_url.starts_with("nexora://") && current_url != "about:blank" {
                                if let Ok(conn) = crate::storage::db::shared_db() {
                                    let bm_mgr = crate::storage::BookmarkManager::new(conn);
                                    BOOKMARK_REV.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                                    let is_bm = bm_mgr.is_bookmarked(&current_url).unwrap_or(false);
                                    if is_bm {
                                        let _ = bm_mgr.delete_bookmark_by_url(&current_url); (*ptr).refresh_bar(hwnd);
                                        if let Some(ref mut chrome) = (*ptr).chrome {
                                            chrome.set_is_bookmarked(false);
                                        }
                                        log::info!("Toggled bookmark OFF: {}", current_url);
                                    } else {
                                        let _ = bm_mgr.add_bookmark(&current_title, &current_url, None); (*ptr).refresh_bar(hwnd);
                                        if let Some(ref mut chrome) = (*ptr).chrome {
                                            chrome.set_is_bookmarked(true);
                                        }
                                        log::info!("Toggled bookmark ON: {} ({})", current_title, current_url);
                                    }
                                    let _ = InvalidateRect(hwnd, None, false);
                                }
                            }
                        }
                        ChromeHitResult::BtnMenu => {
                            let menu_rect = (*ptr).layout.menu_button_rect();
                            let mut pt = POINT {
                                x: menu_rect.0,
                                y: menu_rect.1 + menu_rect.3,
                            };
                            let _ = ClientToScreen(hwnd, &mut pt);

                            {
                                let cmd=surface::menu(hwnd,pt.x+menu_rect.2,pt.y,(*ptr).private_window,(*ptr).update_service.ready().is_some());
                                if GetWindowLongPtrW(hwnd,GWLP_USERDATA)!=ptr as isize{return LRESULT(0)}
                                match cmd {
                                    5027 => {let _=tools::palette::open(hwnd);}
                                    5035 => tools::workspace::timeline(hwnd,ptr),
                                    5038 => Self::profiles_menu(hwnd,ptr),
                                    5037 => Self::shields(hwnd,ptr),
                                    5059 => {let svc=&(*ptr).update_service;svc.request("relaunch_update",svc.ready().as_deref());}
                                    5036 => Self::toggle_media_sidebar(hwnd,ptr),
                                    5034 => Self::bindings_menu(hwnd,ptr),
                                    5033 => tools::workspace::panes(hwnd,ptr),
                                    5032 => Self::toggle_tools(hwnd,ptr),
                                    5031 => Self::tab_layout(hwnd,ptr),
                                    5030 => Self::customize(hwnd,ptr),
                                    5028 => Self::open_tab_at(hwnd,ptr,(*ptr).private_window,"nexora://downloads".into()),
                                    IDM_NEW_TAB => {
                                        Self::action_open_tab(hwnd, ptr, false);
                                    }
                                    IDM_NEW_PRIVATE_TAB => {
                                        Self::action_open_tab(hwnd, ptr, true);
                                    }
                                    IDM_BOOKMARKS => {
                                        if let Some(ref webview) = (*ptr).webview {
                                            let _ = webview.navigate("nexora://bookmarks");
                                        }
                                        if let Some(ref chrome) = (*ptr).chrome {
                                            chrome.set_omnibox_text("nexora://bookmarks");
                                        }
                                        let mut tabs = (*ptr).tab_manager.borrow_mut();
                                        if let Some(active) = tabs.get_active_tab_mut() {
                                            active.url = "nexora://bookmarks".to_string();
                                            active.title = "Bookmarks - Nexora".to_string();
                                        }
                                        drop(tabs);
                                        let wide_title: Vec<u16> = "Bookmarks - Nexora".encode_utf16().chain(std::iter::once(0)).collect();
                                        let _ = windows::Win32::UI::WindowsAndMessaging::SetWindowTextW(
                                            hwnd,
                                            windows::core::PCWSTR(wide_title.as_ptr()),
                                        );
                                        let _ = InvalidateRect(hwnd, None, false);
                                    }
                                    IDM_HISTORY => {
                                        if let Some(ref webview) = (*ptr).webview {
                                            let _ = webview.navigate("nexora://history");
                                        }
                                        if let Some(ref chrome) = (*ptr).chrome {
                                            chrome.set_omnibox_text("nexora://history");
                                        }
                                        let mut tabs = (*ptr).tab_manager.borrow_mut();
                                        if let Some(active) = tabs.get_active_tab_mut() {
                                            active.url = "nexora://history".to_string();
                                            active.title = "History - Nexora".to_string();
                                        }
                                        drop(tabs);
                                        let wide_title: Vec<u16> = "History - Nexora".encode_utf16().chain(std::iter::once(0)).collect();
                                        let _ = windows::Win32::UI::WindowsAndMessaging::SetWindowTextW(
                                            hwnd,
                                            windows::core::PCWSTR(wide_title.as_ptr()),
                                        );
                                        let _ = InvalidateRect(hwnd, None, false);
                                    }
                                    IDM_SETTINGS => {
                                        if let Some(ref webview) = (*ptr).webview {
                                            let _ = webview.navigate("nexora://settings");
                                        }
                                        if let Some(ref chrome) = (*ptr).chrome {
                                            chrome.set_omnibox_text("nexora://settings");
                                        }
                                        let mut tabs = (*ptr).tab_manager.borrow_mut();
                                        if let Some(active) = tabs.get_active_tab_mut() {
                                            active.url = "nexora://settings".to_string();
                                            active.title = "Settings - Nexora".to_string();
                                        }
                                        drop(tabs);
                                        let wide_title: Vec<u16> = "Settings - Nexora".encode_utf16().chain(std::iter::once(0)).collect();
                                        let _ = windows::Win32::UI::WindowsAndMessaging::SetWindowTextW(
                                            hwnd,
                                            windows::core::PCWSTR(wide_title.as_ptr()),
                                        );
                                        let _ = InvalidateRect(hwnd, None, false);
                                    }
                                    5020 => Self::tasks(hwnd, ptr),
                                    5021 => Self::profiles(hwnd, ptr),
                                    5022 => Self::media_controls(hwnd, ptr),
                                    5023 => Self::engines(hwnd, ptr),
                                    5024 => Self::permission_center(hwnd, ptr),
                                    5025 => Self::recent(hwnd, ptr),
                                    5026 => Self::workspaces(hwnd, ptr),
                                    IDM_DIAGNOSTICS => {
                                        if let Some(ref webview) = (*ptr).webview {
                                            let _ = webview.navigate("nexora://diagnostics");
                                        }
                                        if let Some(ref chrome) = (*ptr).chrome {
                                            chrome.set_omnibox_text("nexora://diagnostics");
                                        }
                                        let mut tabs = (*ptr).tab_manager.borrow_mut();
                                        if let Some(active) = tabs.get_active_tab_mut() {
                                            active.url = "nexora://diagnostics".to_string();
                                            active.title = "Diagnostics - Nexora".to_string();
                                        }
                                        drop(tabs);
                                        let wide_title: Vec<u16> = "Diagnostics - Nexora".encode_utf16().chain(std::iter::once(0)).collect();
                                        let _ = windows::Win32::UI::WindowsAndMessaging::SetWindowTextW(
                                            hwnd,
                                            windows::core::PCWSTR(wide_title.as_ptr()),
                                        );
                                        let _ = InvalidateRect(hwnd, None, false);
                                    }
                                    IDM_EXIT => {
                                        let _ = SendMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
                                    }
                                    _ => {}
                                }
                            }
                        }
                        ChromeHitResult::Tab(id) => {
                            let (wx, wy, w, h) = (*ptr).current_webview_rect();
                            let bounds = RECT { left: wx, top: wy, right: wx + w, bottom: wy + h };

                            // Setup drag start parameters using actual mouse coordinates
                            {
                                let tabs = (*ptr).tab_manager.borrow();
                                if let Some(idx) = tabs.tabs().iter().position(|t| t.id == id) {
                                    (*ptr).drag_start_x = x;
                                    (*ptr).drag_start_y = y;
                                    (*ptr).drag_tab_idx = Some(idx);
                                    (*ptr).is_dragging_tab = false;
                                    let _ = SetCapture(hwnd);
                                }
                            }

                            let tabs = (*ptr).tab_manager.borrow();
                            let current_active = tabs.active_tab_id();
                            if current_active == Some(id) {
                                drop(tabs);
                                if let Some(ref webview) = (*ptr).webview {
                                    Self::activate_tab(hwnd, webview, id, bounds);
                                }
                                return LRESULT(0);
                            }
                            drop(tabs);
                            Self::select_tab(hwnd, ptr, id);
                        }
                        ChromeHitResult::TabAudio(id) => {
                            let mut tabs = (*ptr).tab_manager.borrow_mut();
                            let new_mute = tabs.toggle_tab_mute(id);
                            drop(tabs);

                            if let (Some(ref webview), Some(m)) = (&(*ptr).webview, new_mute) {
                                webview.set_tab_muted(id, m);
                            }
                            let _ = InvalidateRect(hwnd, None, false);
                        }
                        ChromeHitResult::BtnShield => {
                            Self::site_panel(hwnd, ptr);
                        }
                        ChromeHitResult::TabClose(id) => {
                            Self::close_tabs(hwnd,ptr,id,IDM_TAB_CLOSE_TAB);
                            return LRESULT(0);
                        }
                        ChromeHitResult::NewTab => Self::action_open_tab(hwnd,ptr,false),
                        ChromeHitResult::None => {}
                    }
                }
                LRESULT(0)
            }
            WM_LBUTTONUP => {
                if !ptr.is_null() {
                    let _ = ReleaseCapture();
                    if (*ptr).is_dragging_tab {
                        let from_opt = (*ptr).drag_tab_idx;
                        let to_opt = (*ptr).chrome.as_ref().and_then(|c| c.drag_insert_idx);

                        if let (Some(from), Some(to)) = (from_opt, to_opt) {
                            let x=lparam.0 as i16 as i32;
                            let y=(lparam.0>>16) as i16 as i32;
                            let (left,top,width,height)=(*ptr).current_webview_rect();
                            let mut client=RECT::default();let _=GetClientRect(hwnd,&mut client);
                            if (x<0||y<0||x>=client.right||y>=client.bottom)&&!(*ptr).private_window{
                                use windows::Win32::UI::WindowsAndMessaging::{GetAncestor,WindowFromPoint,GA_ROOT};
                                let mut point=POINT{x,y};let _=ClientToScreen(hwnd,&mut point);
                                let target=private_window::target(GetAncestor(WindowFromPoint(point),GA_ROOT));
                                let id=(*ptr).tab_manager.borrow().tabs().get(from).map(|t|t.id);
                                (*ptr).is_dragging_tab=false;(*ptr).drag_tab_idx=None;
                                if let Some(id)=id{private_window::move_to_window(hwnd,ptr,id,target);}
                                if GetWindowLongPtrW(hwnd,GWLP_USERDATA)!=ptr as isize{return LRESULT(0)}
                            }else if x>=left && x<left+width && y>=top && y<top+height && !(*ptr).private_window && (*ptr).parent_pane.is_none() {
                                let url=(*ptr).tab_manager.borrow().tabs().get(from).filter(|t|!t.is_private&&crate::app::application::valid_launch_url(&t.url)).map(|t|t.url.clone());
                                if let Some(url)=url{
                                    if Self::choose(hwnd,"Open a copy in a new pane? Unsaved edits stay in the original.",&["Open pane".into(),"Cancel".into()])==1{
                                        tools::workspace::split(hwnd,ptr,&url);
                                    }
                                }
                            }else{
                                (*ptr).tab_manager.borrow_mut().move_tab(from, if to>from {to-1}else{to});
                            }
                        }

                        (*ptr).is_dragging_tab = false;
                        (*ptr).drag_tab_idx = None;
                        if let Some(ref mut chrome) = (*ptr).chrome {
                            chrome.drag_source_idx = None;
                            chrome.drag_insert_idx = None;
                        }
                        let _ = InvalidateRect(hwnd, None, false);
                    } else {
                        (*ptr).drag_tab_idx = None;
                    }
                }
                LRESULT(0)
            }
            windows::Win32::UI::WindowsAndMessaging::WM_RBUTTONDOWN if !ptr.is_null() && (*ptr).bindings.gestures && !(*ptr).fullscreen.is_fullscreen()=>{
                (*ptr).gesture_path.clear();
                (*ptr).gesture=Some((lparam.0 as i16 as i32,(lparam.0>>16) as i16 as i32));
                let _=SetCapture(hwnd);
                LRESULT(0)
            }
            windows::Win32::UI::WindowsAndMessaging::WM_CAPTURECHANGED if !ptr.is_null()=>{
                (*ptr).gesture=None;
                LRESULT(0)
            }
            WM_RBUTTONUP => {
                if !ptr.is_null(){
                    if let Some((sx,sy))=(*ptr).gesture.take(){
                        let looped=bindings::circle(&(*ptr).gesture_path);
                        let _=ReleaseCapture();
                        if looped{Self::reopen(hwnd,ptr,true);return LRESULT(0)}
                        let dx=lparam.0 as i16 as i32-sx;let dy=(lparam.0>>16) as i16 as i32-sy;
                        if dx.abs().max(dy.abs())>=42 {
                            let slot=if dx.abs()>dy.abs(){if dx<0{9}else{10}}else if dy<0{11}else{12};
                            let cmd=(*ptr).bindings.actions[slot];
                            if cmd!=0 {let _=SendMessageW(hwnd,WM_TOOL_SHORTCUT,WPARAM(cmd),LPARAM(0));}
                            return LRESULT(0)
                        }
                    }
                }
                if !ptr.is_null() {
                    if (*ptr).fullscreen.is_fullscreen() {
                        return LRESULT(0);
                    }
                    let x = (lparam.0 & 0xffff) as i16 as i32;
                    let y = ((lparam.0 >> 16) & 0xffff) as i16 as i32;
                    let hit = if let Some(ref chrome) = (*ptr).chrome {
                        let tabs = (*ptr).tab_manager.borrow();
                        chrome.hit_test(x, y, &(*ptr).layout, tabs.tabs())
                    } else {
                        ChromeHitResult::None
                    };

                    if let ChromeHitResult::Tab(target_tab_id) = hit {
                        Self::show_tab_context_menu(hwnd, ptr, target_tab_id, x, y);
                    } else {
                        let choice=Self::picker(hwnd,"Browser tools",&["Page actions".into(),"Search tabs".into(),"Customize toolbar".into(),"Tab layout".into(),"Keyboard shortcuts".into()],"\u{e713}",&["\u{e774}","\u{e721}","\u{e790}","\u{e8a9}","\u{e765}"],&[2]);
                        if GetWindowLongPtrW(hwnd,GWLP_USERDATA)!=ptr as isize{return LRESULT(0)}
                        match choice{1=>Self::page_actions(hwnd,ptr),2=>{let _=tools::palette::open(hwnd);},3=>Self::customize(hwnd,ptr),4=>Self::tab_layout(hwnd,ptr),5=>Self::bindings_menu(hwnd,ptr),_=>{}}
                    }
                }
                LRESULT(0)
            }
            WM_MOUSEWHEEL => {
                if !ptr.is_null() {
                    if (*ptr).layout.vertical_sidebar_width()>0 && wparam.0&8==0 {
                        let mut pt=POINT{x:lparam.0 as i16 as i32,y:(lparam.0>>16) as i16 as i32};
                        let _=windows::Win32::Graphics::Gdi::ScreenToClient(hwnd,&mut pt);
                        if pt.x>=0 && pt.x<(*ptr).layout.vertical_sidebar_width(){
                            let count=(*ptr).tab_manager.borrow().tabs().iter().filter(|t|!t.hidden_in_strip()).count();
                            let slots=(((*ptr).layout.window_height-90)/40).max(1) as usize;
                            let offset=(*ptr).layout.vertical_offset;
                            (*ptr).layout.vertical_offset=(if (wparam.0>>16) as i16>0{offset.saturating_sub(2)}else{offset+2}).min(count.saturating_sub(slots));
                            (*ptr).invalidate_chrome(hwnd);return LRESULT(0)
                        }
                    }
                    let ctrl_pressed = (GetKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0;
                    if ctrl_pressed {
                        let delta = ((wparam.0 >> 16) & 0xffff) as i16;
                        if delta > 0 {
                            Self::apply_zoom_step(hwnd, ptr, true);
                        } else if delta < 0 {
                            Self::apply_zoom_step(hwnd, ptr, false);
                        }
                        return LRESULT(0);
                    }
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_LBUTTONDBLCLK => {
                if !ptr.is_null() {
                    if (*ptr).fullscreen.is_fullscreen() {
                        return LRESULT(0);
                    }
                    let x = (lparam.0 & 0xffff) as i16 as i32;
                    let y = ((lparam.0 >> 16) & 0xffff) as i16 as i32;

                    if y <= (*ptr).layout.caption_height() {
                        let hit = if let Some(ref chrome) = (*ptr).chrome {
                            let tabs = (*ptr).tab_manager.borrow();
                            chrome.hit_test(x, y, &(*ptr).layout, tabs.tabs())
                        } else {
                            ChromeHitResult::None
                        };

                        let is_horizontal = matches!((*ptr).layout.orientation, crate::ui::layout::TabOrientation::Horizontal);
                        if hit == ChromeHitResult::TitleBarDrag || (is_horizontal && hit == ChromeHitResult::None) {
                            let is_zoomed = IsZoomed(hwnd).as_bool();
                            if is_zoomed {
                                let _ = ShowWindow(hwnd, SW_RESTORE);
                            } else {
                                let _ = ShowWindow(hwnd, SW_MAXIMIZE);
                            }
                            let _ = InvalidateRect(hwnd, None, false);
                        }
                    }
                }
                LRESULT(0)
            }
            WM_KEYDOWN if !ptr.is_null()&&(*ptr).private_window&&wparam.0==0x2e&&windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState(17)<0&&windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState(16)<0=>{
                private_window::close_all(hwnd);LRESULT(0)
            }
            WM_KEYDOWN => {
                if !ptr.is_null() {
                    let ctrl_pressed = (GetKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0;
                    let shift_pressed = (GetKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0;
                    let alt_pressed = (GetKeyState(VK_MENU.0 as i32) as u16 & 0x8000) != 0;
                    let vk = wparam.0 as u16;

                    // 1. F11 Fullscreen Toggle
                    if vk == VK_F11.0 {
                        let orient = (*ptr).layout.orientation;
                        let is_fs = (*ptr).fullscreen.is_fullscreen();
                        if is_fs {
                            let (_, _, w, h) = (*ptr).fullscreen.exit_fullscreen(hwnd);
                            (*ptr).layout = BrowserLayout{window_width:w.max(400),window_height:h.max(200),orientation:orient,..(*ptr).layout};
                            (*ptr).relayout(hwnd, false);
                        } else {
                            if let Some(ref chrome) = (*ptr).chrome {
                                chrome.set_omnibox_visible(false);
                            }
                            let (_, _, w, h) = (*ptr).fullscreen.enter_fullscreen(hwnd);
                            (*ptr).layout = BrowserLayout{window_width:w.max(400),window_height:h.max(200),orientation:orient,..(*ptr).layout};
                            (*ptr).relayout(hwnd, false);
                        }
                        return LRESULT(0);
                    }

                    // 2. Escape: Exit Fullscreen
                    if vk == VK_ESCAPE.0 && (*ptr).fullscreen.is_fullscreen() {
                        let orient = (*ptr).layout.orientation;
                        let (_, _, w, h) = (*ptr).fullscreen.exit_fullscreen(hwnd);
                        (*ptr).layout = BrowserLayout{window_width:w.max(400),window_height:h.max(200),orientation:orient,..(*ptr).layout};
                        (*ptr).relayout(hwnd, false);
                        return LRESULT(0);
                    }

                    // Reader Mode toggle (F9 or Ctrl+Alt+R)
                    if vk == VK_F9.0 || (ctrl_pressed && alt_pressed && (vk == b'R' as u16 || vk == b'r' as u16)) {
                        if let Some(ref webview) = (*ptr).webview {
                            let _ = webview.execute_script(crate::navigation::ReaderMode::EXTRACTOR_SCRIPT);
                        }
                        return LRESULT(0);
                    }

                    // 3. F5 Reload & hardware Browser Back/Forward keys
                    if vk == VK_F5.0 {
                        Self::action_reload(hwnd, ptr);
                        return LRESULT(0);
                    }
                    if vk == 0xA6 /* VK_BROWSER_BACK */ {
                        Self::action_go_back(hwnd, ptr);
                        return LRESULT(0);
                    }
                    if vk == 0xA7 /* VK_BROWSER_FORWARD */ {
                        Self::action_go_forward(hwnd, ptr);
                        return LRESULT(0);
                    }

                    // 4. Alt shortcuts (Back, Forward, Focus Omnibox)
                    if alt_pressed {
                        if vk == VK_LEFT.0 {
                            Self::action_go_back(hwnd, ptr);
                            return LRESULT(0);
                        }
                        if vk == VK_RIGHT.0 {
                            Self::action_go_forward(hwnd, ptr);
                            return LRESULT(0);
                        }
                        if vk == b'D' as u16 || vk == b'd' as u16 {
                            if let Some(ref chrome) = (*ptr).chrome {
                                let _ = SetFocus(chrome.hwnd_omnibox);
                                let _ = SendMessageW(chrome.hwnd_omnibox, EM_SETSEL, WPARAM(0), LPARAM(-1));
                            }
                            return LRESULT(0);
                        }
                    }

                    // 5. Ctrl shortcuts
                    if ctrl_pressed {
                        if vk == VK_TAB.0 {
                            let mut tabs = (*ptr).tab_manager.borrow_mut();
                            let active_id = tabs.active_tab_id().unwrap_or(0);
                            let all_ids: Vec<usize> = tabs.tabs().iter().map(|t| t.id).collect();
                            if !all_ids.is_empty() {
                                let cur_idx = all_ids.iter().position(|&id| id == active_id).unwrap_or(0);
                                let next_idx = if shift_pressed {
                                    if cur_idx == 0 { all_ids.len() - 1 } else { cur_idx - 1 }
                                } else {
                                    (cur_idx + 1) % all_ids.len()
                                };
                                let target_id = all_ids[next_idx];
                                if tabs.switch_tab(target_id) {
                                    if let Some(active) = tabs.get_active_tab() {
                                        let url = active.url.clone();
                                        let title = active.title.clone();
                                        let tab_zoom = active.zoom_factor;
                                        let tab_muted = active.is_muted;
                                        drop(tabs);

                                        let full_title = format!("{} - Nexora", title);
                                        let wide_title: Vec<u16> = full_title.encode_utf16().chain(std::iter::once(0)).collect();
                                        let _ = windows::Win32::UI::WindowsAndMessaging::SetWindowTextW(
                                            hwnd,
                                            windows::core::PCWSTR(wide_title.as_ptr()),
                                        );

                                        let (x, y, w, h) = (*ptr).current_webview_rect();
                                        let bounds = RECT { left: x, top: y, right: x + w, bottom: y + h };
                                        if let Some(ref webview) = (*ptr).webview {
                                            Self::activate_tab(hwnd, webview, target_id, bounds);
                                            let _ = webview.set_tab_zoom(target_id, tab_zoom);
                                            webview.set_tab_muted(target_id, tab_muted);
                                        }
                                        if let Some(ref chrome) = (*ptr).chrome {
                                            chrome.set_omnibox_text(&url);
                                        }
                                        let _ = InvalidateRect(hwnd, None, false);
                                    }
                                }
                            }
                            return LRESULT(0);
                        }

                        match vk as u8 as char {
                            'A' | 'a' if shift_pressed => {let _=tools::palette::open(hwnd);return LRESULT(0)}
                            'K' | 'k' => {
                                let _=tools::palette::open(hwnd);
                                return LRESULT(0);
                            }
                            'J' | 'j' => {
                                if windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState(0x10)<0 {
                                    if let Some(BrowserEngine::WebView2(engine))=(*ptr).webview.as_deref(){
                                        if engine.download_popover(){return LRESULT(0)}
                                    }
                                }
                                if let Some(ref webview) = (*ptr).webview {
                                    let _ = webview.navigate("nexora://downloads");
                                }
                                if let Some(ref chrome) = (*ptr).chrome {
                                    chrome.set_omnibox_text("nexora://downloads");
                                }
                                let mut tabs = (*ptr).tab_manager.borrow_mut();
                                if let Some(active) = tabs.get_active_tab_mut() {
                                    active.url = "nexora://downloads".to_string();
                                    active.title = "Downloads - Nexora".to_string();
                                }
                                let _ = InvalidateRect(hwnd, None, false);
                                return LRESULT(0);
                            }
                            'H' | 'h' => {
                                if let Some(ref webview) = (*ptr).webview {
                                    let _ = webview.navigate("nexora://history");
                                }
                                if let Some(ref chrome) = (*ptr).chrome {
                                    chrome.set_omnibox_text("nexora://history");
                                }
                                let mut tabs = (*ptr).tab_manager.borrow_mut();
                                if let Some(active) = tabs.get_active_tab_mut() {
                                    active.url = "nexora://history".to_string();
                                    active.title = "History - Nexora".to_string();
                                }
                                let _ = InvalidateRect(hwnd, None, false);
                                return LRESULT(0);
                            }
                            'B' | 'b' => {
                                if shift_pressed {
                                    if (*ptr).tab_manager.borrow().get_active_tab().is_none_or(|t|t.is_private){return LRESULT(0)}
                                    let mut rows=vec!["Open Exchange folder".into(),"Export public bookmarks, history, theme and search".into(),"Preview import.json".into(),if (*ptr).bookmark_bar.is_some(){"Hide bookmarks bar"}else{"Show bookmarks bar"}.into()];
                                    let links=crate::storage::db::shared_db().ok().and_then(|db|crate::storage::BookmarkManager::new(db).get_all().ok()).unwrap_or_default().into_iter().filter(|b|!b.is_folder&&crate::app::application::valid_launch_url(&b.url)).collect::<Vec<_>>();
                                    rows.extend(links.iter().map(|b|tools::menu_text(&b.title)));
                                    let n=Self::picker(hwnd,"Bookmarks and profile transfer",&rows, "\u{e734}", &["\u{e8b7}","\u{e898}","\u{e896}","\u{e8a1}"], &[3,4]);
                                    if (1..=3).contains(&n){
                                        let message=crate::storage::exchange::exchange(hwnd,n).unwrap_or_else(|e|format!("Transfer failed · {e}"));
                                        Self::choose(hwnd,&message,&[]);
                                        (*ptr).refresh_bar(hwnd);
                                    }else if n==4{
                                        (*ptr).bookmark_bar=if (*ptr).bookmark_bar.is_some(){None}else{Some(vec![])};
                                        (*ptr).refresh_bar(hwnd);
                                        (*ptr).relayout(hwnd,false);
                                    }else if let Some(link)=links.get(n.wrapping_sub(5)){
                                        Self::open_tab_at(hwnd,ptr,false,link.url.clone());
                                    }
                                    return LRESULT(0)
                                }
                                if let Some(ref webview) = (*ptr).webview {
                                    let _ = webview.navigate("nexora://bookmarks");
                                }
                                if let Some(ref chrome) = (*ptr).chrome {
                                    chrome.set_omnibox_text("nexora://bookmarks");
                                }
                                let mut tabs = (*ptr).tab_manager.borrow_mut();
                                if let Some(active) = tabs.get_active_tab_mut() {
                                    active.url = "nexora://bookmarks".to_string();
                                    active.title = "Bookmarks - Nexora".to_string();
                                }
                                let _ = InvalidateRect(hwnd, None, false);
                                return LRESULT(0);
                            }
                            'D' | 'd' => {
                                let tabs = (*ptr).tab_manager.borrow();
                                let (current_url, current_title) = if let Some(active) = tabs.get_active_tab().filter(|t|!t.is_private) {
                                    (active.url.clone(), active.title.clone())
                                } else {
                                    (String::new(), String::new())
                                };
                                drop(tabs);

                                if !current_url.is_empty() && !current_url.starts_with("nexora://") && current_url != "about:blank" {
                                    if let Ok(conn) = crate::storage::db::shared_db() {
                                        let bm_mgr = crate::storage::BookmarkManager::new(conn);
                                        BOOKMARK_REV.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                                    let is_bm = bm_mgr.is_bookmarked(&current_url).unwrap_or(false);
                                        if is_bm {
                                            let _ = bm_mgr.delete_bookmark_by_url(&current_url); (*ptr).refresh_bar(hwnd);
                                            if let Some(ref mut chrome) = (*ptr).chrome {
                                                chrome.set_is_bookmarked(false);
                                            }
                                            log::info!("Ctrl+D toggled bookmark OFF: {}", current_url);
                                        } else {
                                            let _ = bm_mgr.add_bookmark(&current_title, &current_url, None); (*ptr).refresh_bar(hwnd);
                                            if let Some(ref mut chrome) = (*ptr).chrome {
                                                chrome.set_is_bookmarked(true);
                                            }
                                            log::info!("Ctrl+D toggled bookmark ON: {} ({})", current_title, current_url);
                                        }
                                        let _ = InvalidateRect(hwnd, None, false);
                                    }
                                }
                                return LRESULT(0);
                            }
                            'T' | 't' => {
                                Self::action_open_tab(hwnd, ptr, false);
                                return LRESULT(0);
                            }
                            'W' | 'w' => {
                                let active = (*ptr).tab_manager.borrow().active_tab_id();
                                if let Some(id) = active { Self::close_tabs(hwnd,ptr,id,IDM_TAB_CLOSE_TAB); }
                                return LRESULT(0);
                            }
                            'R' | 'r' => {
                                Self::action_reload(hwnd, ptr);
                                return LRESULT(0);
                            }
                            'N' | 'n' => {
                                if shift_pressed {
                                    Self::action_open_tab(hwnd, ptr, true);
                                    return LRESULT(0);
                                }
                            }
                            'M' | 'm' => {
                                Self::action_toggle_mute(hwnd, ptr);
                                return LRESULT(0);
                            }
                            'L' | 'l' => {
                                if let Some(ref chrome) = (*ptr).chrome {
                                    let _ = SetFocus(chrome.hwnd_omnibox);
                                    let _ = SendMessageW(chrome.hwnd_omnibox, EM_SETSEL, WPARAM(0), LPARAM(-1));
                                }
                                return LRESULT(0);
                            }
                            'P' | 'p' => {
                                if shift_pressed {
                                    Self::picture(hwnd,ptr);
                                    return LRESULT(0);
                                }
                            }
                            'F' | 'f' => {
                                if let Some(ref webview) = (*ptr).webview {
                                    let _ = webview.execute_script(crate::navigation::FindInPage::script_open());
                                }
                                return LRESULT(0);
                            }
                            'G' | 'g' => {
                                if let Some(ref webview) = (*ptr).webview {
                                    let backwards = shift_pressed;
                                    let script = format!("try {{ window.find('', false, {}, true, false, false, false); }} catch(e) {{}}", backwards);
                                    let _ = webview.execute_script(&script);
                                }
                                return LRESULT(0);
                            }
                            _ => {}
                        }

                        if vk == VK_ADD.0 || vk == VK_OEM_PLUS || vk == b'=' as u16 {
                            Self::apply_zoom_step(hwnd, ptr, true);
                            return LRESULT(0);
                        }
                        if vk == VK_SUBTRACT.0 || vk == VK_OEM_MINUS || vk == b'-' as u16 {
                            Self::apply_zoom_step(hwnd, ptr, false);
                            return LRESULT(0);
                        }
                        if vk == 0x30 || vk == 0x60 {
                            Self::reset_zoom(hwnd, ptr);
                            return LRESULT(0);
                        }
                    }
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_CTLCOLOREDIT | WM_CTLCOLORSTATIC => {
                if !ptr.is_null() {
                    let hdc = HDC(wparam.0 as *mut core::ffi::c_void);
                    let theme = (*ptr).theme;
                    let _ = SetTextColor(hdc, theme.omnibox_text);
                    let _ = SetBkColor(hdc, theme.omnibox_bg);
                    return LRESULT((*ptr).omnibox_brush.0 as isize);
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_DPICHANGED => {
                let suggested_rect = *(lparam.0 as *const RECT);
                let _ = windows::Win32::UI::WindowsAndMessaging::SetWindowPos(
                    hwnd,
                    HWND::default(),
                    suggested_rect.left,
                    suggested_rect.top,
                    suggested_rect.right - suggested_rect.left,
                    suggested_rect.bottom - suggested_rect.top,
                    windows::Win32::UI::WindowsAndMessaging::SWP_NOZORDER
                        | windows::Win32::UI::WindowsAndMessaging::SWP_NOACTIVATE,
                );
                LRESULT(0)
            }
            WM_ERASEBKGND => {
                // Prevent flicker
                LRESULT(1)
            }
            WM_TIMER => {
                if !ptr.is_null() && wparam.0==1004 {
                    let w=(*ptr).tools_width();
                    if (*ptr).media_sidebar && w>0 {
                        let layout=&(*ptr).layout;
                        let area=surface::rect(layout.window_width-w,layout.toolbar_y()+40,w,layout.window_height);
                        let _=InvalidateRect(hwnd,Some(&area),false);
                    }
                    return LRESULT(0)
                }
                if !ptr.is_null() && wparam.0 == IDT_SUSPENSION_TIMER {
                    if (*ptr).timeline_clock.is_some_and(|start|start.elapsed().as_secs()>=900){
                        (*ptr).timeline_clock=Some(std::time::Instant::now());
                        tools::workspace::periodic(ptr);
                    }
                    if !(*ptr).private_window {(*ptr).update_service.tick();if let Some(BrowserEngine::WebView2(e))=(*ptr).webview.as_deref(){e.schedule_downloads();}}
                    Self::apply_profiles(ptr);
                    let mut tabs = (*ptr).tab_manager.borrow_mut();
                    if let Some(engine) = (*ptr).webview.as_ref() {
                        for tab in tabs.tabs_mut() {
                            tab.preserve_background_work = tab.last_accessed.elapsed().as_secs() < tab.idle_grace_secs()
                                || engine.protects_background_work(tab.id)
                                || ((*ptr).profile == tools::Profile::Streaming && (tab.media_active || tab.has_active_pip));
                        }
                    }
                    let enabled = (*ptr).suspension_engine.enabled;
                    let (keep,idle,reason) = if enabled {
                        (*ptr).limits.apply(tools::task_window::budget((*ptr).profile),(*ptr).gaming)
                    } else { (usize::MAX, u64::MAX, "Sleep disabled") };
                    (*ptr).budget_reason=reason;
                    let reclaimed = if enabled { (*ptr).memory_governor.check_and_reclaim(&mut tabs) } else {0};
                    if reclaimed > 0 {
                        log::info!("MemoryGovernor: Reclaimed {} background tabs under memory pressure", reclaimed);
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                    // Standard can park excess controllers in place without reloading.
                    // Use the same exclusions as the pressure sweep and keep recent views hot.
                    if enabled && matches!((*ptr).webview.as_deref(), Some(BrowserEngine::WebView2(_))) {
                        let mut live = 0usize;
                        let mut candidates = Vec::new();
                        for tab in tabs.tabs().iter().filter(|t| !t.is_suspended()) {
                            live += 1;
                            if tab.can_be_suspended() && tab.last_accessed.elapsed().as_secs() >= idle
                                && (tab.url.starts_with("https://") || tab.url.starts_with("http://")) {
                                candidates.push((tab.last_accessed,tab.id));
                            }
                        }
                        candidates.sort_unstable();
                        for (_,id) in candidates.into_iter().take(live.saturating_sub(keep).min(2)) {
                            if let Some(tab) = tabs.get_tab_mut(id) {
                                if tab.suspend() { tab.suspension_reason=Some("Background view budget"); }
                            }
                        }
                    }
                    let suspended = (*ptr).suspension_engine.sweep_and_suspend(&mut tabs);
                    if !suspended.is_empty() {
                        log::info!("SmartSuspension: Suspended {} idle tabs via background sweep", suspended.len());
                        let _ = InvalidateRect(hwnd, None, false);
                    }

                    // Collect suspended tab IDs so their live WebView2 controllers are actually released
                    let to_close_views: Vec<usize> = tabs
                        .tabs()
                        .iter()
                        .filter(|t| t.is_suspended())
                        .map(|t| t.id)
                        .collect();

                    // Avoid synchronous JSON and SQLite writes while a page is playing or idle.
                    let snapshot = (tabs.active_tab_id(), tabs.tabs().iter()
                        .filter(|tab| !tab.is_private)
                        .map(crate::storage::recovery::CheckpointTab::from)
                        .collect::<Vec<_>>());
                    if (*ptr).checkpoint_worker.as_ref().is_some_and(|job| job.is_finished()) {
                        if let Some(job) = (*ptr).checkpoint_worker.take() {
                            if !job.join().unwrap_or(false) {
                                (*ptr).last_checkpoint = None;
                            }
                        }
                    }
                    // Never queue snapshots behind a slow disk. The next sweep
                    // picks up the newest state once the single writer is done.
                    if (*ptr).checkpoint_worker.is_none() && (*ptr).last_checkpoint.as_ref() != Some(&snapshot)
                        && ((*ptr).session_manager.is_some() || (*ptr).recovery_manager.is_some()) {
                        let recovery = (*ptr).recovery_manager.clone();
                        let session = (*ptr).session_manager.clone();
                        let public = tabs.tabs().iter().filter(|t| !t.is_private).cloned().collect::<Vec<_>>();
                        let active = snapshot.0;
                        match std::thread::Builder::new().name("session-checkpoint".into()).spawn(move || {
                            let mut saved = true;
                            if let Some(manager) = recovery {
                                saved &= manager.save_checkpoint(&public, active).is_ok();
                            }
                            if let Some(manager) = session {
                                saved &= manager.save_session(&public, active).is_ok();
                            }
                            saved
                        }) {
                            Ok(job) => {
                                (*ptr).checkpoint_worker = Some(job);
                                (*ptr).last_checkpoint = Some(snapshot);
                            }
                            Err(err) => log::warn!("Cannot start session checkpoint: {err}"),
                        }
                    }
                    drop(tabs);

                    if let Some(ref webview) = (*ptr).webview {
                        for tid in to_close_views {
                            if webview.has_tab_view(tid) {
                                if enabled {
                                    webview.suspend_tab_view(tid);
                                }
                            }
                        }
                        if enabled { webview.hibernate_idle_tabs(keep, idle); }
                    }

                    if (reclaimed > 0 || !suspended.is_empty()) && (*ptr).memory_governor.config.auto_trim_working_set {
                        let _ = crate::performance::memory::trim_host_working_set();
                    }
                } else if !ptr.is_null() && wparam.0 == IDT_TAB_HOVER_PREVIEW {
                    let _ = KillTimer(hwnd, IDT_TAB_HOVER_PREVIEW);
                    (*ptr).hover_timer_active = false;
                    if !(*ptr).private_window{tab_peek::open(hwnd,ptr);}
                } else if !ptr.is_null() && wparam.0 == IDT_PAGE_LOADER {
                    let mut should_continue = false;
                    if let Some(ref mut chrome) = (*ptr).chrome {
                        should_continue = chrome.step_loader_animation();
                    }
                    if !should_continue {
                        let _ = KillTimer(hwnd, IDT_PAGE_LOADER);
                    }
                    let rect = (*ptr).loader_invalidate_rect();
                    let _ = InvalidateRect(hwnd, Some(&rect), false);
                }
                LRESULT(0)
            }
            0x004a if !ptr.is_null() && lparam.0 != 0 => { // WM_COPYDATA
                let msg = &*(lparam.0 as *const crate::app::application::LaunchData);
                if msg.kind != 0x4e58 || msg.len > 8192 || msg.data.is_null() || (*ptr).webview.is_none() {
                    return LRESULT(0);
                }
                if let Ok(url) = std::str::from_utf8(std::slice::from_raw_parts(msg.data, msg.len as usize)) {
                    if crate::app::application::valid_launch_url(url) {
                        (*ptr).pending_links.push_back((0, url.to_owned()));
                        let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(hwnd, WM_NEXORA_OPEN_LINK, WPARAM(0), LPARAM(0));
                        return LRESULT(1);
                    }
                }
                LRESULT(0)
            }
            WM_NEXORA_OPEN_LINK => {
                if !ptr.is_null() && !(*ptr).is_closing.load(Ordering::SeqCst) {
                    if let Some((source_id, url)) = (*ptr).pending_links.pop_front() {
                        let private = if source_id == 0 { Some(false) } else { (*ptr).tab_manager.borrow().get_tab(source_id).map(|tab| tab.is_private) };
                        if let Some(private) = private {
                            let foreground=(*ptr).tab_manager.borrow().active_tab_id()==Some(source_id);
                            if private||!foreground||!Self::route_site(hwnd,ptr,&url){Self::open_tab_at(hwnd, ptr, private, url);}
                        }
                    }
                }
                LRESULT(0)
            }
            WM_NEXORA_MEDIA_PAGE => {
                if !ptr.is_null() {
                    if let Some(BrowserEngine::Ultralight(engine)) = (*ptr).webview.as_deref() {
                        engine.open_pending_media(wparam.0);
                    }
                }
                LRESULT(0)
            }
            WM_NEXORA_ATTACH_CHILD => {
                if !ptr.is_null() && wparam.0 != 0 {
                    if let Some(ref webview) = (*ptr).webview {
                        webview.attach_child_hwnd(wparam.0 as isize, lparam.0 as usize);
                    }
                }
                LRESULT(0)
            }
            WM_NEXORA_IPC_MESSAGE => {
                if wparam.0 != 0 {
                    let msg = Box::from_raw(wparam.0 as *mut String);
                    crate::engine::WebViewEngine::handle_ipc_message(hwnd, lparam.0 as usize, None, &msg);
                }
                LRESULT(0)
            }
            WM_TOOL_SHORTCUT => {
                if !ptr.is_null() {
                    match wparam.0 {
                        1 => Self::reopen(hwnd,ptr,true),
                        2 => if let Some(chrome) = &(*ptr).chrome {
                            let _ = SetFocus(chrome.hwnd_omnibox);
                            let _ = SendMessageW(chrome.hwnd_omnibox,0x00b1,WPARAM(0),LPARAM(-1));
                            let _ = InvalidateRect(hwnd,None,false);
                        },
                        3 => Self::tasks(hwnd,ptr),
                        4 => Self::media_controls(hwnd,ptr),
                        5 => {let _=tools::palette::open(hwnd);},
                        6 => Self::action_open_tab(hwnd,ptr,true),
                        7 => Self::action_open_tab(hwnd,ptr,false),
                        8 => Self::toggle_tools(hwnd,ptr),
                        9 => Self::action_go_back(hwnd,ptr),
                        10 => Self::action_go_forward(hwnd,ptr),
                        11 => Self::action_reload(hwnd,ptr),
                        12 => Self::action_toggle_mute(hwnd,ptr),
                        13 => Self::open_tab_at(hwnd,ptr,(*ptr).private_window,"nexora://home".into()),
                        14 => Self::tab_layout(hwnd,ptr),
                        15 => Self::profiles(hwnd,ptr),
                        16 => Self::picture(hwnd,ptr),
                        18 => Self::customize(hwnd,ptr),
                        19..=21 if !(*ptr).private_window=>Self::open_tab_at(hwnd,ptr,false,["nexora://downloads","nexora://bookmarks","nexora://history"][wparam.0-19].into()),
                        17 if lparam.0==0||(*ptr).tab_manager.borrow().active_tab_id()==Some(lparam.0 as usize)=>Self::page_actions(hwnd,ptr),
                        _ => {}
                    }
                }
                LRESULT(0)
            }
            WM_BOOKMARK_READY => {
                if !ptr.is_null() && wparam.0 == BOOKMARK_REV.load(std::sync::atomic::Ordering::SeqCst) {
                    if let Some(ref mut chrome) = (*ptr).chrome {
                        chrome.set_is_bookmarked(lparam.0 != 0);
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                }
                LRESULT(0)
            }
            WM_NEXORA_SYNC_TAB_META => {
                if wparam.0 != 0 {
                    let meta = Box::from_raw(wparam.0 as *mut (String, String));
                    let (url, title) = *meta;
                    if !ptr.is_null() {
                        let tab_id = lparam.0 as usize;
                        if let Some(BrowserEngine::Ultralight(ul)) = (*ptr).webview.as_deref() {
                            if !ul.is_media_tab(tab_id) {
                                return LRESULT(0);
                            }
                        }
                        let mut tabs = (*ptr).tab_manager.borrow_mut();
                        let is_active = tabs.active_tab_id() == Some(tab_id);
                        let mut url_changed = false;
                        if let Some(tab) = tabs.get_tab_mut(tab_id) {
                            if !url.is_empty() && tab.url != url {
                                tab.url = url.clone();
                                tab.push_history_for(&url, crate::tabs::tab::EngineKind::Servo);
                                url_changed = true;
                            }
                            if !title.is_empty() {
                                tab.title = title.clone();
                            }
                            tab.record_visit(&url);
                        }
                        drop(tabs);
                        if url_changed {
                            crate::storage::ZoomManager::restore(ptr,tab_id,&url);
                        }
                        if is_active {
                            if url_changed {
                                Self::refresh_bookmark(hwnd, &url);
                                if let Some(ref mut chrome) = (*ptr).chrome {
                                    chrome.set_omnibox_text(&url);
                                }
                            }
                            if !title.is_empty() {
                                let full_title = format!("{} - Nexora", title);
                                let wide: Vec<u16> = full_title.encode_utf16().chain(std::iter::once(0)).collect();
                                let _ = windows::Win32::UI::WindowsAndMessaging::SetWindowTextW(
                                    hwnd,
                                    windows::core::PCWSTR(wide.as_ptr()),
                                );
                            }
                            let _ = InvalidateRect(hwnd, None, false);
                        }
                    }
                }
                LRESULT(0)
            }
            WM_CLOSE => {
                let _ = KillTimer(hwnd, IDT_SUSPENSION_TIMER);
                let _ = KillTimer(hwnd, IDT_TAB_HOVER_PREVIEW);
                let _ = KillTimer(hwnd, IDT_PAGE_LOADER);
                if !ptr.is_null() {
                    (*ptr).is_closing.store(true, Ordering::SeqCst);

                    if (*ptr).session_manager.is_some(){tools::workspace::checkpoint(ptr);}
                    // Final atomic checkpoint and clean exit marker (TASK-801)
                    if let Some(job) = (*ptr).checkpoint_worker.take() {
                        if !job.join().unwrap_or(false){(*ptr).last_checkpoint=None;}
                    }
                    let tabs = (*ptr).tab_manager.borrow();
                    if let (Some(recovery), Some(session)) = (&(*ptr).recovery_manager, &(*ptr).session_manager) {
                        tools::remember_window(tabs.tabs());
                        let same=(*ptr).last_checkpoint.as_ref().is_some_and(|(id,saved)| {
                            *id==tabs.active_tab_id()&&saved.iter().cloned().eq(tabs.tabs().iter().filter(|t|!t.is_private).map(crate::storage::recovery::CheckpointTab::from))
                        });
                        let checkpoint = if same{Ok(())}else{recovery.save_checkpoint(tabs.tabs(), tabs.active_tab_id())};
                        let saved = if same{Ok(())}else{session.save_session(tabs.tabs(), tabs.active_tab_id())};
                        if checkpoint.and(saved).and_then(|_| recovery.mark_clean_exit()).is_err() {
                            log::error!("Shutdown persistence failed. Retaining recovery state.");
                        }
                    }
                }
                let _ = windows::Win32::UI::WindowsAndMessaging::DestroyWindow(hwnd);
                LRESULT(0)
            }
            WM_DESTROY => {
                crate::ui::favicon::clear(hwnd);
                let _ = KillTimer(hwnd, IDT_SUSPENSION_TIMER);
                let _ = KillTimer(hwnd, IDT_TAB_HOVER_PREVIEW);
                let _ = KillTimer(hwnd, IDT_PAGE_LOADER);
                if !ptr.is_null() {
                    let pane=tools::workspace::detach(ptr);
                    let ctx = Box::from_raw(ptr);
                    let _ = DeleteObject(ctx.omnibox_brush);
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                    if !private_window::unregister(hwnd)||pane{return LRESULT(0)}
                }
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }

    fn action_go_back(hwnd: HWND, ptr: *mut WindowContext) {
        unsafe {
            if ptr.is_null() { return; }
            let mut tabs = (*ptr).tab_manager.borrow_mut();
            let Some(active) = tabs.get_active_tab_mut() else { return };
            let active_id = active.id;
            let prev_url = active.request_traversal(false);
            drop(tabs);


            let used_native = if let Some(ref webview) = (*ptr).webview {
                webview.go_back_tab(active_id).unwrap_or(false)
            } else {
                false
            };

            if let Some(ref url) = prev_url {
                if !used_native {
                    if let Some(ref webview) = (*ptr).webview {
                        let _ = webview.navigate_tab(active_id, url);
                    }
                }
                if !url.starts_with("nexora://") {
                    (*ptr).start_loader_timer(hwnd);
                }

            }
            let _ = InvalidateRect(hwnd, None, false);
        }
    }

    fn action_go_forward(hwnd: HWND, ptr: *mut WindowContext) {
        unsafe {
            if ptr.is_null() { return; }
            let mut tabs = (*ptr).tab_manager.borrow_mut();
            let Some(active) = tabs.get_active_tab_mut() else { return };
            let active_id = active.id;
            let next_url = active.request_traversal(true);
            drop(tabs);


            let used_native = if let Some(ref webview) = (*ptr).webview {
                webview.go_forward_tab(active_id).unwrap_or(false)
            } else {
                false
            };

            if let Some(ref url) = next_url {
                if !used_native {
                    if let Some(ref webview) = (*ptr).webview {
                        let _ = webview.navigate_tab(active_id, url);
                    }
                }
                if !url.starts_with("nexora://") {
                    (*ptr).start_loader_timer(hwnd);
                }

            }
            let _ = InvalidateRect(hwnd, None, false);
        }
    }

    unsafe fn activate_tab(hwnd: HWND, engine: &Rc<BrowserEngine>, tab: usize, bounds: RECT) {
        let warm = engine.has_tab_view(tab);
        let started = std::time::Instant::now();
        let result = match engine.as_ref() {
            BrowserEngine::WebView2(view) => view.activate(engine,tab,bounds),
            _ => engine.switch_to_tab(tab,bounds),
        };
        if result.is_err() { Self::tab_failed(hwnd,tab); }
        else if !private_window::is_private(hwnd) { crate::performance::timing::record(started,warm); }
    }

    pub(crate) fn tab_failed(hwnd: HWND, tab: usize) {
        unsafe {
            let ptr = GetWindowLongPtrW(hwnd,GWLP_USERDATA) as *mut WindowContext;
            if ptr.is_null() { return; }
            (*ptr).reset_loader(hwnd);
            if let Some(t)=(*ptr).tab_manager.borrow_mut().get_tab_mut(tab){t.failed_loads=t.failed_loads.saturating_add(1);t.page_issue=Some(crate::tabs::tab::RENDERER_STOPPED);}
            (*ptr).tab_manager.borrow_mut().update_title(tab,"Could not open tab — Reload to retry");
            let _ = InvalidateRect(hwnd,None,false);
        }
    }

    fn action_reload(hwnd: HWND, ptr: *mut WindowContext) {
        unsafe {
            if ptr.is_null() { return; }
            let active_id = (*ptr).tab_manager.borrow().active_tab_id().unwrap_or(1);
            (*ptr).start_loader_timer(hwnd);
            if let Some(ref webview) = (*ptr).webview {
                if matches!(webview.as_ref(), BrowserEngine::WebView2(_)) {
                    let recreate = (*ptr).tab_manager.borrow().get_tab(active_id)
                        .is_some_and(|tab| tab.page_issue == Some(crate::tabs::tab::RENDERER_STOPPED));
                    if recreate { webview.close_tab_view(active_id); }
                }
                if webview.has_tab_view(active_id) {
                    if webview.reload_tab(active_id).is_err() { Self::tab_failed(hwnd,active_id); }
                } else {
                    let (left,top,w,h) = (*ptr).current_webview_rect();
                    Self::activate_tab(hwnd,webview,active_id,RECT{left,top,right:left+w,bottom:top+h});
                }
            }
        }
    }

    fn action_toggle_mute(hwnd: HWND, ptr: *mut WindowContext) {
        unsafe {
            if ptr.is_null() { return; }
            let (tab_id, new_muted) = {
                let mut tabs = (*ptr).tab_manager.borrow_mut();
                let Some(active_id) = tabs.active_tab_id() else { return };
                let Some(m) = tabs.toggle_tab_mute(active_id) else { return };
                (active_id, m)
            };
            if let Some(ref webview) = (*ptr).webview {
                webview.set_tab_muted(tab_id, new_muted);
            }
            let _ = InvalidateRect(hwnd, None, false);
        }
    }

    pub(crate) fn action_open_tab(hwnd: HWND, ptr: *mut WindowContext, is_private: bool) {
        unsafe {
            if ptr.is_null() { return; }
            if is_private {private_window::open(hwnd,ptr,"nexora://home");return}
            Self::open_tab_at(hwnd,ptr,(*ptr).private_window,(*ptr).homepage.clone());
        }
    }

    pub(crate) unsafe fn open_tab_at(hwnd: HWND, ptr: *mut WindowContext, is_private: bool, homepage: String) {
        unsafe {
            if is_private&&!(*ptr).private_window{private_window::open(hwnd,ptr,&homepage);return}
            let is_private=(*ptr).private_window;
            let base_title = if homepage == "nexora://home" || homepage == "nexora://newtab" {
                "Nexora Home"
            } else {
                "New Tab"
            };
            let title = if is_private {
                format!("Private - {}", base_title)
            } else {
                base_title.to_string()
            };
            let new_id = {
                let mut tabs = (*ptr).tab_manager.borrow_mut();
                let id = if is_private {
                    tabs.create_private_tab(&homepage, Some(&title))
                } else {
                    tabs.create_tab(&homepage, Some(&title))
                };
                tabs.switch_tab(id);
                id
            };

            let (x, y, w, h) = (*ptr).current_webview_rect();
            let bounds = RECT { left: x, top: y, right: x + w, bottom: y + h };
            if let Some(ref webview) = (*ptr).webview {
                webview.set_tab_private(new_id, is_private);
                Self::activate_tab(hwnd, webview, new_id, bounds);
            }
            if let Some(ref mut chrome) = (*ptr).chrome {
                chrome.set_omnibox_text(&homepage);
                chrome.set_is_bookmarked(false);
                let count = (*ptr).tab_manager.borrow().tab_count();
                chrome.layout_controls(&(*ptr).layout, count);
            }
            let full_title = format!("{} - Nexora", title);
            let wide_title: Vec<u16> = full_title.encode_utf16().chain(std::iter::once(0)).collect();
            let _ = windows::Win32::UI::WindowsAndMessaging::SetWindowTextW(
                hwnd,
                windows::core::PCWSTR(wide_title.as_ptr()),
            );
            let _ = InvalidateRect(hwnd, None, false);
        }
    }

    fn apply_zoom_step(_hwnd: HWND, ptr: *mut WindowContext, zoom_in: bool) {
        unsafe {
            if ptr.is_null() { return; }
            let mut tabs = (*ptr).tab_manager.borrow_mut();
            if let Some(active) = tabs.get_active_tab_mut() {
                let current_zoom = active.zoom_factor;
                let active_id = active.id;

                let mut new_zoom = current_zoom;
                if zoom_in {
                    for &level in &ZOOM_LEVELS {
                        if level > current_zoom + 0.01 {
                            new_zoom = level;
                            break;
                        }
                    }
                    if (new_zoom - current_zoom).abs() < 0.001 {
                        new_zoom = *ZOOM_LEVELS.last().unwrap();
                    }
                } else {
                    for &level in ZOOM_LEVELS.iter().rev() {
                        if level < current_zoom - 0.01 {
                            new_zoom = level;
                            break;
                        }
                    }
                    if (new_zoom - current_zoom).abs() < 0.001 {
                        new_zoom = *ZOOM_LEVELS.first().unwrap();
                    }
                }

                active.set_zoom(new_zoom);
                crate::storage::ZoomManager::remember(active, new_zoom);
                drop(tabs);

                if let Some(ref webview) = (*ptr).webview {
                    let _ = webview.set_tab_zoom(active_id, new_zoom);
                }

            }
        }
    }

    fn reset_zoom(_hwnd: HWND, ptr: *mut WindowContext) {
        unsafe {
            if ptr.is_null() { return; }
            let mut tabs = (*ptr).tab_manager.borrow_mut();
            if let Some(active) = tabs.get_active_tab_mut() {
                let active_id = active.id;
                active.set_zoom(1.0);
                crate::storage::ZoomManager::remember(active, 1.0);
                drop(tabs);

                if let Some(ref webview) = (*ptr).webview {
                    let _ = webview.set_tab_zoom(active_id, 1.0);
                }

            }
        }
    }

    unsafe fn show_tab_context_menu(hwnd: HWND, ptr: *mut WindowContext, tab_id: usize, x: i32, y: i32) {
        if ptr.is_null() { return; }
        let mut pt = POINT { x, y };
        let _ = ClientToScreen(hwnd, &mut pt);

        let (is_pinned, is_muted) = {
            let tabs = (*ptr).tab_manager.borrow();
            if let Some(t) = tabs.get_tab(tab_id) {
                (t.is_pinned, t.is_muted)
            } else {
                return;
            }
        };

        {
            use surface::Row;
            let rows = vec![
                Row::new(IDM_NEW_TAB, "\u{e710}", "New tab\tCtrl+T"),
                Row::new(3013,"\u{e8f1}","Fold / expand site island"),
                Row::new(3011, "\u{e70f}", "Rename tab…"),
                Row::new(3012, "\u{e72e}", if (*ptr).tab_manager.borrow().get_tab(tab_id).is_some_and(|t|t.locked) {"Unlock tab"} else {"Lock tab"}),
                Row::new(3064,"\u{e774}","Page actions…"),
                Row::new(3061,"\u{e8a7}","Open in new window…"),
                Row::new(3062,"\u{e905}","Group by website"),
                Row::new(3063,"\u{e708}","Sleep tab"),
                Row::new(IDM_TAB_DUPLICATE, "\u{e8c8}", "Duplicate tab"),
                if is_pinned { Row::new(IDM_TAB_UNPIN, "\u{e77a}", "Unpin tab") }
                else { Row::new(IDM_TAB_PIN, "\u{e718}", "Pin tab") },
                (if is_muted { Row::new(IDM_TAB_UNMUTE, "\u{e767}", "Unmute tab") }
                else { Row::new(IDM_TAB_MUTE, "\u{e74f}", "Mute tab") }).group(),
                Row::new(IDM_TAB_MUTE_OTHERS, "\u{e74f}", "Mute other tabs"),
                Row::new(IDM_TAB_UNMUTE_ALL, "\u{e767}", "Unmute all tabs"),
                Row::new(IDM_TAB_CLOSE_TAB, "\u{e711}", "Close tab\tCtrl+W").group(),
                Row::new(IDM_TAB_CLOSE_OTHERS, "\u{e8bb}", "Close other tabs"),
                Row::new(IDM_TAB_CLOSE_RIGHT, "\u{e72a}", "Close tabs to the right"),
            ];
            match surface::popup(hwnd, pt, rows, 280, false) {
                IDM_NEW_TAB => Self::action_open_tab(hwnd,ptr,false),
                3064=>{Self::select_tab(hwnd,ptr,tab_id);Self::page_actions(hwnd,ptr);}
                3061=>private_window::move_to_window(hwnd,ptr,tab_id,None),
                3062=>{(*ptr).tab_manager.borrow_mut().islands(true);(*ptr).relayout(hwnd,false);}
                3063=>{if let Some(engine)=(*ptr).webview.as_ref(){
                    let ok=(*ptr).tab_manager.borrow().get_tab(tab_id).is_some_and(|t|!t.is_active()&&!t.is_pinned&&!t.is_playing_audio&&!t.media_active&&!t.locked);
                    if ok&&!engine.protects_background_work(tab_id)&&(*ptr).tab_manager.borrow_mut().suspend_tab(tab_id){engine.suspend_tab_view(tab_id);let _=InvalidateRect(hwnd,None,false);}else{Self::choose(hwnd,"Active or protected tabs cannot sleep",&[]);}
                }}
                3013=>{
                    let mut tabs=(*ptr).tab_manager.borrow_mut();
                    if tabs.get_tab(tab_id).is_some_and(|t|t.island.is_none()){tabs.islands(true);}
                    if let Some((id,fold))=tabs.get_tab(tab_id).and_then(|t|t.island.map(|id|(id,!t.island_folded))){
                        for t in tabs.tabs_mut(){if t.island==Some(id){t.island_folded=fold;}}
                    }
                    drop(tabs);(*ptr).invalidate_chrome(hwnd);
                }
                3011 => {
                    if let Some(c)=&(*ptr).chrome{
                        let prefix=format!(":tabname {tab_id} ");
                        let _=SetFocus(c.hwnd_omnibox);
                        let name=(*ptr).tab_manager.borrow().get_tab(tab_id).map(|t|t.alias.clone().unwrap_or_else(||t.title.clone())).unwrap_or_default();
                        c.set_omnibox_text(&format!("{prefix}{name}"));
                        SendMessageW(c.hwnd_omnibox,EM_SETSEL,WPARAM(prefix.len()),LPARAM(-1));
                    }
                }
                3012 => {
                    if let Some(t)=(*ptr).tab_manager.borrow_mut().get_tab_mut(tab_id){t.locked=!t.locked;}
                    (*ptr).invalidate_chrome(hwnd);
                }
                IDM_TAB_DUPLICATE => {
                    let mut tabs = (*ptr).tab_manager.borrow_mut();
                    if let Some(new_id) = tabs.duplicate_tab(tab_id) {
                        let (dup_url, dup_title, dup_zoom, dup_muted, dup_private) = tabs
                            .get_tab(new_id)
                            .map(|t| (t.url.clone(), t.title.clone(), t.zoom_factor, t.is_muted, t.is_private))
                            .unwrap_or_default();
                        tabs.switch_tab(new_id);
                        drop(tabs);

                        let (x, y, w, h) = (*ptr).current_webview_rect();
                        let bounds = RECT { left: x, top: y, right: x + w, bottom: y + h };
                        if let Some(ref webview) = (*ptr).webview {
                            webview.set_tab_private(new_id, dup_private);
                            let _ = webview.set_tab_zoom(new_id, dup_zoom);
                            webview.set_tab_muted(new_id, dup_muted);
                            Self::activate_tab(hwnd, webview, new_id, bounds);
                        }
                        if let Some(ref chrome) = (*ptr).chrome {
                            chrome.set_omnibox_text(&dup_url);
                            let count = (*ptr).tab_manager.borrow().tab_count();
                            chrome.layout_controls(&(*ptr).layout, count);
                        }
                        let full_title = format!("{} - Nexora", dup_title);
                        let wide_title: Vec<u16> = full_title.encode_utf16().chain(std::iter::once(0)).collect();
                        let _ = windows::Win32::UI::WindowsAndMessaging::SetWindowTextW(
                            hwnd,
                            windows::core::PCWSTR(wide_title.as_ptr()),
                        );
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                }
                IDM_TAB_PIN => {
                    let mut tabs = (*ptr).tab_manager.borrow_mut();
                    tabs.pin_tab(tab_id);
                    drop(tabs);
                    let _ = InvalidateRect(hwnd, None, false);
                }
                IDM_TAB_UNPIN => {
                    let mut tabs = (*ptr).tab_manager.borrow_mut();
                    tabs.unpin_tab(tab_id);
                    drop(tabs);
                    let _ = InvalidateRect(hwnd, None, false);
                }
                IDM_TAB_MUTE => {
                    let mut tabs = (*ptr).tab_manager.borrow_mut();
                    tabs.set_tab_muted(tab_id, true);
                    drop(tabs);
                    if let Some(ref webview) = (*ptr).webview {
                        webview.set_tab_muted(tab_id, true);
                    }
                    let _ = InvalidateRect(hwnd, None, false);
                }
                IDM_TAB_UNMUTE => {
                    let mut tabs = (*ptr).tab_manager.borrow_mut();
                    tabs.set_tab_muted(tab_id, false);
                    drop(tabs);
                    if let Some(ref webview) = (*ptr).webview {
                        webview.set_tab_muted(tab_id, false);
                    }
                    let _ = InvalidateRect(hwnd, None, false);
                }
                IDM_TAB_MUTE_OTHERS => {
                    let mut tabs = (*ptr).tab_manager.borrow_mut();
                    tabs.mute_other_tabs(tab_id);
                    let other_ids: Vec<usize> = tabs.tabs().iter().filter(|t| t.id != tab_id).map(|t| t.id).collect();
                    drop(tabs);
                    if let Some(ref webview) = (*ptr).webview {
                        for oid in other_ids {
                            webview.set_tab_muted(oid, true);
                        }
                    }
                    let _ = InvalidateRect(hwnd, None, false);
                }
                IDM_TAB_UNMUTE_ALL => {
                    let mut tabs = (*ptr).tab_manager.borrow_mut();
                    tabs.unmute_all_tabs();
                    let all_ids: Vec<usize> = tabs.tabs().iter().map(|t| t.id).collect();
                    drop(tabs);
                    if let Some(ref webview) = (*ptr).webview {
                        for aid in all_ids {
                            webview.set_tab_muted(aid, false);
                        }
                    }
                    let _ = InvalidateRect(hwnd, None, false);
                }
                action @ (IDM_TAB_CLOSE_TAB | IDM_TAB_CLOSE_OTHERS | IDM_TAB_CLOSE_RIGHT) =>
                    Self::close_tabs(hwnd,ptr,tab_id,action),
                _ => {}
            }
        }
    }

    unsafe fn close_tabs(hwnd: HWND, ptr: *mut WindowContext, id: usize, action: usize) {
        if action==IDM_TAB_CLOSE_TAB && (*ptr).tab_manager.borrow().get_tab(id).is_some_and(|tab|tab.locked){
            Self::choose(hwnd,"Unlock this tab before closing it",&[]);return;
        }
        let (closed, next, count) = {
            let mut tabs = (*ptr).tab_manager.borrow_mut();
            let closed = match action {
                IDM_TAB_CLOSE_RIGHT => tabs.close_tabs_to_right(id),
                IDM_TAB_CLOSE_OTHERS => tabs.close_other_tabs(id),
                _ => { tabs.close_tab(id); vec![id] }
            };
            (closed,tabs.active_tab_id(),tabs.tab_count())
        };
        if let Some(engine) = &(*ptr).webview {
            for closed_id in closed { engine.close_tab_view(closed_id); }
        }
        if let Some(active) = next {
            if let Some(chrome) = &(*ptr).chrome { chrome.layout_controls(&(*ptr).layout,count); }
            Self::select_tab(hwnd,ptr,active);
        } else if count == 0 {
            let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(hwnd,WM_CLOSE,WPARAM(0),LPARAM(0));
        }
    }

    unsafe fn show_permissions_menu(hwnd: HWND, ptr: *mut WindowContext) {
        if ptr.is_null() { return; }
        if (*ptr).tab_manager.borrow().get_active_tab().is_some_and(|t| t.is_private) {
            Self::choose(hwnd,"Private tabs do not save permission rules",&[]);
            return;
        }
        if !matches!((*ptr).webview.as_deref(),Some(BrowserEngine::WebView2(_))) {
            Self::permission_center(hwnd,ptr); return;
        }
        let omni = (*ptr).layout.omnibox_rect();
        let mut pt = POINT { x: omni.0 + 8, y: omni.1 + omni.3 };
        let _ = ClientToScreen(hwnd, &mut pt);

        let active_url = {
            let tabs = (*ptr).tab_manager.borrow();
            tabs.get_active_tab().map(|t| t.url.clone()).unwrap_or_default()
        };

        if active_url.starts_with("nexora://") || active_url.is_empty() {
            Self::choose(hwnd, "Nexora system page", &[]);
            return;
        }

        let origin = crate::privacy::PermissionsManager::normalize_origin(&active_url);

        let conn = match crate::storage::db::shared_db() {
            Ok(c) => c,
            Err(_) => return,
        };
        let perm_mgr = crate::privacy::PermissionsManager::new(conn);

        let cam_state = perm_mgr.get_permission(&origin, crate::privacy::PermissionKind::Camera).unwrap_or(crate::privacy::PermissionState::Prompt);
        let mic_state = perm_mgr.get_permission(&origin, crate::privacy::PermissionKind::Microphone).unwrap_or(crate::privacy::PermissionState::Prompt);
        let geo_state = perm_mgr.get_permission(&origin, crate::privacy::PermissionKind::Geolocation).unwrap_or(crate::privacy::PermissionState::Prompt);
        let notif_state = perm_mgr.get_permission(&origin, crate::privacy::PermissionKind::Notifications).unwrap_or(crate::privacy::PermissionState::Block);
        let auto_state = perm_mgr.get_permission(&origin, crate::privacy::PermissionKind::Autoplay).unwrap_or(crate::privacy::PermissionState::Allow);

        {
            use surface::Row;
            use crate::privacy::PermissionState::{Allow, Prompt, Block};
            let permission = |icon, label: &str, state, ids: [usize; 3]| {
                let mut row = Row::new(ids[0], icon, label);
                row.children = [(Allow, "\u{e73e}", "Allow"), (Prompt, "\u{e897}", "Ask"), (Block, "\u{e733}", "Block")]
                    .into_iter().zip(ids).map(|((value, glyph, name), id)| {
                        Row { checked: value == state, ..Row::new(id, glyph, name) }
                    }).collect();
                row
            };
            let rows = vec![
                Row::new(0, "\u{e774}", &origin),
                if active_url.starts_with("https://") {
                    Row::new(0, "\u{e72e}", "HTTPS connection")
                } else {
                    Row::new(0, "\u{e7ba}", "No HTTPS connection")
                },
                permission("\u{e722}", "Camera", cam_state, [IDM_PERM_CAMERA_ALLOW, IDM_PERM_CAMERA_ASK, IDM_PERM_CAMERA_BLOCK]).group(),
                permission("\u{e720}", "Microphone", mic_state, [IDM_PERM_MIC_ALLOW, IDM_PERM_MIC_ASK, IDM_PERM_MIC_BLOCK]),
                permission("\u{e707}", "Location", geo_state, [IDM_PERM_GEO_ALLOW, IDM_PERM_GEO_ASK, IDM_PERM_GEO_BLOCK]),
                permission("\u{e7ed}", "Notifications", notif_state, [IDM_PERM_NOTIF_ALLOW, IDM_PERM_NOTIF_ASK, IDM_PERM_NOTIF_BLOCK]),
                permission("\u{e768}", "Autoplay", auto_state, [IDM_PERM_AUTOPLAY_ALLOW, IDM_PERM_AUTOPLAY_ASK, IDM_PERM_AUTOPLAY_BLOCK]),
                Row::new(IDM_PERM_RESET_SITE, "\u{e777}", "Reset site permissions").group(),
            ];
            match surface::popup(hwnd, pt, rows, 304, false) {
                IDM_PERM_CAMERA_ALLOW => { let _ = perm_mgr.set_permission(&origin, crate::privacy::PermissionKind::Camera, crate::privacy::PermissionState::Allow); }
                IDM_PERM_CAMERA_ASK => { let _ = perm_mgr.set_permission(&origin, crate::privacy::PermissionKind::Camera, crate::privacy::PermissionState::Prompt); }
                IDM_PERM_CAMERA_BLOCK => { let _ = perm_mgr.set_permission(&origin, crate::privacy::PermissionKind::Camera, crate::privacy::PermissionState::Block); }
                IDM_PERM_MIC_ALLOW => { let _ = perm_mgr.set_permission(&origin, crate::privacy::PermissionKind::Microphone, crate::privacy::PermissionState::Allow); }
                IDM_PERM_MIC_ASK => { let _ = perm_mgr.set_permission(&origin, crate::privacy::PermissionKind::Microphone, crate::privacy::PermissionState::Prompt); }
                IDM_PERM_MIC_BLOCK => { let _ = perm_mgr.set_permission(&origin, crate::privacy::PermissionKind::Microphone, crate::privacy::PermissionState::Block); }
                IDM_PERM_GEO_ALLOW => { let _ = perm_mgr.set_permission(&origin, crate::privacy::PermissionKind::Geolocation, crate::privacy::PermissionState::Allow); }
                IDM_PERM_GEO_ASK => { let _ = perm_mgr.set_permission(&origin, crate::privacy::PermissionKind::Geolocation, crate::privacy::PermissionState::Prompt); }
                IDM_PERM_GEO_BLOCK => { let _ = perm_mgr.set_permission(&origin, crate::privacy::PermissionKind::Geolocation, crate::privacy::PermissionState::Block); }
                IDM_PERM_NOTIF_ALLOW => { let _ = perm_mgr.set_permission(&origin, crate::privacy::PermissionKind::Notifications, crate::privacy::PermissionState::Allow); }
                IDM_PERM_NOTIF_ASK => { let _ = perm_mgr.set_permission(&origin, crate::privacy::PermissionKind::Notifications, crate::privacy::PermissionState::Prompt); }
                IDM_PERM_NOTIF_BLOCK => { let _ = perm_mgr.set_permission(&origin, crate::privacy::PermissionKind::Notifications, crate::privacy::PermissionState::Block); }
                IDM_PERM_AUTOPLAY_ALLOW => { let _ = perm_mgr.set_permission(&origin, crate::privacy::PermissionKind::Autoplay, crate::privacy::PermissionState::Allow); }
                IDM_PERM_AUTOPLAY_ASK => { let _ = perm_mgr.set_permission(&origin, crate::privacy::PermissionKind::Autoplay, crate::privacy::PermissionState::Prompt); }
                IDM_PERM_AUTOPLAY_BLOCK => { let _ = perm_mgr.set_permission(&origin, crate::privacy::PermissionKind::Autoplay, crate::privacy::PermissionState::Block); }
                IDM_PERM_RESET_SITE => {
                    let _ = perm_mgr.clear_all_for_origin(&origin);
                }
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_host_window_with_theme_and_tabs() {
        let tab_mgr = Rc::new(RefCell::new(TabManager::new()));
        let theme = ThemePalette::dark();
        let window = HostWindow::new(
            "Nexora UI Test Window",
            1000,
            700,
            theme,
            "https://www.google.com",
            "Google",
            tab_mgr.clone(),
            true,
            10,
            crate::app::config::StreamingEngineMode::Standard,
        );
        assert!(window.is_ok(), "HostWindow creation should succeed");
        let window = window.unwrap();
        assert!(!window.hwnd().0.is_null(), "HWND should be valid and non-null");

        // Initialize chrome controls
        let chrome_res = window.init_chrome();
        assert!(chrome_res.is_ok(), "BrowserChrome initialization should succeed");

        // Cleanly close
        unsafe {
            let _ = windows::Win32::UI::WindowsAndMessaging::DestroyWindow(window.hwnd());
        }
    }
}
