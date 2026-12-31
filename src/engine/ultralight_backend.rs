//! Native Option 1: Ultralight 1.4.0 C SDK FFI Engine Backend
//!
//! Dynamically loads `UltralightCore.dll`, `WebCore.dll`, `Ultralight.dll`, and
//! `AppCore.dll` at runtime when `StreamingEngineMode::Ultralight` is selected.
//! Zero `WebView2` or `msedgewebview2.exe` processes are spawned in this mode.

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::HashMap;
use std::ffi::{c_char, c_int, c_uint, c_void, CStr, CString};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HMODULE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, InvalidateRect, SetDIBitsToDevice, BITMAPINFO, BITMAPINFOHEADER,
    BI_RGB, DIB_RGB_COLORS, PAINTSTRUCT,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW, SetDllDirectoryW};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, SetFocus, VK_CONTROL, VK_MENU, VK_SHIFT};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetWindowLongPtrW, IsIconic, IsWindowVisible,
    KillTimer, MoveWindow, PostMessageW, RegisterClassW, SetTimer, SetWindowLongPtrW, ShowWindow,
    GWLP_USERDATA, SW_HIDE, SW_SHOW, WINDOW_EX_STYLE, WM_CHAR, WM_DESTROY, WM_ERASEBKGND,
    WM_KEYDOWN, WM_KEYUP, WM_KILLFOCUS, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN,
    WM_MBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT, WM_RBUTTONDOWN, WM_RBUTTONUP,
    WM_SETFOCUS, WM_TIMER, WNDCLASSW, WS_CHILD, WS_CLIPCHILDREN, WS_VISIBLE,
};

use crate::browser::host_window::WM_NEXORA_MEDIA_PAGE;
use crate::core::error::{NexoraError, Result};
use crate::engine::ServoBackend;
use crate::media::ultralight_engine::UltralightEngine;

const WM_MOUSEHWHEEL: u32 = 0x020E;

// --- Opaque Ultralight & JavaScriptCore C Types ---
type ULConfig = *mut c_void;
type ULRenderer = *mut c_void;
type ULSession = *mut c_void;

fn require_private_session(session: ULSession) -> Result<ULSession> {
    if session.is_null() {
        return Err(NexoraError::Engine("Private storage unavailable. Tab was not opened.".into()));
    }
    Ok(session)
}

#[test]
fn private_session_never_accepts_default_storage() {
    assert!(require_private_session(std::ptr::null_mut()).is_err());
}
type ULViewConfig = *mut c_void;
type ULView = *mut c_void;
type ULSurface = *mut c_void;
type ULBitmapSurface = *mut c_void;
type ULBitmap = *mut c_void;
type ULString = *mut c_void;
type ULKeyEvent = *mut c_void;
type ULMouseEvent = *mut c_void;
type ULScrollEvent = *mut c_void;

type JSContextRef = *mut c_void;
type JSObjectRef = *mut c_void;
type JSValueRef = *mut c_void;
type JSStringRef = *mut c_void;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct ULIntRect {
    left: c_int,
    top: c_int,
    right: c_int,
    bottom: c_int,
}

impl ULIntRect {
    fn is_empty(&self) -> bool {
        self.right <= self.left || self.bottom <= self.top
    }
}

type JSObjectCallAsFunctionCallback = unsafe extern "C" fn(
    ctx: JSContextRef,
    function: JSObjectRef,
    this_object: JSObjectRef,
    argument_count: usize,
    arguments: *const JSValueRef,
    exception: *mut JSValueRef,
) -> JSValueRef;

type ULChangeTitleCallback = unsafe extern "C" fn(user_data: *mut c_void, caller: ULView, title: ULString);
type ULChangeURLCallback = unsafe extern "C" fn(user_data: *mut c_void, caller: ULView, url: ULString);
type ULBeginLoadingCallback =
    unsafe extern "C" fn(user_data: *mut c_void, caller: ULView, frame_id: u64, is_main_frame: bool, url: ULString);
type ULFinishLoadingCallback =
    unsafe extern "C" fn(user_data: *mut c_void, caller: ULView, frame_id: u64, is_main_frame: bool, url: ULString);
type ULWindowObjectReadyCallback =
    unsafe extern "C" fn(user_data: *mut c_void, caller: ULView, frame_id: u64, is_main_frame: bool, url: ULString);
type ULFailLoadingCallback = unsafe extern "C" fn(
    user_data: *mut c_void,
    caller: ULView,
    frame_id: u64,
    is_main_frame: bool,
    url: ULString,
    description: ULString,
    error_domain: ULString,
    error_code: c_int,
);
type ULCreateChildViewCallback = unsafe extern "C" fn(
    user_data: *mut c_void,
    caller: ULView,
    opener_url: ULString,
    target_url: ULString,
    is_popup: bool,
    popup_rect: ULIntRect,
) -> ULView;
type ULChangeCursorCallback = unsafe extern "C" fn(user_data: *mut c_void, caller: ULView, cursor: c_int);
type ULUpdateHistoryCallback = unsafe extern "C" fn(user_data: *mut c_void, caller: ULView);
type ULAddConsoleMessageCallback = unsafe extern "C" fn(
    user_data: *mut c_void,
    caller: ULView,
    source: c_int,
    level: c_int,
    message: ULString,
    line_number: c_uint,
    column_number: c_uint,
    source_id: ULString,
);

const K_MOUSE_MOVED: c_int = 0;
const K_MOUSE_DOWN: c_int = 1;
const K_MOUSE_UP: c_int = 2;

const K_MOUSE_BTN_NONE: c_int = 0;
const K_MOUSE_BTN_LEFT: c_int = 1;
const K_MOUSE_BTN_MIDDLE: c_int = 2;
const K_MOUSE_BTN_RIGHT: c_int = 3;

const K_KEY_UP: c_int = 1;
const K_KEY_RAW_DOWN: c_int = 2;
const K_KEY_CHAR: c_int = 3;

const K_SCROLL_BY_PIXEL: c_int = 0;

const IDT_ULTRALIGHT_TICK: usize = 7001;

struct UltralightApi {
    _mod_ulcore: HMODULE,
    _mod_webcore: HMODULE,
    _mod_ultralight: HMODULE,
    _mod_appcore: HMODULE,

    // AppCore
    ul_enable_platform_font_loader: unsafe extern "C" fn(),
    ul_enable_platform_file_system: unsafe extern "C" fn(base_dir: ULString),
    ul_enable_default_logger: unsafe extern "C" fn(log_path: ULString),

    // Strings
    ul_create_string_utf8: unsafe extern "C" fn(str_ptr: *const c_char, len: usize) -> ULString,
    ul_destroy_string: unsafe extern "C" fn(s: ULString),
    ul_string_get_data: unsafe extern "C" fn(s: ULString) -> *const c_char,
    ul_string_get_length: unsafe extern "C" fn(s: ULString) -> usize,

    // Config & Renderer
    ul_create_config: unsafe extern "C" fn() -> ULConfig,
    ul_destroy_config: unsafe extern "C" fn(cfg: ULConfig),
    ul_config_set_cache_path: unsafe extern "C" fn(cfg: ULConfig, cache_path: ULString),
    ul_config_set_resource_path_prefix: unsafe extern "C" fn(cfg: ULConfig, prefix: ULString),
    ul_config_set_memory_cache_size: unsafe extern "C" fn(cfg: ULConfig, size: c_uint),
    ul_config_set_page_cache_size: unsafe extern "C" fn(cfg: ULConfig, size: c_uint),
    ul_config_set_bitmap_alignment: unsafe extern "C" fn(cfg: ULConfig, align: c_uint),
    ul_create_renderer: unsafe extern "C" fn(cfg: ULConfig) -> ULRenderer,
    ul_destroy_renderer: unsafe extern "C" fn(r: ULRenderer),
    ul_update: unsafe extern "C" fn(r: ULRenderer),
    ul_refresh_display: unsafe extern "C" fn(r: ULRenderer, display_id: c_uint),
    ul_render: unsafe extern "C" fn(r: ULRenderer),

    // ViewConfig & View
    ul_create_view_config: unsafe extern "C" fn() -> ULViewConfig,
    ul_destroy_view_config: unsafe extern "C" fn(vc: ULViewConfig),
    ul_view_config_set_is_accelerated: unsafe extern "C" fn(vc: ULViewConfig, accel: bool),
    ul_view_config_set_enable_images: unsafe extern "C" fn(vc: ULViewConfig, enabled: bool),
    ul_view_config_set_enable_javascript: unsafe extern "C" fn(vc: ULViewConfig, enabled: bool),
    ul_view_config_set_user_agent: unsafe extern "C" fn(vc: ULViewConfig, ua: ULString),
    ul_create_view: unsafe extern "C" fn(
        r: ULRenderer,
        w: c_uint,
        h: c_uint,
        vc: ULViewConfig,
        session: ULSession,
    ) -> ULView,
    ul_destroy_view: unsafe extern "C" fn(v: ULView),
    ul_view_load_html: unsafe extern "C" fn(v: ULView, html: ULString),
    ul_view_get_url: unsafe extern "C" fn(v: ULView) -> ULString,
    ul_view_get_title: unsafe extern "C" fn(v: ULView) -> ULString,
    ul_view_load_url: unsafe extern "C" fn(v: ULView, url: ULString),
    ul_view_resize: unsafe extern "C" fn(v: ULView, w: c_uint, h: c_uint),
    ul_view_reload: unsafe extern "C" fn(v: ULView),
    ul_view_focus: unsafe extern "C" fn(v: ULView),
    ul_view_unfocus: unsafe extern "C" fn(v: ULView),
    ul_view_set_needs_paint: unsafe extern "C" fn(v: ULView, needs: bool),
    ul_view_get_device_scale: unsafe extern "C" fn(v: ULView) -> f64,
    ul_view_set_device_scale: unsafe extern "C" fn(v: ULView, scale: f64),
    ul_view_can_go_back: unsafe extern "C" fn(v: ULView) -> bool,
    ul_view_can_go_forward: unsafe extern "C" fn(v: ULView) -> bool,
    ul_view_go_back: unsafe extern "C" fn(v: ULView),
    ul_view_go_forward: unsafe extern "C" fn(v: ULView),
    ul_create_session: unsafe extern "C" fn(r: ULRenderer, is_persistent: bool, name: ULString) -> ULSession,
    ul_destroy_session: unsafe extern "C" fn(s: ULSession),
    ul_view_evaluate_script: unsafe extern "C" fn(v: ULView, js: ULString, ex: *mut ULString) -> ULString,
    ul_view_lock_js_context: unsafe extern "C" fn(v: ULView) -> JSContextRef,
    ul_view_unlock_js_context: unsafe extern "C" fn(v: ULView),
    ul_view_get_surface: unsafe extern "C" fn(v: ULView) -> ULSurface,

    // Callbacks
    ul_view_set_change_title_callback: unsafe extern "C" fn(v: ULView, cb: ULChangeTitleCallback, ud: *mut c_void),
    ul_view_set_change_url_callback: unsafe extern "C" fn(v: ULView, cb: ULChangeURLCallback, ud: *mut c_void),
    ul_view_set_begin_loading_callback: unsafe extern "C" fn(v: ULView, cb: ULBeginLoadingCallback, ud: *mut c_void),
    ul_view_set_finish_loading_callback: unsafe extern "C" fn(v: ULView, cb: ULFinishLoadingCallback, ud: *mut c_void),
    ul_view_set_window_object_ready_callback:
        unsafe extern "C" fn(v: ULView, cb: ULWindowObjectReadyCallback, ud: *mut c_void),
    ul_view_set_fail_loading_callback:
        unsafe extern "C" fn(v: ULView, cb: ULFailLoadingCallback, ud: *mut c_void),
    ul_view_set_create_child_view_callback:
        unsafe extern "C" fn(v: ULView, cb: ULCreateChildViewCallback, ud: *mut c_void),
    ul_view_set_change_cursor_callback:
        unsafe extern "C" fn(v: ULView, cb: ULChangeCursorCallback, ud: *mut c_void),
    ul_view_set_update_history_callback:
        unsafe extern "C" fn(v: ULView, cb: ULUpdateHistoryCallback, ud: *mut c_void),
    ul_view_set_add_console_message_callback:
        unsafe extern "C" fn(v: ULView, cb: ULAddConsoleMessageCallback, ud: *mut c_void),

    // Surface / Bitmap
    ul_surface_get_dirty_bounds: unsafe extern "C" fn(s: ULSurface) -> ULIntRect,
    ul_surface_clear_dirty_bounds: unsafe extern "C" fn(s: ULSurface),
    ul_bitmap_surface_get_bitmap: unsafe extern "C" fn(s: ULBitmapSurface) -> ULBitmap,
    ul_bitmap_get_width: unsafe extern "C" fn(b: ULBitmap) -> c_uint,
    ul_bitmap_get_height: unsafe extern "C" fn(b: ULBitmap) -> c_uint,
    ul_bitmap_get_row_bytes: unsafe extern "C" fn(b: ULBitmap) -> c_uint,
    ul_bitmap_lock_pixels: unsafe extern "C" fn(b: ULBitmap) -> *mut c_void,
    ul_bitmap_unlock_pixels: unsafe extern "C" fn(b: ULBitmap),

    // Input Events
    ul_create_mouse_event: unsafe extern "C" fn(ty: c_int, x: c_int, y: c_int, btn: c_int) -> ULMouseEvent,
    ul_destroy_mouse_event: unsafe extern "C" fn(e: ULMouseEvent),
    ul_view_fire_mouse_event: unsafe extern "C" fn(v: ULView, e: ULMouseEvent),
    ul_create_scroll_event: unsafe extern "C" fn(ty: c_int, dx: c_int, dy: c_int) -> ULScrollEvent,
    ul_destroy_scroll_event: unsafe extern "C" fn(e: ULScrollEvent),
    ul_view_fire_scroll_event: unsafe extern "C" fn(v: ULView, e: ULScrollEvent),
    ul_create_key_event_windows:
        unsafe extern "C" fn(ty: c_int, wp: usize, lp: isize, is_sys: bool) -> ULKeyEvent,
    ul_destroy_key_event: unsafe extern "C" fn(e: ULKeyEvent),
    ul_view_fire_key_event: unsafe extern "C" fn(v: ULView, e: ULKeyEvent),

    // JavaScriptCore (exported by WebCore.dll)
    js_string_create_utf8: unsafe extern "C" fn(s: *const c_char) -> JSStringRef,
    js_string_release: unsafe extern "C" fn(s: JSStringRef),
    js_string_get_max_utf8_size: unsafe extern "C" fn(s: JSStringRef) -> usize,
    js_string_get_utf8: unsafe extern "C" fn(s: JSStringRef, buf: *mut u8, size: usize) -> usize,
    js_context_get_global_object: unsafe extern "C" fn(ctx: JSContextRef) -> JSObjectRef,
    js_object_make: unsafe extern "C" fn(ctx: JSContextRef, cls: *mut c_void, data: *mut c_void) -> JSObjectRef,
    js_object_make_fn: unsafe extern "C" fn(
        ctx: JSContextRef,
        name: JSStringRef,
        cb: JSObjectCallAsFunctionCallback,
    ) -> JSObjectRef,
    js_object_set_property: unsafe extern "C" fn(
        ctx: JSContextRef,
        obj: JSObjectRef,
        name: JSStringRef,
        val: JSValueRef,
        attrs: u32,
        ex: *mut JSValueRef,
    ),
    js_value_to_number: unsafe extern "C" fn(ctx: JSContextRef, val: JSValueRef, ex: *mut JSValueRef) -> f64,
    js_value_to_string_copy: unsafe extern "C" fn(ctx: JSContextRef, val: JSValueRef, ex: *mut JSValueRef) -> JSStringRef,
    js_value_make_undefined: unsafe extern "C" fn(ctx: JSContextRef) -> JSValueRef,
}

unsafe fn load_sym<T>(module: HMODULE, name: &[u8]) -> Result<T> {
    let c_name = CStr::from_bytes_with_nul(name)
        .map_err(|_| NexoraError::Engine("Invalid symbol name".into()))?;
    let proc = GetProcAddress(module, windows::core::PCSTR(c_name.as_ptr() as *const u8))
        .ok_or_else(|| NexoraError::Engine(format!("Missing Ultralight symbol: {:?}", c_name)))?;
    Ok(std::mem::transmute_copy(&proc))
}

unsafe fn load_dll(path: &std::path::Path) -> Result<HMODULE> {
    let wide: Vec<u16> = path.to_string_lossy().encode_utf16().chain(std::iter::once(0)).collect();
    LoadLibraryW(PCWSTR(wide.as_ptr()))
        .map_err(|e| NexoraError::Engine(format!("Failed to load {:?}: {}", path, e)))
}

impl UltralightApi {
    fn load(bin_dir: &PathBuf) -> Result<Self> {
        unsafe {
            let wide_dir: Vec<u16> = bin_dir.to_string_lossy().encode_utf16().chain(std::iter::once(0)).collect();
            let _ = SetDllDirectoryW(PCWSTR(wide_dir.as_ptr()));

            let res = (|| {
                let mod_ulcore = load_dll(&bin_dir.join("UltralightCore.dll"))?;
                let mod_webcore = load_dll(&bin_dir.join("WebCore.dll"))?;
                let mod_ul = load_dll(&bin_dir.join("Ultralight.dll"))?;
                let mod_appcore = load_dll(&bin_dir.join("AppCore.dll"))?;

                Ok(Self {
                    _mod_ulcore: mod_ulcore,
                    _mod_webcore: mod_webcore,
                    _mod_ultralight: mod_ul,
                    _mod_appcore: mod_appcore,

                    ul_enable_platform_font_loader: load_sym(mod_appcore, b"ulEnablePlatformFontLoader\0")?,
                    ul_enable_platform_file_system: load_sym(mod_appcore, b"ulEnablePlatformFileSystem\0")?,
                    ul_enable_default_logger: load_sym(mod_appcore, b"ulEnableDefaultLogger\0")?,

                    ul_create_string_utf8: load_sym(mod_ul, b"ulCreateStringUTF8\0")?,
                    ul_destroy_string: load_sym(mod_ul, b"ulDestroyString\0")?,
                    ul_string_get_data: load_sym(mod_ul, b"ulStringGetData\0")?,
                    ul_string_get_length: load_sym(mod_ul, b"ulStringGetLength\0")?,

                    ul_create_config: load_sym(mod_ul, b"ulCreateConfig\0")?,
                    ul_destroy_config: load_sym(mod_ul, b"ulDestroyConfig\0")?,
                    ul_config_set_cache_path: load_sym(mod_ul, b"ulConfigSetCachePath\0")?,
                    ul_config_set_resource_path_prefix: load_sym(mod_ul, b"ulConfigSetResourcePathPrefix\0")?,
                    ul_config_set_memory_cache_size: load_sym(mod_ul, b"ulConfigSetMemoryCacheSize\0")?,
                    ul_config_set_page_cache_size: load_sym(mod_ul, b"ulConfigSetPageCacheSize\0")?,
                    ul_config_set_bitmap_alignment: load_sym(mod_ul, b"ulConfigSetBitmapAlignment\0")?,
                    ul_create_renderer: load_sym(mod_ul, b"ulCreateRenderer\0")?,
                    ul_destroy_renderer: load_sym(mod_ul, b"ulDestroyRenderer\0")?,
                    ul_update: load_sym(mod_ul, b"ulUpdate\0")?,
                    ul_refresh_display: load_sym(mod_ul, b"ulRefreshDisplay\0")?,
                    ul_render: load_sym(mod_ul, b"ulRender\0")?,

                    ul_create_view_config: load_sym(mod_ul, b"ulCreateViewConfig\0")?,
                    ul_destroy_view_config: load_sym(mod_ul, b"ulDestroyViewConfig\0")?,
                    ul_view_config_set_is_accelerated: load_sym(mod_ul, b"ulViewConfigSetIsAccelerated\0")?,
                    ul_view_config_set_enable_images: load_sym(mod_ul, b"ulViewConfigSetEnableImages\0")?,
                    ul_view_config_set_enable_javascript: load_sym(mod_ul, b"ulViewConfigSetEnableJavaScript\0")?,
                    ul_view_config_set_user_agent: load_sym(mod_ul, b"ulViewConfigSetUserAgent\0")?,
                    ul_create_view: load_sym(mod_ul, b"ulCreateView\0")?,
                    ul_destroy_view: load_sym(mod_ul, b"ulDestroyView\0")?,
                    ul_view_load_html: load_sym(mod_ul, b"ulViewLoadHTML\0")?,
                    ul_view_get_url: load_sym(mod_ul, b"ulViewGetURL\0")?,
                    ul_view_get_title: load_sym(mod_ul, b"ulViewGetTitle\0")?,
                    ul_view_load_url: load_sym(mod_ul, b"ulViewLoadURL\0")?,
                    ul_view_resize: load_sym(mod_ul, b"ulViewResize\0")?,
                    ul_view_reload: load_sym(mod_ul, b"ulViewReload\0")?,
                    ul_view_focus: load_sym(mod_ul, b"ulViewFocus\0")?,
                    ul_view_unfocus: load_sym(mod_ul, b"ulViewUnfocus\0")?,
                    ul_view_set_needs_paint: load_sym(mod_ul, b"ulViewSetNeedsPaint\0")?,
                    ul_view_get_device_scale: load_sym(mod_ul, b"ulViewGetDeviceScale\0")?,
                    ul_view_set_device_scale: load_sym(mod_ul, b"ulViewSetDeviceScale\0")?,
                    ul_view_can_go_back: load_sym(mod_ul, b"ulViewCanGoBack\0")?,
                    ul_view_can_go_forward: load_sym(mod_ul, b"ulViewCanGoForward\0")?,
                    ul_view_go_back: load_sym(mod_ul, b"ulViewGoBack\0")?,
                    ul_view_go_forward: load_sym(mod_ul, b"ulViewGoForward\0")?,
                    ul_create_session: load_sym(mod_ul, b"ulCreateSession\0")?,
                    ul_destroy_session: load_sym(mod_ul, b"ulDestroySession\0")?,
                    ul_view_evaluate_script: load_sym(mod_ul, b"ulViewEvaluateScript\0")?,
                    ul_view_lock_js_context: load_sym(mod_ul, b"ulViewLockJSContext\0")?,
                    ul_view_unlock_js_context: load_sym(mod_ul, b"ulViewUnlockJSContext\0")?,
                    ul_view_get_surface: load_sym(mod_ul, b"ulViewGetSurface\0")?,

                    ul_view_set_change_title_callback: load_sym(mod_ul, b"ulViewSetChangeTitleCallback\0")?,
                    ul_view_set_change_url_callback: load_sym(mod_ul, b"ulViewSetChangeURLCallback\0")?,
                    ul_view_set_begin_loading_callback: load_sym(mod_ul, b"ulViewSetBeginLoadingCallback\0")?,
                    ul_view_set_finish_loading_callback: load_sym(mod_ul, b"ulViewSetFinishLoadingCallback\0")?,
                    ul_view_set_window_object_ready_callback: load_sym(mod_ul, b"ulViewSetWindowObjectReadyCallback\0")?,
                    ul_view_set_fail_loading_callback: load_sym(mod_ul, b"ulViewSetFailLoadingCallback\0")?,
                    ul_view_set_create_child_view_callback: load_sym(mod_ul, b"ulViewSetCreateChildViewCallback\0")?,
                    ul_view_set_change_cursor_callback: load_sym(mod_ul, b"ulViewSetChangeCursorCallback\0")?,
                    ul_view_set_update_history_callback: load_sym(mod_ul, b"ulViewSetUpdateHistoryCallback\0")?,
                    ul_view_set_add_console_message_callback: load_sym(mod_ul, b"ulViewSetAddConsoleMessageCallback\0")?,

                    ul_surface_get_dirty_bounds: load_sym(mod_ul, b"ulSurfaceGetDirtyBounds\0")?,
                    ul_surface_clear_dirty_bounds: load_sym(mod_ul, b"ulSurfaceClearDirtyBounds\0")?,
                    ul_bitmap_surface_get_bitmap: load_sym(mod_ul, b"ulBitmapSurfaceGetBitmap\0")?,
                    ul_bitmap_get_width: load_sym(mod_ul, b"ulBitmapGetWidth\0")?,
                    ul_bitmap_get_height: load_sym(mod_ul, b"ulBitmapGetHeight\0")?,
                    ul_bitmap_get_row_bytes: load_sym(mod_ul, b"ulBitmapGetRowBytes\0")?,
                    ul_bitmap_lock_pixels: load_sym(mod_ul, b"ulBitmapLockPixels\0")?,
                    ul_bitmap_unlock_pixels: load_sym(mod_ul, b"ulBitmapUnlockPixels\0")?,

                    ul_create_mouse_event: load_sym(mod_ul, b"ulCreateMouseEvent\0")?,
                    ul_destroy_mouse_event: load_sym(mod_ul, b"ulDestroyMouseEvent\0")?,
                    ul_view_fire_mouse_event: load_sym(mod_ul, b"ulViewFireMouseEvent\0")?,
                    ul_create_scroll_event: load_sym(mod_ul, b"ulCreateScrollEvent\0")?,
                    ul_destroy_scroll_event: load_sym(mod_ul, b"ulDestroyScrollEvent\0")?,
                    ul_view_fire_scroll_event: load_sym(mod_ul, b"ulViewFireScrollEvent\0")?,
                    ul_create_key_event_windows: load_sym(mod_ul, b"ulCreateKeyEventWindows\0")?,
                    ul_destroy_key_event: load_sym(mod_ul, b"ulDestroyKeyEvent\0")?,
                    ul_view_fire_key_event: load_sym(mod_ul, b"ulViewFireKeyEvent\0")?,

                    js_string_create_utf8: load_sym(mod_webcore, b"JSStringCreateWithUTF8CString\0")?,
                    js_string_release: load_sym(mod_webcore, b"JSStringRelease\0")?,
                    js_string_get_max_utf8_size: load_sym(mod_webcore, b"JSStringGetMaximumUTF8CStringSize\0")?,
                    js_string_get_utf8: load_sym(mod_webcore, b"JSStringGetUTF8CString\0")?,
                    js_context_get_global_object: load_sym(mod_webcore, b"JSContextGetGlobalObject\0")?,
                    js_object_make: load_sym(mod_webcore, b"JSObjectMake\0")?,
                    js_object_make_fn: load_sym(mod_webcore, b"JSObjectMakeFunctionWithCallback\0")?,
                    js_object_set_property: load_sym(mod_webcore, b"JSObjectSetProperty\0")?,
                    js_value_to_number: load_sym(mod_webcore, b"JSValueToNumber\0")?,
                    js_value_to_string_copy: load_sym(mod_webcore, b"JSValueToStringCopy\0")?,
                    js_value_make_undefined: load_sym(mod_webcore, b"JSValueMakeUndefined\0")?,
                })
            })();

            let _ = SetDllDirectoryW(PCWSTR::null());
            res
        }
    }

    unsafe fn make_ul_string(&self, text: &str) -> ULString {
        (self.ul_create_string_utf8)(text.as_ptr() as *const c_char, text.len())
    }

    unsafe fn read_ul_string(&self, s: ULString) -> String {
        if s.is_null() {
            return String::new();
        }
        let len = (self.ul_string_get_length)(s);
        let ptr = (self.ul_string_get_data)(s);
        if ptr.is_null() || len == 0 {
            return String::new();
        }
        let bytes = std::slice::from_raw_parts(ptr as *const u8, len);
        String::from_utf8_lossy(bytes).into_owned()
    }
}

struct TabCallbackState {
    api: Rc<UltralightApi>,
    parent_hwnd: HWND,
    viewport_hwnd: HWND,
    viewport_state_ptr: *mut ViewportWndState,
    tab_id: usize,
    is_internal: Cell<bool>,
    is_muted: Cell<bool>,
    zoom: Cell<f64>,
    is_private: Cell<bool>,
    retained_for_media: Cell<bool>,
    pending_restore_scroll: Cell<Option<(i32, i32)>>,
    internal_url: RefCell<String>,
    pending_media_url: RefCell<Option<String>>,
}

impl TabCallbackState {
    fn queue_media_page(&self, url: String) {
        let mut pending = self.pending_media_url.borrow_mut();
        if pending.replace(url).is_none() {
            unsafe { let _ = PostMessageW(self.parent_hwnd, WM_NEXORA_MEDIA_PAGE, WPARAM(self.tab_id), LPARAM(0)); }
        }
    }

    fn bump_viewport_activity(&self) {
        if !self.viewport_state_ptr.is_null() {
            unsafe {
                (*self.viewport_state_ptr).bump_activity(self.viewport_hwnd);
            }
        }
    }
}

// Match the destination, excluding query strings and fragments that merely mention a video URL.
fn is_media_url(url: &str) -> bool {
    let Some((scheme, rest)) = url.split_once("://") else { return false };
    let remote = scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https");
    if !remote && !scheme.eq_ignore_ascii_case("file") { return false; }
    let clean = rest.split(['?', '#']).next().unwrap_or("");
    let (authority, path) = clean.split_once('/').unwrap_or((clean, ""));
    let host = authority.rsplit('@').next().unwrap_or("").split(':').next().unwrap_or("").to_ascii_lowercase();
    let video_site = ["youtube.com", "youtube-nocookie.com", "youtu.be", "vimeo.com"]
        .iter().any(|site| host == *site || host.strip_suffix(site).is_some_and(|prefix| prefix.ends_with('.')));
    let media_file = path.rsplit_once('.').is_some_and(|(_, ext)| {
        matches!(ext.to_ascii_lowercase().as_str(), "mp4" | "webm" | "ogv" | "mov" | "m4v")
    });
    (remote && video_site) || media_file
}

struct UltralightTabView {
    view: ULView,
    session: Option<ULSession>,
    state: Box<TabCallbackState>,
    last_active: Cell<Instant>,
}

struct ViewportWndState {
    api: Rc<UltralightApi>,
    renderer: ULRenderer,
    parent_hwnd: HWND,
    active_view: Cell<ULView>,
    last_activity: Cell<Instant>,
    is_loading: Cell<bool>,
    visible: Cell<bool>,
    timer_interval_ms: Cell<u32>,
    last_paused_update: Cell<Instant>,
    scroll_accum_x: Cell<f64>,
    scroll_accum_y: Cell<f64>,
    last_frame: Cell<Instant>,
    scroll_frame: Cell<bool>,
}

impl ViewportWndState {
    fn set_cadence(&self, hwnd: HWND, ms: u32) {
        if self.timer_interval_ms.get() != ms {
            self.timer_interval_ms.set(ms);
            unsafe {
                let _ = SetTimer(hwnd, IDT_ULTRALIGHT_TICK, ms, None);
            }
        }
    }

    fn bump_activity(&self, hwnd: HWND) {
        self.last_activity.set(Instant::now());
        if self.visible.get() {
            self.set_cadence(hwnd, 8);
        }
    }
}

pub struct UltralightBackend {
    lifetime: Rc<()>,
    api: Rc<UltralightApi>,
    renderer: ULRenderer,
    parent_hwnd: HWND,
    viewport_hwnd: HWND,
    viewport_state_ptr: *mut ViewportWndState,
    pub(crate) media: OnceCell<ServoBackend>,
    data_dir: PathBuf,
    tab_views: RefCell<HashMap<usize, UltralightTabView>>,
    active_tab_id: Cell<Option<usize>>,
    bounds: Cell<RECT>,
}

impl UltralightBackend {
    pub fn new(parent_hwnd: HWND, initial_bounds: RECT, user_data_dir: &PathBuf) -> Result<Self> {
        let (bin_dir, base_dir) = UltralightEngine::resolve_runtime_paths().ok_or_else(|| {
            NexoraError::Engine(
                "Ultralight C SDK binaries (Ultralight.dll, WebCore.dll, AppCore.dll) were not found in runtimes/ultralight/bin or application folder.".into(),
            )
        })?;

        log::info!(
            "[Ultralight] Loading native C SDK FFI from {:?} (base resources: {:?})",
            bin_dir,
            base_dir
        );

        let api = Rc::new(UltralightApi::load(&bin_dir)?);

        unsafe {
            (api.ul_enable_platform_font_loader)();
            let base_str = base_dir.to_string_lossy().into_owned();
            let ul_base = api.make_ul_string(&base_str);
            (api.ul_enable_platform_file_system)(ul_base);
            (api.ul_destroy_string)(ul_base);

            if let Ok(paths) = crate::app::application::ApplicationPaths::resolve() {
                let log_path = paths.logs_dir.join("ultralight.log");
                let log_str = log_path.to_string_lossy().into_owned();
                let ul_log = api.make_ul_string(&log_str);
                (api.ul_enable_default_logger)(ul_log);
                (api.ul_destroy_string)(ul_log);
            }

            let cfg = (api.ul_create_config)();
            let res_prefix = api.make_ul_string("resources/");
            (api.ul_config_set_resource_path_prefix)(cfg, res_prefix);
            (api.ul_destroy_string)(res_prefix);

            let ul_cache_dir = user_data_dir.join("UltralightCache");
            let _ = std::fs::create_dir_all(&ul_cache_dir);
            let cache_str = ul_cache_dir.to_string_lossy().into_owned();
            let ul_cache = api.make_ul_string(&cache_str);
            (api.ul_config_set_cache_path)(cfg, ul_cache);
            (api.ul_destroy_string)(ul_cache);

            // Tight unpadded BGRA rows (width * 4) + 64MB memory cache so modern JS apps don't thrash
            (api.ul_config_set_bitmap_alignment)(cfg, 0);
            (api.ul_config_set_memory_cache_size)(cfg, 64 * 1024 * 1024);
            (api.ul_config_set_page_cache_size)(cfg, 4);

            let renderer = (api.ul_create_renderer)(cfg);
            (api.ul_destroy_config)(cfg);

            if renderer.is_null() {
                return Err(NexoraError::Engine("ulCreateRenderer returned NULL".into()));
            }


            Self::viewport(api,renderer,Rc::new(()),parent_hwnd,initial_bounds,user_data_dir)
        }
    }
    pub(crate) fn sibling(&self,parent:HWND,bounds:RECT,url:&str)->Result<Self>{
        let peer=Self::viewport(self.api.clone(),self.renderer,self.lifetime.clone(),parent,bounds,&self.data_dir)?;
        peer.create_tab_view(1,url,bounds,true)?;
        Ok(peer)
    }
    fn viewport(api:Rc<UltralightApi>,renderer:ULRenderer,lifetime:Rc<()>,parent_hwnd:HWND,initial_bounds:RECT,user_data_dir:&PathBuf)->Result<Self>{
        unsafe {
            let hinstance = GetModuleHandleW(None)
                .map_err(|e| NexoraError::Win32(format!("GetModuleHandleW failed: {}", e)))?;
            let class_name = w!("NexoraUltralightViewportClass");
            let wc = WNDCLASSW {
                lpfnWndProc: Some(Self::viewport_wnd_proc),
                hInstance: hinstance.into(),
                lpszClassName: class_name,
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);

            let w = (initial_bounds.right - initial_bounds.left).max(1);
            let h = (initial_bounds.bottom - initial_bounds.top).max(1);
            let viewport_hwnd = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                class_name,
                w!("UltralightViewport"),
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
            .map_err(|e| NexoraError::Win32(format!("Failed to create Ultralight viewport HWND: {}", e)))?;

            let vp_state = Box::new(ViewportWndState {
                api: api.clone(),
                renderer,
                parent_hwnd,
                active_view: Cell::new(std::ptr::null_mut()),
                last_activity: Cell::new(Instant::now()),
                is_loading: Cell::new(false),
                visible: Cell::new(true),
                timer_interval_ms: Cell::new(8),
                last_paused_update: Cell::new(Instant::now()),
                scroll_accum_x: Cell::new(0.0),
                scroll_accum_y: Cell::new(0.0),
                last_frame: Cell::new(Instant::now()),
                scroll_frame: Cell::new(false),
            });
            let viewport_state_ptr = Box::into_raw(vp_state);
            SetWindowLongPtrW(viewport_hwnd, GWLP_USERDATA, viewport_state_ptr as isize);

            // 120 Hz active renderer tick timer (steps down automatically to 100ms idle / 500ms paused)
            let _ = SetTimer(viewport_hwnd, IDT_ULTRALIGHT_TICK, 8, None);

            log::info!("[Ultralight] Native Renderer + Viewport HWND initialized cleanly.");

            Ok(Self {
                lifetime,
                api,
                renderer,
                parent_hwnd,
                viewport_hwnd,
                viewport_state_ptr,
                media: OnceCell::new(),
                data_dir: user_data_dir.clone(),
                tab_views: RefCell::new(HashMap::new()),
                active_tab_id: Cell::new(None),
                bounds: Cell::new(initial_bounds),
            })
        }
    }

    pub fn create_tab_view(
        &self,
        tab_id: usize,
        initial_url: &str,
        bounds: RECT,
        make_active: bool,
    ) -> Result<()> {
        if self.has_tab_view(tab_id) {
            if make_active {
                self.switch_to_tab(tab_id, bounds)?;
            }
            return Ok(());
        }

        let w = (bounds.right - bounds.left).max(1) as u32;
        let h = (bounds.bottom - bounds.top).max(1) as u32;

        let (tab_muted, tab_zoom, tab_private) = unsafe {
            let ptr = GetWindowLongPtrW(self.parent_hwnd, GWLP_USERDATA)
                as *mut crate::browser::host_window::WindowContext;
            if !ptr.is_null() {
                (*ptr)
                    .tab_manager
                    .borrow()
                    .get_tab(tab_id)
                    .map(|t| (t.is_muted, t.zoom_factor, t.is_private))
                    .unwrap_or((false, 1.0, false))
            } else {
                (false, 1.0, false)
            }
        };

        unsafe {
            let vc = (self.api.ul_create_view_config)();
            (self.api.ul_view_config_set_is_accelerated)(vc, false); // CPU offscreen surface for instant GDI blit
            (self.api.ul_view_config_set_enable_images)(vc, true);
            (self.api.ul_view_config_set_enable_javascript)(vc, true);
            let ua = self.api.make_ul_string(
                "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.4 Safari/605.1.15",
            );
            (self.api.ul_view_config_set_user_agent)(vc, ua);
            (self.api.ul_destroy_string)(ua);

            let private_session = if tab_private {
                let sname = self.api.make_ul_string(&format!("nexora-private-{:p}-{}", self.parent_hwnd.0, tab_id));
                let sess = (self.api.ul_create_session)(self.renderer, false, sname);
                (self.api.ul_destroy_string)(sname);
                match require_private_session(sess) {
                    Ok(session) => Some(session),
                    Err(error) => {
                        (self.api.ul_destroy_view_config)(vc);
                        return Err(error);
                    }
                }
            } else {
                None
            };

            let view = (self.api.ul_create_view)(
                self.renderer,
                w,
                h,
                vc,
                private_session.unwrap_or(std::ptr::null_mut()),
            );
            (self.api.ul_destroy_view_config)(vc);
            if view.is_null() {
                if let Some(sess) = private_session {
                    (self.api.ul_destroy_session)(sess);
                }
                return Err(NexoraError::Engine(format!(
                    "ulCreateView returned NULL for tab #{}",
                    tab_id
                )));
            }

            if (tab_zoom - 1.0).abs() > 0.001 {
                (self.api.ul_view_set_device_scale)(view, tab_zoom);
            }

            let mut state = Box::new(TabCallbackState {
                api: self.api.clone(),
                parent_hwnd: self.parent_hwnd,
                viewport_hwnd: self.viewport_hwnd,
                viewport_state_ptr: self.viewport_state_ptr,
                tab_id,
                is_internal: Cell::new(initial_url.starts_with("nexora://")),
                is_muted: Cell::new(tab_muted),
                zoom: Cell::new(tab_zoom),
                is_private: Cell::new(tab_private),
                retained_for_media: Cell::new(false),
                pending_restore_scroll: Cell::new(None),
                internal_url: RefCell::new(initial_url.to_string()),
                pending_media_url: RefCell::new(None),
            });
            let ud_ptr = (&mut *state) as *mut TabCallbackState as *mut c_void;

            (self.api.ul_view_set_change_title_callback)(view, Self::on_change_title, ud_ptr);
            (self.api.ul_view_set_change_url_callback)(view, Self::on_change_url, ud_ptr);
            (self.api.ul_view_set_begin_loading_callback)(view, Self::on_begin_loading, ud_ptr);
            (self.api.ul_view_set_finish_loading_callback)(view, Self::on_finish_loading, ud_ptr);
            (self.api.ul_view_set_window_object_ready_callback)(view, Self::on_window_object_ready, ud_ptr);
            (self.api.ul_view_set_fail_loading_callback)(view, Self::on_fail_loading, ud_ptr);
            (self.api.ul_view_set_create_child_view_callback)(view, Self::on_create_child_view, ud_ptr);
            (self.api.ul_view_set_change_cursor_callback)(view, Self::on_change_cursor, ud_ptr);
            (self.api.ul_view_set_update_history_callback)(view, Self::on_update_history, ud_ptr);
            (self.api.ul_view_set_add_console_message_callback)(view, Self::on_console_message, ud_ptr);

            self.tab_views
                .borrow_mut()
                .insert(tab_id, UltralightTabView { view, session: private_session, state, last_active: Cell::new(Instant::now()) });
        }

        self.navigate_tab(tab_id, initial_url)?;

        if make_active {
            self.switch_to_tab(tab_id, bounds)?;
        }

        log::info!("[Ultralight] Created tab view #{} ({}x{})", tab_id, w, h);
        Ok(())
    }

    pub fn is_media_tab(&self, id: usize) -> bool {
        self.media.get().is_some_and(|media| media.has_tab_view(id))
    }

    pub fn attach_media_window(&self, raw: isize, id: usize) {
        if let Some(media) = self.media.get() {
            media.attach_child_hwnd(raw, id);
        }
    }

    // Run outside the WebKit callback stack so the originating ULView can be safely released.
    pub fn open_pending_media(&self, id: usize) {
        let url = self.tab_views.borrow().get(&id)
            .and_then(|tab| tab.state.pending_media_url.take());
        let Some(url) = url else { return };
        if let Err(err) = self.open_media(id, &url) {
            log::warn!("[Ultralight] Video renderer failed: {}", err);
            if let Some(tab) = self.tab_views.borrow().get(&id) {
                // Keep the article and unsaved fields intact when the player fails.
                tab.state.retained_for_media.set(false);
            }
            unsafe {
                    windows::Win32::UI::WindowsAndMessaging::MessageBoxW(self.parent_hwnd,
                        windows::core::w!("The video player could not start. Check the Servo runtime and try again."),
                        windows::core::w!("Nexora"), windows::Win32::UI::WindowsAndMessaging::MB_ICONWARNING);
            }
        }
    }

    pub(crate) fn navigate_media(&self,id:usize,url:&str) -> Result<()> {
        self.media.get().ok_or_else(|| NexoraError::Engine("No active media view".into()))?.navigate_tab(id,url)
    }

    pub(crate) fn open_media(&self, id: usize, url: &str) -> Result<()> {
        let bounds = self.bounds.get();
        let (tab_muted, tab_zoom, tab_private, has_retained_article) = {
            let views = self.tab_views.borrow();
            if let Some(tv) = views.get(&id) {
                let ul_url = unsafe { self.api.read_ul_string((self.api.ul_view_get_url)(tv.view)) };
                let retain = !tv.state.is_internal.get()
                    && !ul_url.is_empty()
                    && ul_url != "about:blank"
                    && !is_media_url(&ul_url);
                (tv.state.is_muted.get(), tv.state.zoom.get(), tv.state.is_private.get(), retain)
            } else {
                (false, 1.0, false, false)
            }
        };

        if self.media.get().is_none() {
            let media = ServoBackend::new(self.parent_hwnd, bounds, &self.data_dir, false)?;
            media.set_visible(false);
            let _ = self.media.set(media);
        }
        let media = self.media.get().expect("media renderer initialized");
        let active = self.active_tab_id.get() == Some(id);
        media.create_tab_view_with_privacy(id, url, bounds, active, tab_private)?;
        if has_retained_article {
            if let Some(tv) = self.tab_views.borrow().get(&id) {
                    let (sx, sy) = self.query_view_scroll(tv.view);
                    unsafe {
                        let ptr = GetWindowLongPtrW(self.parent_hwnd, GWLP_USERDATA)
                            as *mut crate::browser::host_window::WindowContext;
                        if !ptr.is_null() {
                            let mut tabs = (*ptr).tab_manager.borrow_mut();
                            if let Some(tab) = tabs.get_tab_mut(id) {
                                tab.update_scroll(sx, sy);
                                tab.push_history_for(url, crate::tabs::tab::EngineKind::Servo);
                                tab.url = url.to_string();
                            }
                        }
                    }
                    tv.state.retained_for_media.set(true);
            }
        } else {
            self.destroy_native_view(id);
        }
        media.set_tab_muted(id, tab_muted);
        let _ = media.set_tab_zoom(id, tab_zoom);
        if active {
            self.switch_to_tab(id, bounds)?;
        }
        Ok(())
    }

    /// Returns from the Servo media view back to the retained Ultralight article view,
    /// restoring reading scroll position, zoom, and mute state cleanly.
    pub fn return_from_media(&self, tab_id: usize) -> Result<bool> {
        let can_restore = self
            .tab_views
            .borrow()
            .get(&tab_id)
            .is_some_and(|tv| tv.state.retained_for_media.get());
        if !can_restore {
            return Ok(false);
        }

        let (media_muted, media_zoom) = if let Some(media) = self.media.get() {
            let m = media.is_tab_muted(tab_id);
            let z = media.get_tab_zoom(tab_id);
            media.close_tab_view(tab_id);
            (m, z)
        } else {
            (false, 1.0)
        };

        let restored_meta = if let Some(tv) = self.tab_views.borrow().get(&tab_id) {
            tv.state.retained_for_media.set(false);
            tv.state.is_muted.set(media_muted);
            tv.state.zoom.set(media_zoom);
            unsafe {
                (self.api.ul_view_set_device_scale)(tv.view, media_zoom);
                (self.api.ul_view_set_needs_paint)(tv.view, true);
                let url = self.api.read_ul_string((self.api.ul_view_get_url)(tv.view));
                let title = self.api.read_ul_string((self.api.ul_view_get_title)(tv.view));
                Some((url, title))
            }
        } else {
            None
        };

        if let Some((url, title)) = restored_meta {
            unsafe {
                let ptr = GetWindowLongPtrW(self.parent_hwnd, GWLP_USERDATA)
                    as *mut crate::browser::host_window::WindowContext;
                if !ptr.is_null() {
                    let mut tabs = (*ptr).tab_manager.borrow_mut();
                    let is_active = tabs.active_tab_id() == Some(tab_id);
                    if let Some(tab) = tabs.get_tab_mut(tab_id) {
                        if !url.is_empty() {
                            tab.url = url.clone();
                        }
                        if !title.is_empty() {
                            tab.title = title.clone();
                        }
                        tab.media_active = false;
                        tab.playback = None;
                        tab.set_active_pip(false);
                    }
                    drop(tabs);
                    if is_active {
                        if !url.is_empty() {
                            if let Some(ref chrome) = (*ptr).chrome {
                                chrome.set_omnibox_text(&url);
                            }
                        }
                        if !title.is_empty() {
                            let full_title = format!("{} - Nexora [Ultralight]", title);
                            let wide: Vec<u16> = full_title.encode_utf16().chain(std::iter::once(0)).collect();
                            let _ = windows::Win32::UI::WindowsAndMessaging::SetWindowTextW(
                                self.parent_hwnd,
                                PCWSTR(wide.as_ptr()),
                            );
                        }
                    }
                }
            }
        }

        self.set_tab_muted(tab_id, media_muted);
        let bounds = self.bounds.get();
        self.switch_to_tab(tab_id, bounds)?;
        Ok(true)
    }

    pub fn has_retained_article_view(&self, tab_id: usize) -> bool {
        self.tab_views
            .borrow()
            .get(&tab_id)
            .is_some_and(|tv| tv.state.retained_for_media.get())
    }

    pub fn render_cadence_ms(&self) -> u32 {
        unsafe {
            if self.viewport_state_ptr.is_null() {
                return 0;
            }
            (*self.viewport_state_ptr).timer_interval_ms.get()
        }
    }

    pub fn close_tab_view(&self, tab_id: usize) {
        if let Some(media) = self.media.get() {
            media.close_tab_view(tab_id);
        }
        self.destroy_native_view(tab_id);
        if self.active_tab_id.get() == Some(tab_id) {
            self.active_tab_id.set(None);
        }
    }

    fn destroy_native_view(&self, tab_id: usize) {
        if let Some(tv) = self.tab_views.borrow_mut().remove(&tab_id) {
            unsafe {
                if GetWindowLongPtrW(self.viewport_hwnd, GWLP_USERDATA) == self.viewport_state_ptr as isize
                    && (*self.viewport_state_ptr).active_view.get() == tv.view {
                    (*self.viewport_state_ptr).active_view.set(std::ptr::null_mut());
                }
                (self.api.ul_destroy_view)(tv.view);
                if let Some(sess) = tv.session {
                    (self.api.ul_destroy_session)(sess);
                }
            }
            log::info!("[Ultralight] Destroyed view for tab #{}", tab_id);
        }
    }

    pub fn protects_work(&self, id: usize) -> bool {
        if let Some(player) = self.media.get().filter(|p| p.has_tab_view(id)) {
            return player.protects_work(id) || self.tab_views.borrow().contains_key(&id);
        }
        let Some(view) = self.tab_views.borrow().get(&id).map(|t| t.view) else { return true };
        if self.active_tab_id.get() == Some(id) || view.is_null() { return true; }
        unsafe {
            let script = self.api.make_ul_string(concat!("(function(){",include_str!("servo_idle.js"),"})()"));
            let mut exception = std::ptr::null_mut();
            let value = (self.api.ul_view_evaluate_script)(view,script,&mut exception);
            (self.api.ul_destroy_string)(script);
            !exception.is_null() || value.is_null() || self.api.read_ul_string(value) != "true"
        }
    }

    pub fn suspend_tab_view(&self, tab_id: usize) {
        if self.protects_work(tab_id) { return; }
        self.close_tab_view(tab_id);
    }

    /// Evicts oldest idle background ULViews when total live views exceed `max_warm`
    /// and they have remained inactive for at least `min_idle_secs`, preserving each
    /// tab's URL, scroll coordinates, zoom, and mute state in `TabManager`.
    pub fn hibernate_idle_views(&self, max_warm: usize, min_idle_secs: u64) -> usize {
        let active_id = self.active_tab_id.get();
        let min_idle = Duration::from_secs(min_idle_secs);
        let mut candidates: Vec<(usize, Instant)> = {
            let views = self.tab_views.borrow();
            let keep = max_warm.max(1);
            if views.len() <= keep {
                return 0;
            }
            let protect = |id: usize| -> bool {
                if Some(id) == active_id || self.is_media_tab(id) {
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
            views
                .iter()
                .filter(|(&id, tv)| {
                    !tv.state.retained_for_media.get()
                        && tv.last_active.get().elapsed() >= min_idle
                        && !protect(id)
                })
                .map(|(&id, tv)| (id, tv.last_active.get()))
                .collect()
        };

        let over = self.tab_views.borrow().len().saturating_sub(max_warm.max(1));
        if over == 0 || candidates.is_empty() {
            return 0;
        }
        candidates.sort_by_key(|&(_, last)| last);
        let to_evict: Vec<usize> = candidates.into_iter().take(over).map(|(id, _)| id).collect();
        let mut evicted = 0;
        for tid in to_evict {
            if self.protects_work(tid) {continue;}
            let scroll = self
                .tab_views
                .borrow()
                .get(&tid)
                .map(|tv| self.query_view_scroll(tv.view));
            if let Some((sx, sy)) = scroll {
                unsafe {
                    let ptr = GetWindowLongPtrW(self.parent_hwnd, GWLP_USERDATA)
                        as *mut crate::browser::host_window::WindowContext;
                    if !ptr.is_null() {
                        if let Some(tab) = (*ptr).tab_manager.borrow_mut().get_tab_mut(tid) {
                            if tab.suspend(){tab.suspension_reason=Some("Idle Ultralight view");}
                            tab.update_scroll(sx, sy);
                            if sx != 0 || sy != 0 {
                                tab.pending_restore_scroll = Some((sx, sy));
                            }
                        }
                    }
                }
            }
            self.destroy_native_view(tid);
            evicted += 1;
        }
        if evicted > 0 {
            log::info!("[Ultralight] Hibernated {} idle background view(s) (max_warm={}).", evicted, max_warm);
        }
        evicted
    }

    pub fn has_tab_view(&self, tab_id: usize) -> bool {
        self.tab_views.borrow().contains_key(&tab_id) || self.is_media_tab(tab_id)
    }

    pub fn switch_to_tab(&self, tab_id: usize, bounds: RECT) -> Result<()> {
        self.active_tab_id.set(Some(tab_id));
        self.bounds.set(bounds);
        if let Some(media) = self.media.get() {
            let uses_media = media.has_tab_view(tab_id);
            media.set_visible(uses_media);
            self.set_visible(!uses_media);
            if uses_media {
                return media.switch_to_tab(tab_id, bounds);
            }
        }
        if !self.has_tab_view(tab_id) {
            let target_url = unsafe {
                let ptr = GetWindowLongPtrW(self.parent_hwnd, GWLP_USERDATA)
                    as *mut crate::browser::host_window::WindowContext;
                if !ptr.is_null() {
                    (*ptr)
                        .tab_manager
                        .borrow()
                        .get_tab(tab_id)
                        .map(|t| t.url.clone())
                        .unwrap_or_else(|| "nexora://home".to_string())
                } else {
                    "nexora://home".to_string()
                }
            };
            self.create_tab_view(tab_id, &target_url, bounds, true)?;
            return Ok(());
        }

        let w = (bounds.right - bounds.left).max(1) as u32;
        let h = (bounds.bottom - bounds.top).max(1) as u32;
        if let Some(tv) = self.tab_views.borrow().get(&tab_id) {
            tv.last_active.set(Instant::now());
            unsafe {
                (self.api.ul_view_resize)(tv.view, w, h);
                (self.api.ul_view_set_device_scale)(tv.view, tv.state.zoom.get());
                (self.api.ul_view_set_needs_paint)(tv.view, true);
                if !self.viewport_state_ptr.is_null() {
                    (*self.viewport_state_ptr).active_view.set(tv.view);
                    (*self.viewport_state_ptr).bump_activity(self.viewport_hwnd);
                }
            }
        }
        let _ = self.set_bounds(bounds.left, bounds.top, w as i32, h as i32);
        unsafe {
            let _ = InvalidateRect(self.viewport_hwnd, None, false);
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
        if let Some(media) = self.media.get() {
            if self.active_tab_id.get().is_some_and(|id| media.has_tab_view(id)) {
                return media.set_bounds(x, y, w, h);
            }
        }
        unsafe {
            let _ = MoveWindow(self.viewport_hwnd, x, y, w, h, true);
            if let Some(active_id) = self.active_tab_id.get() {
                if let Some(tv) = self.tab_views.borrow().get(&active_id) {
                    (self.api.ul_view_resize)(tv.view, w as u32, h as u32);
                    (self.api.ul_view_set_needs_paint)(tv.view, true);
                }
            }
            let _ = InvalidateRect(self.viewport_hwnd, None, false);
        }
        Ok(())
    }

    pub fn notify_parent_position_changed(&self) {}

    pub fn navigate(&self, target_url: &str) -> Result<()> {
        let active_id = self.active_tab_id.get().unwrap_or(1);
        self.navigate_tab(active_id, target_url)
    }

    pub fn navigate_tab(&self, tab_id: usize, target_url: &str) -> Result<()> {
        let clean_url = target_url.trim_end_matches('/');
        if let Some(media) = self.media.get() {
            if media.has_tab_view(tab_id) {
                if is_media_url(target_url) {
                    return media.navigate_tab(tab_id, target_url);
                }
                media.close_tab_view(tab_id);
                if self.active_tab_id.get() == Some(tab_id) {
                    self.set_visible(true);
                    media.set_visible(false);
                }
            }
        }
        if !self.has_tab_view(tab_id) {
            return self.create_tab_view(tab_id, target_url, self.bounds.get(), self.active_tab_id.get() == Some(tab_id));
        }
        if let Some(tab) = self.tab_views.borrow().get(&tab_id) {
            tab.state.pending_media_url.take();
            if is_media_url(target_url) {
                tab.state.queue_media_page(target_url.to_string());
                return Ok(());
            }
        }

        if let Some(html) = crate::engine::WebViewEngine::internal_for_window(clean_url,unsafe{crate::browser::host_window::private_window::is_private(self.parent_hwnd)}) {
            if let Some(tv) = self.tab_views.borrow().get(&tab_id) {
                tv.state.is_internal.set(true);
                unsafe {
                    let ptr = GetWindowLongPtrW(self.parent_hwnd, GWLP_USERDATA)
                        as *mut crate::browser::host_window::WindowContext;
                    if !ptr.is_null() {
                        (*ptr).tab_manager.borrow_mut().update_url(tab_id, clean_url);
                    }
                }
                *tv.state.internal_url.borrow_mut() = clean_url.to_string();
                unsafe {
                    let ul_html = self.api.make_ul_string(&html);
                    (self.api.ul_view_load_html)(tv.view, ul_html);
                    (self.api.ul_destroy_string)(ul_html);
                    (self.api.ul_view_set_needs_paint)(tv.view, true);
                }
            }
            return Ok(());
        }

        if let Some(tv) = self.tab_views.borrow().get(&tab_id) {
            tv.state.retained_for_media.set(false);
            tv.state.is_internal.set(false);
            *tv.state.internal_url.borrow_mut() = target_url.to_string();
            tv.state.bump_viewport_activity();
            unsafe {
                let ul_url = self.api.make_ul_string(target_url);
                (self.api.ul_view_load_url)(tv.view, ul_url);
                (self.api.ul_destroy_string)(ul_url);
            }
        }
        Ok(())
    }

    fn query_view_scroll(&self, view: ULView) -> (i32, i32) {
        if view.is_null() {
            return (0, 0);
        }
        unsafe {
            let js = self.api.make_ul_string("(window.scrollX|0)+','+(window.scrollY|0)");
            let mut ex = std::ptr::null_mut();
            let res = (self.api.ul_view_evaluate_script)(view, js, &mut ex);
            (self.api.ul_destroy_string)(js);
            if ex.is_null() && !res.is_null() {
                let s = self.api.read_ul_string(res);
                if let Some((x, y)) = s.split_once(',') {
                    return (x.trim().parse().unwrap_or(0), y.trim().parse().unwrap_or(0));
                }
            }
        }
        (0, 0)
    }

    pub fn can_go_back_tab(&self, tab_id: usize) -> bool {
        if let Some(media) = self.media.get().filter(|m| m.has_tab_view(tab_id)) {
            if media.can_go_back_tab(tab_id) {
                return true;
            }
            if self.tab_views.borrow().get(&tab_id).is_some_and(|tv| tv.state.retained_for_media.get()) {
                return true;
            }
            return false;
        }
        self.tab_views.borrow().get(&tab_id).is_some_and(|tv| unsafe {
            (self.api.ul_view_can_go_back)(tv.view)
        })
    }

    pub fn can_go_forward_tab(&self, tab_id: usize) -> bool {
        if let Some(media) = self.media.get().filter(|m| m.has_tab_view(tab_id)) {
            return media.can_go_forward_tab(tab_id);
        }
        self.tab_views.borrow().get(&tab_id).is_some_and(|tv| unsafe {
            (self.api.ul_view_can_go_forward)(tv.view)
        })
    }

    pub fn go_back_tab(&self, tab_id: usize) -> Result<bool> {
        if let Some(media) = self.media.get().filter(|m| m.has_tab_view(tab_id)) {
            if media.can_go_back_tab(tab_id) {
                return media.go_back_tab(tab_id);
            }
            if self.return_from_media(tab_id)? {
                return Ok(true);
            }
            return Ok(false);
        }
        if let Some(tv) = self.tab_views.borrow().get(&tab_id) {
            unsafe {
                if (self.api.ul_view_can_go_back)(tv.view) {
                    let restore_scroll = {
                        let ptr = GetWindowLongPtrW(self.parent_hwnd, GWLP_USERDATA)
                            as *mut crate::browser::host_window::WindowContext;
                        if !ptr.is_null() {
                            (*ptr).tab_manager.borrow().get_tab(tab_id).and_then(|t| t.pending_restore_scroll)
                        } else {
                            None
                        }
                    };
                    tv.state.pending_restore_scroll.set(restore_scroll);
                    tv.state.bump_viewport_activity();
                    (self.api.ul_view_go_back)(tv.view);
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    pub fn go_forward_tab(&self, tab_id: usize) -> Result<bool> {
        if let Some(media) = self.media.get().filter(|m| m.has_tab_view(tab_id)) {
            return media.go_forward_tab(tab_id);
        }
        if let Some(tv) = self.tab_views.borrow().get(&tab_id) {
            unsafe {
                if (self.api.ul_view_can_go_forward)(tv.view) {
                    let restore_scroll = {
                        let ptr = GetWindowLongPtrW(self.parent_hwnd, GWLP_USERDATA)
                            as *mut crate::browser::host_window::WindowContext;
                        if !ptr.is_null() {
                            (*ptr).tab_manager.borrow().get_tab(tab_id).and_then(|t| t.pending_restore_scroll)
                        } else {
                            None
                        }
                    };
                    tv.state.pending_restore_scroll.set(restore_scroll);
                    tv.state.bump_viewport_activity();
                    (self.api.ul_view_go_forward)(tv.view);
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    pub fn reload(&self) -> Result<()> {
        let active_id = self.active_tab_id.get().unwrap_or(1);
        self.reload_tab(active_id)
    }

    pub fn reload_tab(&self, tab_id: usize) -> Result<()> {
        if let Some(media) = self.media.get().filter(|m| m.has_tab_view(tab_id)) {
            return media.reload_tab(tab_id);
        }
        let internal_url_opt = self.tab_views.borrow().get(&tab_id).and_then(|tv| {
            if tv.state.is_internal.get() {
                Some(tv.state.internal_url.borrow().clone())
            } else {
                None
            }
        });
        if let Some(url) = internal_url_opt {
            return self.navigate_tab(tab_id, &url);
        }
        if let Some(tv) = self.tab_views.borrow().get(&tab_id) {
            tv.state.bump_viewport_activity();
            unsafe {
                (self.api.ul_view_reload)(tv.view);
            }
        }
        Ok(())
    }

    pub fn execute_script(&self, script: &str) -> Result<()> {
        if let Some(active_id) = self.active_tab_id.get() {
            return self.execute_script_tab(active_id, script);
        }
        Ok(())
    }

    pub fn execute_script_tab(&self, tab_id: usize, script: &str) -> Result<()> {
        if let Some(media) = self.media.get().filter(|m| m.has_tab_view(tab_id)) {
            return media.execute_script_tab(tab_id, script);
        }
        if let Some(tv) = self.tab_views.borrow().get(&tab_id) {
            unsafe {
                let ul_js = self.api.make_ul_string(script);
                let mut ex = std::ptr::null_mut();
                let _ = (self.api.ul_view_evaluate_script)(tv.view, ul_js, &mut ex);
                (self.api.ul_destroy_string)(ul_js);
            }
        }
        Ok(())
    }

    pub fn set_tab_muted(&self, tab_id: usize, muted: bool) {
        if let Some(tv) = self.tab_views.borrow().get(&tab_id) {
            tv.state.is_muted.set(muted);
            let js = crate::media::audio_mute::mute_js_snippet(muted);
            unsafe {
                let ul_js = self.api.make_ul_string(&js);
                let mut ex = std::ptr::null_mut();
                let _ = (self.api.ul_view_evaluate_script)(tv.view, ul_js, &mut ex);
                (self.api.ul_destroy_string)(ul_js);
            }
        }
        if let Some(media) = self.media.get().filter(|m| m.has_tab_view(tab_id)) {
            media.set_tab_muted(tab_id, muted);
        }
    }

    pub fn is_tab_muted(&self, tab_id: usize) -> bool {
        if let Some(media) = self.media.get().filter(|m| m.has_tab_view(tab_id)) {
            return media.is_tab_muted(tab_id);
        }
        self.tab_views
            .borrow()
            .get(&tab_id)
            .map(|tv| tv.state.is_muted.get())
            .unwrap_or(false)
    }

    pub fn set_tab_zoom(&self, tab_id: usize, zoom: f64) -> Result<()> {
        let clamped = zoom.clamp(0.25, 5.0);
        if let Some(tv) = self.tab_views.borrow().get(&tab_id) {
            tv.state.zoom.set(clamped);
            tv.state.bump_viewport_activity();
            unsafe {
                (self.api.ul_view_set_device_scale)(tv.view, clamped);
                (self.api.ul_view_set_needs_paint)(tv.view, true);
                let _ = InvalidateRect(self.viewport_hwnd, None, false);
            }
        }
        if let Some(media) = self.media.get().filter(|m| m.has_tab_view(tab_id)) {
            media.set_tab_zoom(tab_id, clamped)?;
        }
        Ok(())
    }

    pub fn get_tab_zoom(&self, tab_id: usize) -> f64 {
        if let Some(media) = self.media.get().filter(|m| m.has_tab_view(tab_id)) {
            return media.get_tab_zoom(tab_id);
        }
        self.tab_views
            .borrow()
            .get(&tab_id)
            .map(|tv| unsafe { (self.api.ul_view_get_device_scale)(tv.view) })
            .unwrap_or(1.0)
    }

    pub fn set_tab_private(&self, tab_id: usize, is_private: bool) {
        if let Some(tv) = self.tab_views.borrow().get(&tab_id) {
            tv.state.is_private.set(is_private);
        }
        if let Some(media) = self.media.get().filter(|m| m.has_tab_view(tab_id)) {
            media.set_tab_private(tab_id, is_private);
        }
    }

    pub fn is_audio_playing(&self) -> bool {
        false
    }
    pub fn set_audio_muted(&self, muted: bool) {
        if let Some(active_id) = self.active_tab_id.get() {
            self.set_tab_muted(active_id, muted);
        }
    }

    pub fn set_visible(&self, visible: bool) {
        if !self.viewport_state_ptr.is_null() {
            unsafe {
                (*self.viewport_state_ptr).visible.set(visible);
                if visible {
                    (*self.viewport_state_ptr).bump_activity(self.viewport_hwnd);
                } else {
                    (*self.viewport_state_ptr).set_cadence(self.viewport_hwnd, 500);
                }
            }
        }
        unsafe {
            let _ = ShowWindow(self.viewport_hwnd, if visible { SW_SHOW } else { SW_HIDE });
        }
    }

    // --- Ultralight Callbacks & JavaScriptCore Bridge ---

    unsafe extern "C" fn js_post_message(
        ctx: JSContextRef,
        _function: JSObjectRef,
        _this_object: JSObjectRef,
        argument_count: usize,
        arguments: *const JSValueRef,
        _exception: *mut JSValueRef,
    ) -> JSValueRef {
        let mut ret = std::ptr::null_mut();
        ACTIVE_JSC_ENV.with(|cell| {
            if let Some((api_ptr, parent_hwnd)) = *cell.borrow() {
                let api = &*api_ptr;
                if argument_count >= 2 && !arguments.is_null() {
                    let arg_tab = *arguments;
                    let arg_msg = *arguments.add(1);
                    let mut ex = std::ptr::null_mut();
                    let tab_id = (api.js_value_to_number)(ctx, arg_tab, &mut ex) as usize;
                    let js_str = (api.js_value_to_string_copy)(ctx, arg_msg, &mut ex);
                    if !js_str.is_null() {
                        let max_len = (api.js_string_get_max_utf8_size)(js_str);
                        let mut buf = vec![0u8; max_len.max(1)];
                        let written = (api.js_string_get_utf8)(js_str, buf.as_mut_ptr(), buf.len());
                        (api.js_string_release)(js_str);
                        if written > 0 {
                            let s = CStr::from_bytes_until_nul(&buf[..written])
                                .map(|c| c.to_string_lossy().into_owned())
                                .unwrap_or_default();
                            crate::browser::HostWindow::post_ipc_message(parent_hwnd.0 as isize, tab_id, s);
                        }
                    }
                }
                ret = (api.js_value_make_undefined)(ctx);
            }
        });
        ret
    }

    unsafe extern "C" fn on_window_object_ready(
        user_data: *mut c_void,
        caller: ULView,
        _frame_id: u64,
        is_main_frame: bool,
        _url: ULString,
    ) {
        if !is_main_frame || user_data.is_null() {
            return;
        }
        let st = &*(user_data as *mut TabCallbackState);
        let api = &st.api;

        // Always inject lightweight Web API compatibility shims (IntersectionObserver,
        // ResizeObserver, HTMLMediaElement/HTMLVideoElement, etc.) before page scripts run.
        let ul_poly = api.make_ul_string(crate::engine::web_polyfills::MODERN_WEB_POLYFILL_JS);
        let mut poly_ex = std::ptr::null_mut();
        let _ = (api.ul_view_evaluate_script)(caller, ul_poly, &mut poly_ex);
        if !poly_ex.is_null() {
            let ex_str = api.read_ul_string(poly_ex);
            if !ex_str.is_empty() {
                log::warn!("[Ultralight Tab #{}] Polyfill eval warning: {}", st.tab_id, ex_str);
            }
        }
        (api.ul_destroy_string)(ul_poly);

        // Apply per-tab zoom and mute guard before scripts run
        (api.ul_view_set_device_scale)(caller, st.zoom.get());
        let mute_js = api.make_ul_string(&crate::media::audio_mute::mute_js_snippet(st.is_muted.get()));
        let mut mute_ex = std::ptr::null_mut();
        let _ = (api.ul_view_evaluate_script)(caller, mute_js, &mut mute_ex);
        (api.ul_destroy_string)(mute_js);

        // Only expose window.chrome.webview IPC bridge to internal nexora:// pages.
        // Exposing `window.chrome` on external websites causes sites like YouTube/Google
        // to take Chromium-only JS branches that break in WebKit.
        if !st.is_internal.get() {
            // Wait for explicit Play intent on embedded <video> or video embed <iframe> before
            // handing off to Servo, and report scroll coordinates for Back restoration.
            let detect = api.make_ul_string(r#"(function () {
                if (!/^https?:$/.test(location.protocol) && location.protocol !== 'file:') return;
                function emitScroll() {
                    console.debug('__nexora_scroll:' + (window.scrollX | 0) + ',' + (window.scrollY | 0));
                }
                var scrollTimer = null;
                window.addEventListener('scroll', function() {
                    if (!scrollTimer) {
                        scrollTimer = setTimeout(function() { scrollTimer = null; emitScroll(); }, 100);
                    }
                }, { passive: true });
                window.addEventListener('pagehide', emitScroll);

                function resolveVideoUrl(el) {
                    if (!el) return location.href;
                    var u = el.currentSrc || el.src;
                    if (!u) {
                        var srcEl = el.querySelector('source[src]');
                        if (srcEl) u = srcEl.src;
                    }
                    if (!u || /^blob:|^data:/i.test(u)) return location.href;
                    try { return new URL(u, location.href).href; } catch (_) { return location.href; }
                }
                function triggerPlay(url) {
                    emitScroll();
                    console.info('__nexora_play_media:' + url);
                }

                // Decoder-less WebKit can reject play before emitting a play event.
                function requestPlayer(el) {
                    if (!el || !/^(VIDEO|AUDIO)$/.test(el.tagName)) return;
                    if (!el.hasAttribute('data-nexora-handing-off')) {
                        el.setAttribute('data-nexora-handing-off', '1');
                        triggerPlay(location.href);
                        setTimeout(function() { el.removeAttribute('data-nexora-handing-off'); }, 1000);
                    }
                }
                document.addEventListener('click', function(ev) {
                    if (ev.isTrusted) requestPlayer(ev.target);
                }, true);
                // Parser-created elements in VIDEO=OFF builds have no media prototype.
                // Bind them as well as elements created by the site's JavaScript.
                function bindPlayers() {
                    document.querySelectorAll('video[controls],audio[controls]').forEach(function(el) {
                        if (el.hasAttribute('data-nexora-bound')) return;
                        el.setAttribute('data-nexora-bound', '1');
                        if (typeof el.canPlayType !== 'function' || !(el instanceof HTMLMediaElement)) {
                            el.play = function() {
                                requestPlayer(el);
                                return Promise.resolve();
                            };
                            var button = document.createElement('button');
                            button.type = 'button';
                            button.textContent = el.tagName === 'VIDEO' ? 'Play video' : 'Play audio';
                            button.addEventListener('click', function() { requestPlayer(el); });
                            el.insertAdjacentElement('afterend', button);
                            if (el.hasAttribute('autoplay') && el.hasAttribute('muted')) requestPlayer(el);
                        }
                    });
                }
                // Listen for explicit Play on <video> elements (button click or script .play())
                document.addEventListener('play', function(ev) {
                    var t = ev && ev.target;
                    if (t && t.tagName === 'VIDEO' && !t.getAttribute('data-nexora-handing-off')) {
                        t.setAttribute('data-nexora-handing-off', '1');
                        try { t.pause(); } catch (_) {}
                        triggerPlay(resolveVideoUrl(t));
                        setTimeout(function() { try { t.removeAttribute('data-nexora-handing-off'); } catch (_) {} }, 500);
                    }
                }, true);

                // For embedded YouTube/Vimeo iframes, overlay a click-to-play trigger so scrolling past never hands off
                var iframeSel = 'iframe[src*="youtube.com/embed/"], iframe[src*="youtube-nocookie.com/embed/"], iframe[src*="player.vimeo.com/"]';
                function bindEmbeds() {
                    bindPlayers();
                    var frames = document.querySelectorAll(iframeSel);
                    for (var i = 0; i < frames.length; i++) {
                        var fr = frames[i];
                        if (fr.getAttribute('data-nexora-embed-bound')) continue;
                        fr.setAttribute('data-nexora-embed-bound', '1');
                        var wrap = fr.parentElement;
                        if (wrap && getComputedStyle(wrap).position === 'static') {
                            wrap.style.position = 'relative';
                        }
                        var btn = document.createElement('button');
                        btn.type = 'button';
                        btn.textContent = 'Play in Nexora';
                        btn.style.cssText = 'position:absolute;right:12px;bottom:12px;z-index:2147483647;background:#19191B;color:#EDEDED;border:1px solid #3F3F46;border-radius:6px;padding:6px 12px;font:500 12px/1.2 Segoe UI,sans-serif;cursor:pointer;';
                        (function(srcUrl, b) {
                            b.addEventListener('click', function(e) {
                                e.preventDefault();
                                e.stopPropagation();
                                triggerPlay(srcUrl || location.href);
                            });
                        })(fr.src, btn);
                        if (wrap) wrap.appendChild(btn);
                    }
                }
                if (document.readyState === 'loading') {
                    document.addEventListener('DOMContentLoaded', bindEmbeds, { once: true });
                } else {
                    bindEmbeds();
                }
                if (typeof MutationObserver !== 'undefined') {
                    new MutationObserver(function(records) {
                        if (records.some(function(record) {
                            return record.type === 'attributes' || Array.prototype.some.call(record.addedNodes, function(node) {
                                return node.nodeType === 1 && (node.matches('video,audio,iframe') || node.querySelector('video,audio,iframe'));
                            });
                        })) bindEmbeds();
                    }).observe(document.documentElement || document, {
                        subtree: true, childList: true, attributes: true, attributeFilter: ['controls']
                    });
                }
            })()"#);
            let _ = (api.ul_view_evaluate_script)(caller, detect, &mut poly_ex);
            (api.ul_destroy_string)(detect);
            return;
        }
        ACTIVE_JSC_ENV.with(|cell| {
            *cell.borrow_mut() = Some((Rc::as_ptr(&st.api), st.parent_hwnd));
        });

        let ctx = (api.ul_view_lock_js_context)(caller);
        let global = (api.js_context_get_global_object)(ctx);

        let send_name = CString::new("__nexora_send").unwrap();
        let js_send_str = (api.js_string_create_utf8)(send_name.as_ptr());
        let send_fn = (api.js_object_make_fn)(ctx, js_send_str, Self::js_post_message);
        (api.js_object_set_property)(ctx, global, js_send_str, send_fn, 0, std::ptr::null_mut());
        (api.js_string_release)(js_send_str);
        (api.ul_view_unlock_js_context)(caller);

        // Bind tab-scoped window.chrome.webview.postMessage cleanly
        let bridge_js = format!(
            "window.chrome=window.chrome||{{}};window.chrome.webview={{postMessage:function(m){{if(window.__nexora_send)window.__nexora_send({},String(m));}}}};",
            st.tab_id
        );
        let bridge_js = bridge_js + include_str!("../media/media_events.js");
        let ul_js = api.make_ul_string(&bridge_js);
        let mut ex = std::ptr::null_mut();
        let _ = (api.ul_view_evaluate_script)(caller, ul_js, &mut ex);
        (api.ul_destroy_string)(ul_js);
    }

    unsafe extern "C" fn on_fail_loading(
        user_data: *mut c_void,
        caller: ULView,
        _frame_id: u64,
        is_main_frame: bool,
        url: ULString,
        description: ULString,
        error_domain: ULString,
        error_code: c_int,
    ) {
        if !is_main_frame || user_data.is_null() {
            return;
        }
        let st = &*(user_data as *mut TabCallbackState);
        let url_str = st.api.read_ul_string(url);
        let desc_str = st.api.read_ul_string(description);
        let dom_str = st.api.read_ul_string(error_domain);
        log::warn!(
            "[Ultralight Tab #{}] Failed to load '{}': {} ({} #{})",
            st.tab_id, url_str, desc_str, dom_str, error_code
        );

        let ptr = GetWindowLongPtrW(st.parent_hwnd, GWLP_USERDATA)
            as *mut crate::browser::host_window::WindowContext;
        if !ptr.is_null() {
            let is_active = (*ptr).tab_manager.borrow().active_tab_id() == Some(st.tab_id);
            (*ptr).tab_manager.borrow_mut().set_loading(st.tab_id, false);
            if let Some(t)=(*ptr).tab_manager.borrow_mut().get_tab_mut(st.tab_id){t.failed_loads=t.failed_loads.saturating_add(1);t.page_issue=Some("Ultralight load failed");}
            if is_active {
                (*ptr).stop_loader_timer(st.parent_hwnd);
            }
        }

        // Preserve failed URL in omnibox while rendering Nexora dark error page
        st.is_internal.set(true);
        *st.internal_url.borrow_mut() = url_str.clone();
        let err_label = if desc_str.is_empty() {
            format!("{} ({})", dom_str, error_code)
        } else {
            format!("{} ({} #{})", desc_str, dom_str, error_code)
        };
        let err_html = crate::engine::WebViewEngine::render_error_page(&url_str, &err_label);
        let ul_html = st.api.make_ul_string(&err_html);
        (st.api.ul_view_load_html)(caller, ul_html);
        (st.api.ul_destroy_string)(ul_html);
        (st.api.ul_view_set_needs_paint)(caller, true);
    }

    unsafe extern "C" fn on_create_child_view(
        user_data: *mut c_void,
        caller: ULView,
        _opener_url: ULString,
        target_url: ULString,
        _is_popup: bool,
        _popup_rect: ULIntRect,
    ) -> ULView {
        if !user_data.is_null() {
            let st = &*(user_data as *mut TabCallbackState);
            let url_str = st.api.read_ul_string(target_url);
            if !url_str.is_empty() {
                log::info!("[Ultralight Tab #{}] Navigating target=_blank link: {}", st.tab_id, url_str);
                st.is_internal.set(false);
                (st.api.ul_view_load_url)(caller, target_url);
            }
        }
        std::ptr::null_mut()
    }

    unsafe extern "C" fn on_change_cursor(user_data: *mut c_void, _caller: ULView, cursor: c_int) {
        if user_data.is_null() {
            return;
        }
        let res = match cursor {
            2 => windows::Win32::UI::WindowsAndMessaging::IDC_HAND,
            3 => windows::Win32::UI::WindowsAndMessaging::IDC_IBEAM,
            4 => windows::Win32::UI::WindowsAndMessaging::IDC_WAIT,
            _ => windows::Win32::UI::WindowsAndMessaging::IDC_ARROW,
        };
        if let Ok(hcur) = windows::Win32::UI::WindowsAndMessaging::LoadCursorW(None, res) {
            let _ = windows::Win32::UI::WindowsAndMessaging::SetCursor(hcur);
        }
    }

    unsafe extern "C" fn on_update_history(user_data: *mut c_void, _caller: ULView) {
        if user_data.is_null() {
            return;
        }
        let st = &*(user_data as *mut TabCallbackState);
        st.bump_viewport_activity();
        let _ = InvalidateRect(st.parent_hwnd, None, false);
    }

    unsafe extern "C" fn on_console_message(
        user_data: *mut c_void,
        _caller: ULView,
        _source: c_int,
        level: c_int,
        message: ULString,
        line_number: c_uint,
        _column_number: c_uint,
        source_id: ULString,
    ) {
        if user_data.is_null() {
            return;
        }
        let st = &*(user_data as *mut TabCallbackState);
        let msg = st.api.read_ul_string(message);
        if let Some(coords) = msg.strip_prefix("__nexora_scroll:") {
            if let Some((x_s, y_s)) = coords.split_once(',') {
                if let (Ok(sx), Ok(sy)) = (x_s.trim().parse::<i32>(), y_s.trim().parse::<i32>()) {
                    let ptr = GetWindowLongPtrW(st.parent_hwnd, GWLP_USERDATA)
                        as *mut crate::browser::host_window::WindowContext;
                    if !ptr.is_null() {
                        if let Some(tab) = (*ptr).tab_manager.borrow_mut().get_tab_mut(st.tab_id) {
                            tab.update_scroll(sx, sy);
                        }
                    }
                }
            }
            return;
        }
        if !st.is_internal.get() {
            if let Some(video_url) = msg.strip_prefix("__nexora_play_media:") {
                let target = video_url.trim();
                if target.starts_with("https://") || target.starts_with("http://") || target.starts_with("file://") {
                    st.queue_media_page(target.to_string());
                }
                return;
            }
        }
        if level < 2 { return; }
        let src = st.api.read_ul_string(source_id);
        if level == 2 {
            log::warn!("[Ultralight JS Error Tab #{}] {} ({}:{})", st.tab_id, msg, src, line_number);
        } else {
            log::debug!("[Ultralight Console Tab #{}] {} ({}:{})", st.tab_id, msg, src, line_number);
        }
    }

    unsafe extern "C" fn on_change_title(user_data: *mut c_void, _caller: ULView, title: ULString) {
        if user_data.is_null() {
            return;
        }
        let st = &*(user_data as *mut TabCallbackState);
        let title_str = st.api.read_ul_string(title);
        if title_str.is_empty() {
            return;
        }
        let ptr = GetWindowLongPtrW(st.parent_hwnd, GWLP_USERDATA)
            as *mut crate::browser::host_window::WindowContext;
        if !ptr.is_null() {
            let mut tabs = (*ptr).tab_manager.borrow_mut();
            let is_active = tabs.active_tab_id() == Some(st.tab_id);
            if let Some(tab) = tabs.get_tab_mut(st.tab_id) {
                tab.title = title_str.clone();
            }
            drop(tabs);
            if is_active {
                let full_title = format!("{} - Nexora [Ultralight]", title_str);
                let wide: Vec<u16> = full_title.encode_utf16().chain(std::iter::once(0)).collect();
                let _ = windows::Win32::UI::WindowsAndMessaging::SetWindowTextW(
                    st.parent_hwnd,
                    PCWSTR(wide.as_ptr()),
                );
                let _ = InvalidateRect(st.parent_hwnd, None, false);
            }
        }
    }

    unsafe extern "C" fn on_change_url(user_data: *mut c_void, _caller: ULView, url: ULString) {
        if user_data.is_null() {
            return;
        }
        let st = &*(user_data as *mut TabCallbackState);
        let raw_url = st.api.read_ul_string(url);
        if raw_url.is_empty() || (st.is_internal.get() && raw_url == "about:blank") {
            return;
        }
        st.pending_media_url.take();
        if is_media_url(&raw_url) {
            st.queue_media_page(raw_url.clone());
        }
        if raw_url != "about:blank" && !raw_url.starts_with("data:") {
            st.is_internal.set(false);
        }

        let ptr = GetWindowLongPtrW(st.parent_hwnd, GWLP_USERDATA)
            as *mut crate::browser::host_window::WindowContext;
        if !ptr.is_null() {
            let mut tabs = (*ptr).tab_manager.borrow_mut();
            let is_active = tabs.active_tab_id() == Some(st.tab_id);
            if let Some(tab) = tabs.get_tab_mut(st.tab_id) {
                tab.url = raw_url.clone();
                tab.push_history_for(&raw_url, crate::tabs::tab::EngineKind::Ultralight);
            }
            drop(tabs);
            if is_active {
                if let Some(ref chrome) = (*ptr).chrome {
                    chrome.set_omnibox_text(&raw_url);
                }
                let _ = InvalidateRect(st.parent_hwnd, None, false);
            }
        }
    }

    unsafe extern "C" fn on_begin_loading(
        user_data: *mut c_void,
        _caller: ULView,
        _frame_id: u64,
        is_main_frame: bool,
        _url: ULString,
    ) {
        if !is_main_frame || user_data.is_null() {
            return;
        }
        let st = &*(user_data as *mut TabCallbackState);
        if !st.viewport_state_ptr.is_null() {
            (*st.viewport_state_ptr).is_loading.set(true);
            (*st.viewport_state_ptr).bump_activity(st.viewport_hwnd);
        }
        let ptr = GetWindowLongPtrW(st.parent_hwnd, GWLP_USERDATA)
            as *mut crate::browser::host_window::WindowContext;
        if !ptr.is_null() {
            let is_active = (*ptr).tab_manager.borrow().active_tab_id() == Some(st.tab_id);
            (*ptr).tab_manager.borrow_mut().set_loading(st.tab_id, true);
            if st.api.read_ul_string(_url).starts_with("http"){
                if let Some(t)=(*ptr).tab_manager.borrow_mut().get_tab_mut(st.tab_id){t.page_issue=None;}
            }
            if is_active {
                (*ptr).start_loader_timer(st.parent_hwnd);
            }
        }
    }

    unsafe extern "C" fn on_finish_loading(
        user_data: *mut c_void,
        caller: ULView,
        _frame_id: u64,
        is_main_frame: bool,
        _url: ULString,
    ) {
        if !is_main_frame || user_data.is_null() {
            return;
        }
        let st = &*(user_data as *mut TabCallbackState);
        if !st.viewport_state_ptr.is_null() {
            (*st.viewport_state_ptr).is_loading.set(false);
            (*st.viewport_state_ptr).bump_activity(st.viewport_hwnd);
        }

        // Re-apply per-tab zoom and mute across navigations/reloads
        (st.api.ul_view_set_device_scale)(caller, st.zoom.get());
        let mute_js = st.api.make_ul_string(&crate::media::audio_mute::mute_js_snippet(st.is_muted.get()));
        let mut ex = std::ptr::null_mut();
        let _ = (st.api.ul_view_evaluate_script)(caller, mute_js, &mut ex);
        (st.api.ul_destroy_string)(mute_js);

        // Restore saved scroll position if returning from Back/Forward on non-bfcached pages
        if let Some((sx, sy)) = st.pending_restore_scroll.take() {
            let scroll_js = st.api.make_ul_string(&format!(
                "(function(){{ if((window.scrollX|0)===0 && (window.scrollY|0)===0){{ window.scrollTo({}, {}); setTimeout(function(){{ if((window.scrollY|0)===0) window.scrollTo({}, {}); }}, 60); }} }})();",
                sx, sy, sx, sy
            ));
            let mut s_ex = std::ptr::null_mut();
            let _ = (st.api.ul_view_evaluate_script)(caller, scroll_js, &mut s_ex);
            (st.api.ul_destroy_string)(scroll_js);
        }

        let ptr = GetWindowLongPtrW(st.parent_hwnd, GWLP_USERDATA)
            as *mut crate::browser::host_window::WindowContext;
        if !ptr.is_null() {
            let mut tabs = (*ptr).tab_manager.borrow_mut();
            let is_active = tabs.active_tab_id() == Some(st.tab_id);
            tabs.set_loading(st.tab_id, false);
            if let Some(tab) = tabs.get_tab_mut(st.tab_id) {
                if !tab.url.starts_with("data:") && tab.page_issue!=Some("Ultralight load failed"){tab.failed_loads=0;}
                tab.pending_restore_scroll = None;
                tab.record_visit(&tab.url.clone());
            }
            drop(tabs);
            if is_active {
                (*ptr).stop_loader_timer(st.parent_hwnd);
            }
            let _ = InvalidateRect(st.viewport_hwnd, None, false);
        }
    }

    // --- Win32 Viewport Window Procedure ---

    unsafe extern "system" fn viewport_wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut ViewportWndState;
        if ptr.is_null() {
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        let st = &*ptr;

        match msg {
            WM_ERASEBKGND => LRESULT(1),
            WM_TIMER => {
                if wparam.0 == IDT_ULTRALIGHT_TICK {
                    st.scroll_frame.set(false);
                    if st.last_frame.get().elapsed()<Duration::from_millis(7) {return LRESULT(0);}
                    st.last_frame.set(Instant::now());
                    let minimized = IsIconic(st.parent_hwnd).as_bool();
                    let visible = st.visible.get() && IsWindowVisible(hwnd).as_bool();
                    if minimized || !visible {
                        // Throttle work dramatically when minimized or hidden behind Servo media view
                        if st.last_paused_update.get().elapsed() >= Duration::from_millis(450) {
                            st.last_paused_update.set(Instant::now());
                            (st.api.ul_update)(st.renderer);
                        }
                        st.set_cadence(hwnd, if st.is_loading.get() { 500 } else { 1000 });
                        return LRESULT(0);
                    }

                    (st.api.ul_update)(st.renderer);
                    (st.api.ul_refresh_display)(st.renderer, 0);
                    (st.api.ul_render)(st.renderer);
                    let mut had_dirty = false;
                    let view = st.active_view.get();
                    if !view.is_null() {
                        let surface = (st.api.ul_view_get_surface)(view);
                        if !surface.is_null() {
                            let dirty = (st.api.ul_surface_get_dirty_bounds)(surface);
                            if !dirty.is_empty() {
                                had_dirty = true;
                                let dirty_rc = RECT {
                                    left: dirty.left.max(0),
                                    top: dirty.top.max(0),
                                    right: dirty.right.max(dirty.left),
                                    bottom: dirty.bottom.max(dirty.top),
                                };
                                let _ = InvalidateRect(hwnd, Some(&dirty_rc), false);
                            }
                        }
                    }
                    if had_dirty || st.is_loading.get() {
                        st.bump_activity(hwnd);
                    } else if st.last_activity.get().elapsed() > Duration::from_millis(900) {
                        st.set_cadence(hwnd, if st.last_activity.get().elapsed().as_secs() >= 15 { 200 } else { 100 });
                    }
                }
                LRESULT(0)
            }
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let hdc = BeginPaint(hwnd, &mut ps);
                let mut painted = false;
                let view = st.active_view.get();
                if !view.is_null() {
                    let surface = (st.api.ul_view_get_surface)(view);
                    if !surface.is_null() {
                        let bmp = (st.api.ul_bitmap_surface_get_bitmap)(surface);
                        if !bmp.is_null() {
                            let w = (st.api.ul_bitmap_get_width)(bmp);
                            let h = (st.api.ul_bitmap_get_height)(bmp);
                            let rb = (st.api.ul_bitmap_get_row_bytes)(bmp);
                            let pixels = (st.api.ul_bitmap_lock_pixels)(bmp);
                            if !pixels.is_null() && w > 0 && h > 0 {
                                if let Some((rx, ry, rw, rh, stride_px, byte_off)) =
                                    compute_dirty_blit_slice(ps.rcPaint, w, h, rb)
                                {
                                    let bmi = BITMAPINFO {
                                        bmiHeader: BITMAPINFOHEADER {
                                            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                                            biWidth: stride_px,
                                            biHeight: -(rh as i32), // Top-down premultiplied BGRA slice
                                            biPlanes: 1,
                                            biBitCount: 32,
                                            biCompression: BI_RGB.0,
                                            ..Default::default()
                                        },
                                        ..Default::default()
                                    };
                                    let row_ptr = (pixels as *const u8).add(byte_off) as *const c_void;
                                    SetDIBitsToDevice(
                                        hdc,
                                        rx,
                                        ry,
                                        rw,
                                        rh,
                                        rx,
                                        0,
                                        0,
                                        rh,
                                        row_ptr,
                                        &bmi,
                                        DIB_RGB_COLORS,
                                    );
                                    painted = true;
                                }
                            }
                            (st.api.ul_bitmap_unlock_pixels)(bmp);
                        }
                        (st.api.ul_surface_clear_dirty_bounds)(surface);
                    }
                }
                if !painted {
                    let brush = windows::Win32::Graphics::Gdi::CreateSolidBrush(crate::ui::theme::rgb(20, 20, 21));
                    let _ = windows::Win32::Graphics::Gdi::FillRect(hdc, &ps.rcPaint, brush);
                    let _ = windows::Win32::Graphics::Gdi::DeleteObject(brush);
                }
                let _ = EndPaint(hwnd, &ps);
                LRESULT(0)
            }
            WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONDOWN | WM_RBUTTONUP
            | WM_MBUTTONDOWN | WM_MBUTTONUP => {
                st.bump_activity(hwnd);
                let view = st.active_view.get();
                if !view.is_null() {
                    let x = (lparam.0 & 0xffff) as i16 as c_int;
                    let y = ((lparam.0 >> 16) & 0xffff) as i16 as c_int;
                    let (ev_type, btn) = match msg {
                        WM_MOUSEMOVE => (K_MOUSE_MOVED, K_MOUSE_BTN_NONE),
                        WM_LBUTTONDOWN => {
                            let _ = SetFocus(hwnd);
                            (K_MOUSE_DOWN, K_MOUSE_BTN_LEFT)
                        }
                        WM_LBUTTONUP => (K_MOUSE_UP, K_MOUSE_BTN_LEFT),
                        WM_RBUTTONDOWN => {
                            let _ = SetFocus(hwnd);
                            (K_MOUSE_DOWN, K_MOUSE_BTN_RIGHT)
                        }
                        WM_RBUTTONUP => (K_MOUSE_UP, K_MOUSE_BTN_RIGHT),
                        WM_MBUTTONDOWN => (K_MOUSE_DOWN, K_MOUSE_BTN_MIDDLE),
                        _ => (K_MOUSE_UP, K_MOUSE_BTN_MIDDLE),
                    };
                    let evt = (st.api.ul_create_mouse_event)(ev_type, x, y, btn);
                    if !evt.is_null() {
                        (st.api.ul_view_fire_mouse_event)(view, evt);
                        (st.api.ul_destroy_mouse_event)(evt);
                    }
                }
                LRESULT(0)
            }
            WM_MOUSEWHEEL => {
                st.bump_activity(hwnd);
                let ctrl_pressed = (GetKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0;
                if ctrl_pressed {
                    let _ = PostMessageW(st.parent_hwnd, WM_MOUSEWHEEL, wparam, lparam);
                    return LRESULT(0);
                }
                let shift_pressed = (GetKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0;
                let view = st.active_view.get();
                if !view.is_null() {
                    let raw_delta = ((wparam.0 >> 16) & 0xffff) as i16 as f64;
                    let scaled = raw_delta * (100.0 / 120.0);
                    let (px, py) = if shift_pressed {
                        let (px, rem) = step_scroll_accumulator(st.scroll_accum_x.get(), scaled);
                        st.scroll_accum_x.set(rem);
                        (px, 0)
                    } else {
                        let (py, rem) = step_scroll_accumulator(st.scroll_accum_y.get(), scaled);
                        st.scroll_accum_y.set(rem);
                        (0, py)
                    };
                    if px != 0 || py != 0 {
                        let evt = (st.api.ul_create_scroll_event)(K_SCROLL_BY_PIXEL, px, py);
                        if !evt.is_null() {
                            (st.api.ul_view_fire_scroll_event)(view, evt);
                            (st.api.ul_destroy_scroll_event)(evt);
                            // Coalesce wheel bursts into one render request ahead of idle timers.
                            if !st.scroll_frame.replace(true) {
                                let _ = PostMessageW(hwnd,WM_TIMER,WPARAM(IDT_ULTRALIGHT_TICK),LPARAM(0));
                            }
                        }
                    }
                }
                LRESULT(0)
            }
            WM_MOUSEHWHEEL => {
                st.bump_activity(hwnd);
                let view = st.active_view.get();
                if !view.is_null() {
                    let raw_delta = ((wparam.0 >> 16) & 0xffff) as i16 as f64;
                    // Windows positive tilt/swipe is right; WebKit horizontal scroll delta_x < 0 moves right
                    let scaled = -raw_delta * (100.0 / 120.0);
                    let (px, rem) = step_scroll_accumulator(st.scroll_accum_x.get(), scaled);
                    st.scroll_accum_x.set(rem);
                    if px != 0 {
                        let evt = (st.api.ul_create_scroll_event)(K_SCROLL_BY_PIXEL, px, 0);
                        if !evt.is_null() {
                            (st.api.ul_view_fire_scroll_event)(view, evt);
                            (st.api.ul_destroy_scroll_event)(evt);
                            // Coalesce wheel bursts into one render request ahead of idle timers.
                            if !st.scroll_frame.replace(true) {
                                let _ = PostMessageW(hwnd,WM_TIMER,WPARAM(IDT_ULTRALIGHT_TICK),LPARAM(0));
                            }
                        }
                    }
                }
                LRESULT(1)
            }
            WM_KEYDOWN | WM_KEYUP | WM_CHAR => {
                st.bump_activity(hwnd);
                if msg == WM_KEYDOWN {
                    let vk = wparam.0 as u16;
                    let ctrl = (GetKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0;
                    let alt = (GetKeyState(VK_MENU.0 as i32) as u16 & 0x8000) != 0;
                    if is_browser_accelerator(vk, ctrl, alt) {
                        let _ = PostMessageW(st.parent_hwnd, WM_KEYDOWN, wparam, lparam);
                        return LRESULT(0);
                    }
                }
                let view = st.active_view.get();
                if !view.is_null() {
                    let ty = match msg {
                        WM_KEYDOWN => K_KEY_RAW_DOWN,
                        WM_KEYUP => K_KEY_UP,
                        _ => K_KEY_CHAR,
                    };
                    let evt = (st.api.ul_create_key_event_windows)(ty, wparam.0, lparam.0, false);
                    if !evt.is_null() {
                        (st.api.ul_view_fire_key_event)(view, evt);
                        (st.api.ul_destroy_key_event)(evt);
                    }
                }
                LRESULT(0)
            }
            WM_SETFOCUS => {
                let view = st.active_view.get();
                if !view.is_null() {
                    (st.api.ul_view_focus)(view);
                }
                LRESULT(0)
            }
            WM_KILLFOCUS => {
                let view = st.active_view.get();
                if !view.is_null() {
                    (st.api.ul_view_unfocus)(view);
                }
                LRESULT(0)
            }
            WM_DESTROY => {
                let _ = KillTimer(hwnd, IDT_ULTRALIGHT_TICK);
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                let _ = Box::from_raw(ptr);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

impl Drop for UltralightBackend {
    fn drop(&mut self) {
        let keys: Vec<usize> = self.tab_views.borrow().keys().copied().collect();
        for k in keys {
            self.close_tab_view(k);
        }
        unsafe {
            let _ = KillTimer(self.viewport_hwnd, IDT_ULTRALIGHT_TICK);
            let _ = DestroyWindow(self.viewport_hwnd);
            if Rc::strong_count(&self.lifetime)==1 && !self.renderer.is_null() {
                (self.api.ul_destroy_renderer)(self.renderer);
            }
        }
    }
}

fn is_browser_accelerator(vk: u16, ctrl: bool, alt: bool) -> bool {
    if matches!(vk, 0x74 | 0x78 | 0x7A | 0xA6 | 0xA7) {
        return true; // F5, F9, F11, BrowserBack, BrowserForward
    }
    if alt && matches!(vk, 0x25 | 0x27 | 0x44) {
        return true; // Alt+Left, Alt+Right, Alt+D
    }
    if ctrl {
        if matches!(vk, 0x09 | 0x6B | 0x6D | 0xBB | 0xBD | 0x30 | 0x60) {
            return true; // Ctrl+Tab, Zoom +/-/0
        }
        return matches!(
            vk as u8 as char,
            'L' | 'l' | 'T' | 't' | 'W' | 'w' | 'R' | 'r' | 'F' | 'f' | 'G' | 'g'
                | 'K' | 'k' | 'J' | 'j' | 'H' | 'h' | 'B' | 'b' | 'D' | 'd' | 'M' | 'm'
                | 'N' | 'n'
        );
    }
    false
}

thread_local! {
    static ACTIVE_JSC_ENV: RefCell<Option<(*const UltralightApi, HWND)>> = RefCell::new(None);
}

fn step_scroll_accumulator(accum: f64, scaled: f64) -> (i32, f64) {
    let total = accum + scaled;
    let whole = total.trunc() as i32;
    (whole, total - (whole as f64))
}

fn compute_dirty_blit_slice(
    rc_paint: RECT,
    surf_w: u32,
    surf_h: u32,
    row_bytes: u32,
) -> Option<(i32, i32, u32, u32, i32, usize)> {
    if surf_w == 0 || surf_h == 0 {
        return None;
    }
    let rx = rc_paint.left.clamp(0, surf_w as i32);
    let ry = rc_paint.top.clamp(0, surf_h as i32);
    let r_right = rc_paint.right.clamp(rx, surf_w as i32);
    let r_bottom = rc_paint.bottom.clamp(ry, surf_h as i32);
    let rw = (r_right - rx) as u32;
    let rh = (r_bottom - ry) as u32;
    if rw == 0 || rh == 0 {
        return None;
    }
    let stride_bytes = if row_bytes >= surf_w * 4 && row_bytes % 4 == 0 {
        row_bytes as usize
    } else {
        (surf_w as usize) * 4
    };
    let stride_px = (stride_bytes / 4) as i32;
    let byte_off = (ry as usize) * stride_bytes;
    Some((rx, ry, rw, rh, stride_px, byte_off))
}

#[cfg(test)]
mod media_tests {
    use super::*;

    #[test]
    fn dirty_blit_slice_clamps_and_computes_row_offset() {
        let rc = RECT { left: -10, top: 200, right: 320, bottom: 250 };
        let (rx, ry, rw, rh, stride_px, byte_off) =
            compute_dirty_blit_slice(rc, 1920, 1080, 1920 * 4).expect("valid dirty slice");
        assert_eq!((rx, ry, rw, rh, stride_px), (0, 200, 320, 50, 1920));
        assert_eq!(byte_off, 200 * 1920 * 4);

        let empty = RECT { left: 2000, top: 200, right: 2100, bottom: 250 };
        assert!(compute_dirty_blit_slice(empty, 1920, 1080, 1920 * 4).is_none());
    }

    #[test]
    fn trackpad_fine_deltas_accumulate_without_dropping() {
        let mut accum = 0.0;
        let mut emitted = 0;
        // 12 precision trackpad micro-events of raw delta 1 (= 1 * 100 / 120 px each -> 10px total)
        for _ in 0..12 {
            let (px, rem) = step_scroll_accumulator(accum, 1.0 * (100.0 / 120.0));
            accum = rem;
            emitted += px;
        }
        assert!(emitted >= 9 && emitted <= 10, "emitted={emitted}, accum={accum}");
    }

    #[test]
    fn browser_shortcuts_route_to_host_window() {
        assert!(is_browser_accelerator(b'T' as u16, true, false));
        assert!(is_browser_accelerator(b'W' as u16, true, false));
        assert!(is_browser_accelerator(b'M' as u16, true, false));
        assert!(is_browser_accelerator(0x25, false, true)); // Alt+Left
        assert!(is_browser_accelerator(0x27, false, true)); // Alt+Right
        assert!(!is_browser_accelerator(b'A' as u16, true, false)); // Select all stays in webview
    }

    #[test]
    fn media_routing_uses_destination_host_and_path() {
        for url in [
            "https://www.youtube.com/shorts/?pbjreload=101",
            "https://youtu.be/abc",
            "https://www.youtube-nocookie.com/embed/abc",
            "https://media.example:8443/files/CLIP.WEBM?signature=a#t=1",
            "file:///C:/Videos/clip.mp4",
        ] {
            assert!(is_media_url(url), "{url}");
        }
        for url in [
            "nexora://home", "https://notyoutube.com/", "https://youtube.com.example/",
            "https://youtube.com@ordinary.example/", "https://example.com/?url=clip.mp4",
            "https://example.com/#https://youtube.com", "javascript:clip.mp4",
        ] {
            assert!(!is_media_url(url), "{url}");
        }
    }

    #[test]
    #[ignore = "requires installed Ultralight and Servo runtimes and a Windows desktop"]
    fn embedded_media_tab_round_trip() {
        use crate::browser::HostWindow;
        use crate::engine::BrowserEngine;
        use crate::tabs::TabManager;
        use std::time::{Duration, Instant};
        use windows::Win32::UI::WindowsAndMessaging::{
            DispatchMessageW, PeekMessageW, TranslateMessage, MSG, PM_REMOVE,
        };

        let mode = crate::app::config::StreamingEngineMode::Ultralight;
        let tabs = Rc::new(RefCell::new(TabManager::new()));
        let id = tabs.borrow_mut().create_tab("nexora://home", None);
        let window = HostWindow::new("Media tab test", 960, 640, crate::ui::theme::ThemePalette::dark(),
            "nexora://home", "Google", tabs.clone(), false, 10, mode).unwrap();
        let paths = crate::app::application::ApplicationPaths::resolve().unwrap();
        let bounds = RECT { left: 0, top: 78, right: 960, bottom: 640 };
        let engine = Rc::new(BrowserEngine::new_for_mode(mode, window.hwnd(), &paths.engine_data_dir,
            "nexora://home", bounds).unwrap());
        window.set_webview(engine.clone());
        let BrowserEngine::Ultralight(ul) = engine.as_ref() else { panic!("expected Ultralight") };
        // A normal URL must also hand off if a web app inserts a player after load.
        let fixture = crate::performance::baseline::BenchmarkFixtureServer::start().unwrap();
        let url = std::env::var("NEXORA_TEST_VIDEO_PAGE").unwrap_or_else(|_| format!("{}/video",fixture.base_url));
        engine.navigate_tab(id, &url).unwrap();
        let expected_title = std::env::var("NEXORA_TEST_VIDEO_TITLE").unwrap_or_else(|_| "Short 1".into());
        let deadline = Instant::now() + Duration::from_secs(50);
        loop {
            let mut msg = MSG::default();
            unsafe {
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            if ul.is_media_tab(id) && tabs.borrow().get_tab(id).unwrap().title.contains(&expected_title) {
                break;
            }
            assert!(Instant::now() < deadline, "media tab failed to reach expected title");
            std::thread::sleep(Duration::from_millis(10));
        }
        let other = tabs.borrow_mut().create_tab("nexora://home", None);
        engine.create_tab_view(other, "nexora://home", bounds, true).unwrap();
        assert!(!ul.is_media_tab(other));
        engine.switch_to_tab(id, bounds).unwrap();
        engine.navigate_tab(id, "nexora://home").unwrap();
        assert!(!ul.is_media_tab(id) && ul.has_tab_view(id));
        engine.close_tab_view(other);
        engine.close_tab_view(id);
        unsafe { DestroyWindow(window.hwnd()).unwrap(); }
    }
}

