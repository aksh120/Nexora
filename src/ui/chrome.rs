use std::cell::RefCell;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    AlphaBlend, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateDIBSection, CreateFontW,
    CreatePen, CreateSolidBrush, DeleteDC, DeleteObject, DrawTextW, FillRect, GetDC, LineTo, MoveToEx,
    ReleaseDC, SelectObject, SetBkMode, SetTextColor, AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, DT_CENTER, DT_END_ELLIPSIS, DT_LEFT,
    DT_SINGLELINE, DT_VCENTER, FW_NORMAL, HBITMAP, HBRUSH, HDC, HFONT, HPEN, PS_SOLID, SRCCOPY,
    TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL, VK_RETURN};
use windows::Win32::UI::WindowsAndMessaging::{
    CallWindowProcW, CreateWindowExW, GetWindowLongPtrW, GetWindowTextLengthW, GetWindowTextW,
    MoveWindow, SendMessageW, SetWindowLongPtrW, SetWindowTextW, ShowWindow, GWLP_USERDATA, GWLP_WNDPROC, HMENU,
    SW_HIDE, SW_SHOW, WINDOW_EX_STYLE, WINDOW_STYLE, WM_CHAR, WM_KEYDOWN, WM_KILLFOCUS, WM_LBUTTONUP, WM_SETFOCUS,
    WM_SETFONT, WNDPROC, WS_CHILD, WS_TABSTOP, WS_VISIBLE,
};

use crate::core::error::{NexoraError, Result};
use crate::tabs::Tab;
use crate::ui::layout::{
    BrowserLayout, TabOrientation, OMNIBOX_HEIGHT, TAB_BAR_HEIGHT, TOOLBAR_HEIGHT, TOP_CHROME_HEIGHT,
};
use crate::ui::theme::{rgb, ThemePalette};

pub const IDC_OMNIBOX: usize = 1005;
pub const EM_SETSEL: u32 = 0x00B1;

pub const ATLAS_ICON_SIZE: i32 = 48;
pub const ATLAS_TOTAL_WIDTH: i32 = 1920;
pub const ATLAS_TOTAL_HEIGHT: i32 = 48;
const ATLAS_BYTES: &[u8] = include_bytes!("../../assets/branding/chrome_icons_atlas.bin");

pub const ICON_LOGO: usize = 0;
pub const ICON_BACK_NORMAL: usize = 1;
pub const ICON_BACK_HOVER: usize = 2;
pub const ICON_FWD_NORMAL: usize = 3;
pub const ICON_FWD_HOVER: usize = 4;
pub const ICON_RELOAD_NORMAL: usize = 5;
pub const ICON_RELOAD_HOVER: usize = 6;
pub const ICON_HOME_NORMAL: usize = 7;
pub const ICON_HOME_HOVER: usize = 8;
pub const ICON_SHIELD_CHECK: usize = 9;
pub const ICON_BM_OUTLINE_NORMAL: usize = 10;
pub const ICON_BM_OUTLINE_HOVER: usize = 11;
pub const ICON_BM_FILLED_NORMAL: usize = 12;
pub const ICON_BM_FILLED_HOVER: usize = 13;
pub const ICON_MENU_NORMAL: usize = 14;
pub const ICON_MENU_HOVER: usize = 15;
pub const ICON_PLUS_NORMAL: usize = 16;
pub const ICON_PLUS_HOVER: usize = 17;
pub const ICON_CLOSE_NORMAL: usize = 18;
pub const ICON_CLOSE_ACTIVE: usize = 19;
pub const ICON_CLOSE_HOVER: usize = 20;
pub const ICON_CAP_MIN_NORMAL: usize = 21;
pub const ICON_CAP_MIN_HOVER: usize = 22;
pub const ICON_CAP_MAX_NORMAL: usize = 23;
pub const ICON_CAP_MAX_HOVER: usize = 24;
pub const ICON_CAP_RESTORE_NORMAL: usize = 25;
pub const ICON_CAP_RESTORE_HOVER: usize = 26;
pub const ICON_CAP_CLOSE_NORMAL: usize = 27;
pub const ICON_CAP_CLOSE_HOVER: usize = 28;
pub const ICON_FWD_DISABLED: usize = 29;
pub const ICON_BACK_DISABLED: usize = 30;
pub const ICON_VOLUME2_NORMAL: usize = 31;
pub const ICON_VOLUME2_HOVER: usize = 32;
pub const ICON_VOLUMEX_NORMAL: usize = 33;
pub const ICON_VOLUMEX_HOVER: usize = 34;
pub const ICON_PIN_NORMAL: usize = 35;
pub const ICON_PIN_HOVER: usize = 36;
pub const ICON_CHEVRON_UP: usize = 37;
pub const ICON_CHEVRON_DOWN: usize = 38;
pub const ICON_SEARCH_FIND: usize = 39;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChromeHitResult {
    BrandLogo,
    ToggleSidebar,
    Tab(usize),
    TabClose(usize),
    TabAudio(usize),
    NewTab,
    BtnBack,
    BtnForward,
    BtnReload,
    BtnHome,
    Downloads,
    PrivateTab,
    Stats,
    BtnBookmark,
    BtnMenu,
    BtnShield,
    CaptionMinimize,
    CaptionMaximize,
    CaptionClose,
    TitleBarDrag,
    None,
}

struct ChromeGdiCache {
    back_dc: HDC,
    back_bmp: HBITMAP,
    back_w: i32,
    back_h: i32,
    brush_tab_bar: HBRUSH,
    brush_toolbar: HBRUSH,
    brush_divider: HBRUSH,
    brush_accent: HBRUSH,
    brush_hover: HBRUSH,
    brush_close_red: HBRUSH,
    brush_omnibox_bg: HBRUSH,
    brush_tab_active: HBRUSH,
    brush_tab_hover: HBRUSH,
    brush_tab_inactive: HBRUSH,
    pen_divider: HPEN,
    pen_omnibox_border: HPEN,
    pen_accent: HPEN,
    pen_sidebar_icon: HPEN,
}

impl ChromeGdiCache {
    unsafe fn new(theme: &ThemePalette) -> Self {
        Self {
            back_dc: HDC::default(),
            back_bmp: HBITMAP::default(),
            back_w: 0,
            back_h: 0,
            brush_tab_bar: CreateSolidBrush(theme.tab_bar_bg),
            brush_toolbar: CreateSolidBrush(theme.toolbar_bg),
            brush_divider: CreateSolidBrush(theme.divider_color),
            brush_accent: CreateSolidBrush(theme.accent_color),
            brush_hover: CreateSolidBrush(theme.button_hover_bg),
            brush_close_red: CreateSolidBrush(rgb(225, 29, 72)),
            brush_omnibox_bg: CreateSolidBrush(theme.omnibox_bg),
            brush_tab_active: CreateSolidBrush(theme.tab_active_bg),
            brush_tab_hover: CreateSolidBrush(theme.tab_hover_bg),
            brush_tab_inactive: CreateSolidBrush(theme.tab_inactive_bg),
            pen_divider: CreatePen(PS_SOLID, 1, theme.divider_color),
            pen_omnibox_border: CreatePen(PS_SOLID, 1, theme.omnibox_border),
            pen_accent: CreatePen(PS_SOLID, 2, theme.accent_color),
            pen_sidebar_icon: CreatePen(PS_SOLID, 1, theme.tab_text_active),
        }
    }

    unsafe fn update_theme(&mut self, theme: &ThemePalette) {
        for b in [
            self.brush_tab_bar,
            self.brush_toolbar,
            self.brush_divider,
            self.brush_accent,
            self.brush_hover,
            self.brush_close_red,
            self.brush_omnibox_bg,
            self.brush_tab_active,
            self.brush_tab_hover,
            self.brush_tab_inactive,
        ] {
            if !b.0.is_null() {
                let _ = DeleteObject(b);
            }
        }
        for p in [
            self.pen_divider,
            self.pen_omnibox_border,
            self.pen_accent,
            self.pen_sidebar_icon,
        ] {
            if !p.0.is_null() {
                let _ = DeleteObject(p);
            }
        }
        self.brush_tab_bar = CreateSolidBrush(theme.tab_bar_bg);
        self.brush_toolbar = CreateSolidBrush(theme.toolbar_bg);
        self.brush_divider = CreateSolidBrush(theme.divider_color);
        self.brush_accent = CreateSolidBrush(theme.accent_color);
        self.brush_hover = CreateSolidBrush(theme.button_hover_bg);
        self.brush_close_red = CreateSolidBrush(rgb(225, 29, 72));
        self.brush_omnibox_bg = CreateSolidBrush(theme.omnibox_bg);
        self.brush_tab_active = CreateSolidBrush(theme.tab_active_bg);
        self.brush_tab_hover = CreateSolidBrush(theme.tab_hover_bg);
        self.brush_tab_inactive = CreateSolidBrush(theme.tab_inactive_bg);
        self.pen_divider = CreatePen(PS_SOLID, 1, theme.divider_color);
        self.pen_omnibox_border = CreatePen(PS_SOLID, 1, theme.omnibox_border);
        self.pen_accent = CreatePen(PS_SOLID, 2, theme.accent_color);
        self.pen_sidebar_icon = CreatePen(PS_SOLID, 1, theme.tab_text_active);
    }

    unsafe fn ensure_backbuffer(&mut self, hdc: HDC, w: i32, h: i32) -> HDC {
        let tw = w.max(1);
        let th = h.max(1);
        if self.back_dc.0.is_null() {
            self.back_dc = CreateCompatibleDC(hdc);
            if self.back_dc.is_invalid() {
                return hdc;
            }
        }
        if self.back_bmp.0.is_null() || self.back_w != tw || self.back_h != th {
            let new_bmp = CreateCompatibleBitmap(hdc, tw, th);
            // Keep the previous buffer intact if GDI runs out of resources.
            if new_bmp.is_invalid() {
                return hdc;
            }
            if SelectObject(self.back_dc, new_bmp).is_invalid() {
                let _ = DeleteObject(new_bmp);
                return hdc;
            }
            if !self.back_bmp.0.is_null() {
                let _ = DeleteObject(self.back_bmp);
            }
            self.back_bmp = new_bmp;
            self.back_w = tw;
            self.back_h = th;
        }
        self.back_dc
    }
}

impl Drop for ChromeGdiCache {
    fn drop(&mut self) {
        unsafe {
            if !self.back_dc.0.is_null() {
                let _ = DeleteDC(self.back_dc);
            }
            if !self.back_bmp.0.is_null() {
                let _ = DeleteObject(self.back_bmp);
            }
            for b in [
                self.brush_tab_bar,
                self.brush_toolbar,
                self.brush_divider,
                self.brush_accent,
                self.brush_hover,
                self.brush_close_red,
                self.brush_omnibox_bg,
                self.brush_tab_active,
                self.brush_tab_hover,
                self.brush_tab_inactive,
            ] {
                if !b.0.is_null() {
                    let _ = DeleteObject(b);
                }
            }
            for p in [
                self.pen_divider,
                self.pen_omnibox_border,
                self.pen_accent,
                self.pen_sidebar_icon,
            ] {
                if !p.0.is_null() {
                    let _ = DeleteObject(p);
                }
            }
        }
    }
}

pub struct BrowserChrome {
    pub hwnd_parent: HWND,
    pub hwnd_omnibox: HWND,
    pub hovered_item: ChromeHitResult,
    font: HFONT,
    pub theme: ThemePalette,
    pub is_current_page_bookmarked: bool,
    atlas_dc: HDC,
    atlas_bmp: HBITMAP,
    gdi_cache: RefCell<ChromeGdiCache>,
    pub drag_source_idx: Option<usize>,
    pub drag_insert_idx: Option<usize>,
    pub is_loading: bool,
    pub loader_progress: f32,
    pub loader_anim_tick: u32,
    pub loader_completed_fade: u8,
}

struct OmniboxSubclassContext {
    local:crate::navigation::local::Local,
    orig_proc: WNDPROC,
    on_enter: Box<dyn Fn(String) + 'static>,
    just_got_focus: bool,
}

impl BrowserChrome {
    pub fn new<FNavigate>(
        parent: HWND,
        theme: ThemePalette,
        on_navigate: FNavigate,
    ) -> Result<Self>
    where
        FNavigate: Fn(String) + 'static,
    {
        unsafe {
            let hinstance: HINSTANCE = GetModuleHandleW(None)
                .map_err(|e| NexoraError::Win32(format!("Failed to get module handle: {}", e)))?
                .into();

            let font = CreateFontW(
                -13, // Compact native toolbar text
                0,
                0,
                0,
                FW_NORMAL.0 as i32,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                0,
                w!("Segoe UI"),
            );

            let edit_style = WINDOW_STYLE((WS_CHILD.0 | WS_VISIBLE.0 | WS_TABSTOP.0 | 0x0080) as u32); // ES_AUTOHSCROLL = 0x0080

            // Omnibox URL / search input field
            let hwnd_omnibox = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("EDIT"),
                w!(""),
                edit_style,
                144, 40, 600, OMNIBOX_HEIGHT,
                parent,
                HMENU(IDC_OMNIBOX as *mut core::ffi::c_void),
                hinstance,
                None,
            ).map_err(|e| NexoraError::Win32(format!("Failed to create Omnibox: {}", e)))?;

            let _ = SendMessageW(
                hwnd_omnibox,
                WM_SETFONT,
                WPARAM(font.0 as usize),
                LPARAM(1),
            );

            // Subclass the Omnibox to intercept Enter key, Ctrl+A, and click selection
            let context = Box::new(OmniboxSubclassContext {
                orig_proc: std::mem::transmute(GetWindowLongPtrW(hwnd_omnibox, GWLP_WNDPROC)),
                on_enter: Box::new(on_navigate),
                local:Default::default(),just_got_focus: false,
            });
            SetWindowLongPtrW(hwnd_omnibox, GWLP_USERDATA, Box::into_raw(context) as isize);
            SetWindowLongPtrW(hwnd_omnibox, GWLP_WNDPROC, Self::omnibox_subclass_proc as *const () as isize);

            // Initialize Hardware 32-bit Vector Icon Atlas
            let screen_dc = GetDC(None);
            let atlas_dc = CreateCompatibleDC(screen_dc);
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: ATLAS_TOTAL_WIDTH,
                    biHeight: -ATLAS_TOTAL_HEIGHT,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    biSizeImage: (ATLAS_TOTAL_WIDTH * ATLAS_TOTAL_HEIGHT * 4) as u32,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
            let atlas_bmp = CreateDIBSection(
                screen_dc,
                &bmi,
                DIB_RGB_COLORS,
                &mut bits,
                None,
                0,
            ).map_err(|e| NexoraError::Win32(format!("Failed to create DIB section for icon atlas: {}", e)))?;

            if !bits.is_null() && !atlas_bmp.is_invalid() {
                std::ptr::copy_nonoverlapping(ATLAS_BYTES.as_ptr(), bits as *mut u8, ATLAS_BYTES.len());
            }
            let _ = SelectObject(atlas_dc, atlas_bmp);
            let _ = ReleaseDC(None, screen_dc);
            let gdi_cache = RefCell::new(ChromeGdiCache::new(&theme));

            Ok(Self {
                hwnd_parent: parent,
                hwnd_omnibox,
                hovered_item: ChromeHitResult::None,
                font,
                theme,
                is_current_page_bookmarked: false,
                atlas_dc,
                atlas_bmp,
                gdi_cache,
                drag_source_idx: None,
                drag_insert_idx: None,
                is_loading: false,
                loader_progress: 0.0,
                loader_anim_tick: 0,
                loader_completed_fade: 0,
            })
        }
    }

    pub fn set_is_bookmarked(&mut self, bookmarked: bool) {
        self.is_current_page_bookmarked = bookmarked;
    }

    pub fn set_theme(&mut self, theme: ThemePalette) {
        self.theme = theme;
        unsafe {
            self.gdi_cache.borrow_mut().update_theme(&self.theme);
            let _ = windows::Win32::Graphics::Gdi::InvalidateRect(self.hwnd_omnibox, None, true);
        }
    }

    pub fn update_hover(&mut self, new_hover: ChromeHitResult) -> bool {
        if self.hovered_item != new_hover {
            self.hovered_item = new_hover;
            true
        } else {
            false
        }
    }

    pub fn start_loading(&mut self) {
        self.is_loading = true;
        self.loader_progress = 0.15;
        self.loader_anim_tick = 0;
        self.loader_completed_fade = 0;
    }

    pub fn finish_loading(&mut self) {
        self.is_loading = false;
        self.loader_progress = 1.0;
        self.loader_completed_fade = 15; // ~250ms completion flash
    }

    pub fn reset_loader(&mut self) {
        self.is_loading = false;
        self.loader_progress = 0.0;
        self.loader_anim_tick = 0;
        self.loader_completed_fade = 0;
    }

    pub fn step_loader_animation(&mut self) -> bool {
        if self.is_loading {
            self.loader_anim_tick = (self.loader_anim_tick + 1) % 180;
            if self.loader_progress < 0.90 {
                self.loader_progress += 0.006;
            }
            true
        } else if self.loader_completed_fade > 0 {
            self.loader_completed_fade = self.loader_completed_fade.saturating_sub(1);
            self.loader_progress = 1.0;
            self.loader_completed_fade > 0
        } else {
            false
        }
    }

    pub fn set_omnibox_text(&self, text: &str) {
        unsafe {
            let ctx=GetWindowLongPtrW(self.hwnd_omnibox,GWLP_USERDATA) as *mut OmniboxSubclassContext;
            if !ctx.is_null(){(*ctx).local.dismiss();}
            let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
            let _ = SetWindowTextW(self.hwnd_omnibox, PCWSTR(wide.as_ptr()));
        }
    }

    pub fn set_omnibox_visible(&self, visible: bool) {
        unsafe {
            if visible {
                let _ = windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow(self.hwnd_omnibox, true);
                let _ = ShowWindow(self.hwnd_omnibox, SW_SHOW);
            } else {
                let _ = windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow(self.hwnd_omnibox, false);
                let _ = ShowWindow(self.hwnd_omnibox, SW_HIDE);
                // Relocate offscreen so it cannot receive clicks or leak visually into fullscreen video
                let _ = MoveWindow(self.hwnd_omnibox, -5000, -5000, 10, 10, false);
            }
        }
    }

    pub fn get_omnibox_text(&self) -> String {
        unsafe {
            let len = GetWindowTextLengthW(self.hwnd_omnibox);
            if len <= 0 {
                return String::new();
            }
            let mut buf: Vec<u16> = vec![0; (len + 1) as usize];
            let read = GetWindowTextW(self.hwnd_omnibox, &mut buf);
            if read > 0 {
                String::from_utf16_lossy(&buf[..read as usize])
            } else {
                String::new()
            }
        }
    }

    pub fn layout_controls(&self, layout: &BrowserLayout, _tab_count: usize) {
        unsafe {
            // Guard: If omnibox is hidden, keep it relocated offscreen
            let is_vis = windows::Win32::UI::WindowsAndMessaging::IsWindowVisible(self.hwnd_omnibox).as_bool();
            if !is_vis {
                let _ = MoveWindow(self.hwnd_omnibox, -5000, -5000, 10, 10, false);
                return;
            }

            let omnibox = layout.omnibox_rect();
            // Inset edit control inside the rendered omnibox container frame, leaving 32px on left for ShieldCheck
            let _ = MoveWindow(
                self.hwnd_omnibox,
                omnibox.0 + 32,
                omnibox.1 + 6,
                (omnibox.2 - 62).max(12),
                (omnibox.3 - 12).max(16),
                true,
            );
        }
    }

    fn hit_test_rect(x: i32, y: i32, rect: (i32, i32, i32, i32)) -> bool {
        x >= rect.0 && x < rect.0 + rect.2 && y >= rect.1 && y < rect.1 + rect.3
    }

    fn hit_test_toolbar_controls(&self, x: i32, y: i32, layout: &BrowserLayout) -> Option<ChromeHitResult> {
        if let Some(toggle) = layout.sidebar_toggle_rect() {
            if Self::hit_test_rect(x, y, toggle) {
                return Some(ChromeHitResult::ToggleSidebar);
            }
        }
        if Self::hit_test_rect(x, y, layout.back_button_rect()) {
            return Some(ChromeHitResult::BtnBack);
        }
        if Self::hit_test_rect(x, y, layout.forward_button_rect()) {
            return Some(ChromeHitResult::BtnForward);
        }
        if Self::hit_test_rect(x, y, layout.reload_button_rect()) {
            return Some(ChromeHitResult::BtnReload);
        }
        if Self::hit_test_rect(x, y, layout.home_button_rect()) {
            return Some(ChromeHitResult::BtnHome);
        }
        for (slot,hit) in [(3,ChromeHitResult::Downloads),(2,ChromeHitResult::PrivateTab),(1,ChromeHitResult::Stats)] {
            if Self::hit_test_rect(x,y,layout.utility(slot)){return Some(hit)}
        }
        if Self::hit_test_rect(x, y, layout.bookmark_button_rect()) {
            return Some(ChromeHitResult::BtnBookmark);
        }
        if Self::hit_test_rect(x, y, layout.menu_button_rect()) {
            return Some(ChromeHitResult::BtnMenu);
        }
        let omnibox = layout.omnibox_rect();
        if x >= omnibox.0 + 2 && x <= omnibox.0 + 28 && y >= omnibox.1 && y <= omnibox.1 + omnibox.3 {
            return Some(ChromeHitResult::BtnShield);
        }
        None
    }

    pub fn hit_test(
        &self,
        x: i32,
        y: i32,
        layout: &BrowserLayout,
        tabs: &[Tab],
    ) -> ChromeHitResult {
        match layout.orientation {
            TabOrientation::Horizontal => {
                // 1. Top Title Bar & Tab Strip
                if y >= 0 && y <= TAB_BAR_HEIGHT {
                    if Self::hit_test_rect(x, y, layout.brand_logo_rect()) {
                        return ChromeHitResult::BrandLogo;
                    }
                    let close_rect = layout.caption_close_rect();
                    if x >= close_rect.0 && x < close_rect.0 + close_rect.2 {
                        return ChromeHitResult::CaptionClose;
                    }
                    let max_rect = layout.caption_maximize_rect();
                    if x >= max_rect.0 && x < max_rect.0 + max_rect.2 {
                        return ChromeHitResult::CaptionMaximize;
                    }
                    let min_rect = layout.caption_minimize_rect();
                    if x >= min_rect.0 && x < min_rect.0 + min_rect.2 {
                        return ChromeHitResult::CaptionMinimize;
                    }

                    // Tabs
                    let rects = layout.calculate_tab_rects_for_tabs(tabs);
                    for (i, (tx, ty, tw, th)) in rects.iter().enumerate() {
                        if x >= *tx && x < tx + tw && y >= *ty && y < ty + th {
                            let tab = &tabs[i];
                            let tab_id = tab.id;

                            if tab.is_pinned {
                                if tab.is_playing_audio || tab.is_muted {
                                    return ChromeHitResult::TabAudio(tab_id);
                                }
                                return ChromeHitResult::Tab(tab_id);
                            }

                            let has_audio = tab.is_playing_audio || tab.is_muted;
                            if x >= (tx + tw - 24) {
                                return ChromeHitResult::TabClose(tab_id);
                            }
                            if has_audio && x >= (tx + tw - 44) && x < (tx + tw - 24) {
                                return ChromeHitResult::TabAudio(tab_id);
                            }
                            return ChromeHitResult::Tab(tab_id);
                        }
                    }

                    if Self::hit_test_rect(x, y, layout.new_tab_button_rect_for_tabs(tabs)) {
                        return ChromeHitResult::NewTab;
                    }

                    if x < min_rect.0 {
                        return ChromeHitResult::TitleBarDrag;
                    }
                }

                // 2. Navigation Toolbar
                if y > TAB_BAR_HEIGHT && y <= TOP_CHROME_HEIGHT {
                    if let Some(res) = self.hit_test_toolbar_controls(x, y, layout) {
                        return res;
                    }
                }
            }
            TabOrientation::Vertical { collapsed } => {
                // 1. Unified Top Bar (Brand + Sidebar Toggle + Nav + Omnibox + Caption Buttons)
                if y >= 0 && y <= TOOLBAR_HEIGHT {
                    if Self::hit_test_rect(x, y, layout.brand_logo_rect()) {
                        return ChromeHitResult::BrandLogo;
                    }
                    let close_rect = layout.caption_close_rect();
                    if x >= close_rect.0 && x < close_rect.0 + close_rect.2 {
                        return ChromeHitResult::CaptionClose;
                    }
                    let max_rect = layout.caption_maximize_rect();
                    if x >= max_rect.0 && x < max_rect.0 + max_rect.2 {
                        return ChromeHitResult::CaptionMaximize;
                    }
                    let min_rect = layout.caption_minimize_rect();
                    if x >= min_rect.0 && x < min_rect.0 + min_rect.2 {
                        return ChromeHitResult::CaptionMinimize;
                    }
                    if let Some(res) = self.hit_test_toolbar_controls(x, y, layout) {
                        return res;
                    }

                    let omnibox = layout.omnibox_rect();
                    let in_omnibox = Self::hit_test_rect(x, y, omnibox);
                    if !in_omnibox && x < min_rect.0 {
                        return ChromeHitResult::TitleBarDrag;
                    }
                }

                // 2. Vertical Left Tab Sidebar
                if let Some(sidebar) = layout.vertical_sidebar_rect() {
                    if Self::hit_test_rect(x, y, sidebar) {
                        if let Some(new_tab_rect) = layout.vertical_new_tab_button_rect(tabs.iter().filter(|t|!t.hidden_in_strip()).count()) {
                            if Self::hit_test_rect(x, y, new_tab_rect) {
                                return ChromeHitResult::NewTab;
                            }
                        }
                        let vrects = layout.visible_vertical(tabs);
                        for (i, (tx, ty, tw, th)) in vrects.iter().enumerate() {
                            if i >= tabs.len() {
                                break;
                            }
                            if x >= *tx && x < tx + tw && y >= *ty && y < ty + th {
                                let tab = &tabs[i];
                                let tab_id = tab.id;
                                if collapsed {
                                    return ChromeHitResult::Tab(tab_id);
                                }
                                let has_audio = tab.is_playing_audio || tab.is_muted;
                                if tab.is_pinned {
                                    if has_audio && x >= (tx + tw - 26) {
                                        return ChromeHitResult::TabAudio(tab_id);
                                    }
                                    return ChromeHitResult::Tab(tab_id);
                                }
                                if x >= (tx + tw - 24) {
                                    return ChromeHitResult::TabClose(tab_id);
                                }
                                if has_audio && x >= (tx + tw - 44) && x < (tx + tw - 24) {
                                    return ChromeHitResult::TabAudio(tab_id);
                                }
                                return ChromeHitResult::Tab(tab_id);
                            }
                        }
                    }
                }
            }
        }

        ChromeHitResult::None
    }

    fn tab_label(tab:&Tab)->String {
        if !tab.is_private {
            if let Some(name)=crate::app::application::container(){return format!("{name} · {}",tab.strip_title())}
            return tab.strip_title()
        }
        if matches!(tab.url.trim_end_matches('/'),"nexora://home"|"nexora://newtab"){return "Private · New tab".into()}
        format!("Private · {}",tab.strip_title().trim_start_matches("Private - "))
    }
    pub fn render(
        &self,
        hdc: HDC,
        layout: &BrowserLayout,
        tabs: &[Tab],
        active_tab_id: Option<usize>,
        is_maximized: bool,
        dirty: RECT,
    ) {
        unsafe {
            let is_vertical = matches!(layout.orientation, TabOrientation::Vertical { .. });
            let is_collapsed = matches!(layout.orientation, TabOrientation::Vertical { collapsed: true });
            let sidebar_w = layout.vertical_sidebar_width();
            let bmp_height = if is_vertical { layout.window_height } else { TOP_CHROME_HEIGHT };

            let mut gdi = self.gdi_cache.borrow_mut();
            let bottom = if is_vertical { TOOLBAR_HEIGHT } else { TOP_CHROME_HEIGHT };
            let loader_only = dirty.top >= bottom - 2 && dirty.bottom <= bottom && dirty.left >= sidebar_w;
            let mem_dc = if loader_only { hdc } else {
                gdi.ensure_backbuffer(hdc, layout.window_width, bmp_height)
            };
            let old_font = SelectObject(mem_dc, self.font);

            if loader_only {
                FillRect(hdc, &dirty, gdi.brush_toolbar);
            } else if is_vertical {
                // 1. Vertical Mode Backgrounds: Sidebar (left) + Top Toolbar (right of sidebar)
                let sidebar_bg = RECT {
                    left: 0,
                    top: 0,
                    right: sidebar_w,
                    bottom: layout.window_height,
                };
                FillRect(mem_dc, &sidebar_bg, gdi.brush_tab_bar);

                let toolbar_bg = RECT {
                    left: sidebar_w,
                    top: 0,
                    right: layout.window_width,
                    bottom: TOOLBAR_HEIGHT,
                };
                FillRect(mem_dc, &toolbar_bg, gdi.brush_toolbar);
            } else {
                // 1. Draw Tab Bar Background
                let tab_bar_rect = RECT {
                    left: 0,
                    top: 0,
                    right: layout.window_width,
                    bottom: TAB_BAR_HEIGHT,
                };
                FillRect(mem_dc, &tab_bar_rect, gdi.brush_tab_bar);

                // 2. Draw Toolbar Background
                let toolbar_rect = RECT {
                    left: 0,
                    top: TAB_BAR_HEIGHT,
                    right: layout.window_width,
                    bottom: TOP_CHROME_HEIGHT,
                };
                FillRect(mem_dc, &toolbar_rect, gdi.brush_toolbar);
            }

            // 3. Draw Divider Line / Sliding Page Loader below toolbar
            let is_active_loading = self.is_loading
                || tabs.iter().find(|t| Some(t.id) == active_tab_id).map(|t| t.is_loading).unwrap_or(false);
            let show_loader = is_active_loading || self.loader_completed_fade > 0;
            let div_pen = gdi.pen_divider;
            let old_pen = SelectObject(mem_dc, div_pen);

            let (loader_left, loader_right, loader_bottom) = if is_vertical {
                (sidebar_w, layout.window_width, TOOLBAR_HEIGHT)
            } else {
                (0, layout.window_width, TOP_CHROME_HEIGHT)
            };

            if is_vertical {
                let _ = MoveToEx(mem_dc, sidebar_w - 1, 0, None);
                let _ = LineTo(mem_dc, sidebar_w - 1, layout.window_height);
            }

            if show_loader {
                let loader_top = loader_bottom - 2;
                let span_w = (loader_right - loader_left).max(40) as f32;
                let track_rect = RECT {
                    left: loader_left,
                    top: loader_top,
                    right: loader_right,
                    bottom: loader_bottom,
                };
                FillRect(mem_dc, &track_rect, gdi.brush_divider);

                let prog_w = if self.loader_completed_fade > 0 && !is_active_loading {
                    loader_right - loader_left
                } else {
                    ((span_w * self.loader_progress.clamp(0.08, 0.95)) as i32).max(40)
                };
                let bar_rect = RECT {
                    left: loader_left,
                    top: loader_top,
                    right: loader_left + prog_w,
                    bottom: loader_bottom,
                };
                FillRect(mem_dc, &bar_rect, gdi.brush_accent);
            } else {
                let _ = MoveToEx(mem_dc, loader_left, loader_bottom - 1, None);
                let _ = LineTo(mem_dc, loader_right, loader_bottom - 1);
            }

            if loader_only {
                let _ = SelectObject(mem_dc, old_pen);
                let _ = SelectObject(mem_dc, old_font);
                return;
            }

            // 4. Render Brand Logo (Official Orbital Ribbon N from Master Vector Atlas)
            let logo = layout.brand_logo_rect();
            if is_vertical { Self::draw_atlas_icon(mem_dc, self.atlas_dc, ICON_LOGO, logo.0, logo.1, logo.2, logo.3); }

            SetBkMode(mem_dc, TRANSPARENT);
            if is_vertical && !is_collapsed {
                SetTextColor(mem_dc, self.theme.tab_text_active);
                let mut brand_txt: Vec<u16> = "Nexora".encode_utf16().chain(std::iter::once(0)).collect();
                let mut brand_rect = RECT {
                    left: logo.0 + logo.2 + 8,
                    top: 0,
                    right: sidebar_w - 8,
                    bottom: TOOLBAR_HEIGHT,
                };
                let blen = brand_txt.len() - 1;
                DrawTextW(mem_dc, &mut brand_txt[..blen], &mut brand_rect, DT_LEFT | DT_VCENTER | DT_SINGLELINE);
            }

            if let Some(toggle_rect) = layout.sidebar_toggle_rect() {
                let is_toggle_hover = self.hovered_item == ChromeHitResult::ToggleSidebar;
                Self::render_sidebar_toggle_button(
                    mem_dc,
                    toggle_rect,
                    is_toggle_hover,
                    gdi.brush_hover,
                    gdi.pen_sidebar_icon,
                    div_pen,
                    is_collapsed,
                );
            }

            // 5. Render Tabs & New Tab Button (Horizontal Strip OR Vertical Left Sidebar)
            if is_vertical {
                let vrects = layout.visible_vertical(tabs);
                for (i, tab) in tabs.iter().enumerate() {
                    if i >= vrects.len() {
                        break;
                    }
                    let (tx, ty, tw, th) = vrects[i];
                    if tw==0 {continue;}
                    let is_active = Some(tab.id) == active_tab_id;
                    let is_hovered = self.hovered_item == ChromeHitResult::Tab(tab.id);

                    let brush = if is_active {
                        gdi.brush_tab_active
                    } else if is_hovered {
                        gdi.brush_tab_hover
                    } else {
                        gdi.brush_tab_inactive
                    };
                    let r = RECT {
                        left: tx,
                        top: ty,
                        right: tx + tw,
                        bottom: ty + th,
                    };
                    FillRect(mem_dc, &r, brush);

                    // Left crimson accent bar on active vertical tab
                    if is_active {
                        let bar = RECT {
                            left: tx,
                            top: ty + 4,
                            right: tx + 2,
                            bottom: ty + th - 4,
                        };
                        FillRect(mem_dc, &bar, gdi.brush_accent);
                    }

                    let has_audio = tab.is_playing_audio || tab.is_muted;
                    if is_collapsed {
                        let icon_cx = tx + (tw - 16) / 2;
                        let icon_cy = ty + (th - 16) / 2;
                        if has_audio {
                            let audio_idx = if tab.is_muted { ICON_VOLUMEX_NORMAL } else { ICON_VOLUME2_NORMAL };
                            Self::draw_atlas_icon(mem_dc, self.atlas_dc, audio_idx, icon_cx, icon_cy, 16, 16);
                        } else if tab.is_pinned {
                            let pin_idx = if is_hovered { ICON_PIN_HOVER } else { ICON_PIN_NORMAL };
                            Self::draw_atlas_icon(mem_dc, self.atlas_dc, pin_idx, icon_cx, icon_cy, 16, 16);
                        } else if !super::favicon::draw(self.hwnd_parent,mem_dc,tab,icon_cx,icon_cy,is_active) {
                            let ch = tab
                                .title
                                .chars()
                                .find(|c| c.is_alphanumeric())
                                .unwrap_or('N')
                                .to_uppercase()
                                .collect::<String>();
                            SetTextColor(mem_dc, if is_active { self.theme.tab_text_active } else { self.theme.tab_text_inactive });
                            let mut wide_ch: Vec<u16> = ch.encode_utf16().chain(std::iter::once(0)).collect();
                            let mut ch_rect = RECT { left: tx, top: ty, right: tx + tw, bottom: ty + th };
                            let clen = wide_ch.len() - 1;
                            DrawTextW(mem_dc, &mut wide_ch[..clen], &mut ch_rect, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
                        }
                    } else {
                        let mut text_left = tx + 10;
                        if !tab.is_pinned && super::favicon::draw(self.hwnd_parent,mem_dc,tab,tx+8,ty+(th-16)/2,is_active){text_left=tx+30;}
                        if tab.is_pinned {
                            let pin_idx = if is_hovered { ICON_PIN_HOVER } else { ICON_PIN_NORMAL };
                            Self::draw_atlas_icon(mem_dc, self.atlas_dc, pin_idx, tx + 8, ty + (th - 14) / 2, 14, 14);
                            text_left = tx + 26;
                        }

                        SetTextColor(
                            mem_dc,
                            if is_active && !tab.is_suspended() {
                                self.theme.tab_text_active
                            } else {
                                self.theme.tab_text_inactive
                            },
                        );
                        if let Some(key)=tab.group.map(|g|g.bytes().fold(0usize,|v,n|v+n as usize)).or(tab.island){
                            let tint=[0x629dff,0x52c9a4,0xf39955,0xf17dbc,0xb69bf8,0xf3c453][key%6];
                            crate::browser::host_window::surface::fill(mem_dc,RECT{left:tx+6,right:tx+tw-6,top:ty+th-3,bottom:ty+th},tint,1);
                        }
                        let title=Self::tab_label(tab);
                        let right_text_limit = if tab.is_pinned {
                            if has_audio { tx + tw - 28 } else { tx + tw - 8 }
                        } else if has_audio {
                            tx + tw - 44
                        } else {
                            tx + tw - 24
                        };
                        let mut wide_title: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
                        let mut text_rect = RECT {
                            left: text_left,
                            top: ty,
                            right: right_text_limit,
                            bottom: ty + th,
                        };
                        let tlen = wide_title.len() - 1;
                        DrawTextW(mem_dc, &mut wide_title[..tlen], &mut text_rect, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | windows::Win32::Graphics::Gdi::DT_NOPREFIX);

                        if has_audio {
                            let is_audio_hover = self.hovered_item == ChromeHitResult::TabAudio(tab.id);
                            let audio_cx = if tab.is_pinned { tx + tw - 14 } else { tx + tw - 34 };
                            let audio_cy = ty + th / 2;
                            if is_audio_hover {
                                let hr = RECT { left: audio_cx - 8, top: audio_cy - 8, right: audio_cx + 8, bottom: audio_cy + 8 };
                                FillRect(mem_dc, &hr, gdi.brush_hover);
                            }
                            let audio_idx = if tab.is_muted {
                                if is_audio_hover { ICON_VOLUMEX_HOVER } else { ICON_VOLUMEX_NORMAL }
                            } else {
                                if is_audio_hover { ICON_VOLUME2_HOVER } else { ICON_VOLUME2_NORMAL }
                            };
                            Self::draw_atlas_icon(mem_dc, self.atlas_dc, audio_idx, audio_cx - 8, audio_cy - 8, 16, 16);
                        }

                        if !tab.is_pinned {
                            let is_close_hovered = self.hovered_item == ChromeHitResult::TabClose(tab.id);
                            let close_cx = tx + tw - 13;
                            let close_cy = ty + th / 2;
                            if is_close_hovered {
                                let hr = RECT { left: close_cx - 8, top: close_cy - 8, right: close_cx + 8, bottom: close_cy + 8 };
                                FillRect(mem_dc, &hr, gdi.brush_hover);
                            }
                            let close_idx = if is_close_hovered {
                                ICON_CLOSE_HOVER
                            } else if is_active {
                                ICON_CLOSE_ACTIVE
                            } else {
                                ICON_CLOSE_NORMAL
                            };
                            Self::draw_atlas_icon(mem_dc, self.atlas_dc, close_idx, close_cx - 8, close_cy - 8, 16, 16);
                        }
                    }
                }

                // Vertical tab drag insertion horizontal line
                if let Some(insert_idx) = self.drag_insert_idx {
                    let insert_y = if insert_idx == 0 {
                        vrects.first().map(|r| r.1 - 2).unwrap_or(TOOLBAR_HEIGHT + 6)
                    } else if insert_idx <= vrects.len() {
                        let prev = vrects[insert_idx - 1];
                        prev.1 + prev.3 + 2
                    } else {
                        0
                    };
                    if insert_y > 0 {
                        let _ = SelectObject(mem_dc, gdi.pen_accent);
                        let _ = MoveToEx(mem_dc, 8, insert_y, None);
                        let _ = LineTo(mem_dc, sidebar_w - 8, insert_y);
                        let _ = SelectObject(mem_dc, div_pen);
                    }
                }

                // Vertical "+ New Tab" Button
                if let Some(new_tab) = layout.vertical_new_tab_button_rect(tabs.iter().filter(|t|!t.hidden_in_strip()).count()) {
                    let is_new_tab_hovered = self.hovered_item == ChromeHitResult::NewTab;
                    let nb_brush = if is_new_tab_hovered {
                        gdi.brush_hover
                    } else {
                        gdi.brush_tab_inactive
                    };
                    let r = RECT {
                        left: new_tab.0,
                        top: new_tab.1,
                        right: new_tab.0 + new_tab.2,
                        bottom: new_tab.1 + new_tab.3,
                    };
                    FillRect(mem_dc, &r, nb_brush);

                    let plus_idx = if is_new_tab_hovered { ICON_PLUS_HOVER } else { ICON_PLUS_NORMAL };
                    if is_collapsed {
                        let plus_x = new_tab.0 + (new_tab.2 - 18) / 2;
                        let plus_y = new_tab.1 + (new_tab.3 - 18) / 2;
                        Self::draw_atlas_icon(mem_dc, self.atlas_dc, plus_idx, plus_x, plus_y, 18, 18);
                    } else {
                        Self::draw_atlas_icon(mem_dc, self.atlas_dc, plus_idx, new_tab.0 + 10, new_tab.1 + (new_tab.3 - 16) / 2, 16, 16);
                        SetTextColor(mem_dc, self.theme.tab_text_inactive);
                        let mut label: Vec<u16> = "New Tab".encode_utf16().chain(std::iter::once(0)).collect();
                        let mut lr = RECT { left: new_tab.0 + 32, top: new_tab.1, right: new_tab.0 + new_tab.2 - 8, bottom: new_tab.1 + new_tab.3 };
                        let llen = label.len() - 1;
                        DrawTextW(mem_dc, &mut label[..llen], &mut lr, DT_LEFT | DT_VCENTER | DT_SINGLELINE);
                    }
                }
            } else {
                // Horizontal Mode Tabs
                let tab_rects = layout.calculate_tab_rects_for_tabs(tabs);

                for (i, tab) in tabs.iter().enumerate() {
                    if i >= tab_rects.len() {
                        break;
                    }
                    let (tx, ty, tw, th) = tab_rects[i];
                    if tw==0 {continue;}
                    let is_active = Some(tab.id) == active_tab_id;
                    let is_hovered = self.hovered_item == ChromeHitResult::Tab(tab.id);

                    let brush = if is_active {
                        gdi.brush_tab_active
                    } else if is_hovered {
                        gdi.brush_tab_hover
                    } else {
                        gdi.brush_tab_inactive
                    };
                    if is_active || is_hovered {
                        let old=SelectObject(mem_dc,brush);
                        let border=SelectObject(mem_dc,gdi.pen_omnibox_border);
                        let d=match layout.appearance.corners{1=>2,2=>28,_=>14};
                        let _=windows::Win32::Graphics::Gdi::RoundRect(mem_dc,tx,ty,tx+tw,ty+th,d,d);
                        if is_active&&tw>38{
                            let cx=tx+tw/2;
                            let line=RECT{left:cx-12,top:ty+th-3,right:cx+12,bottom:ty+th-1};
                            FillRect(mem_dc,&line,gdi.brush_accent);
                        }
                        let _=SelectObject(mem_dc,border);
                        let _=SelectObject(mem_dc,old);
                    }

                    if tab.is_pinned {
                        let has_audio = tab.is_playing_audio || tab.is_muted;
                        let is_audio_hover = self.hovered_item == ChromeHitResult::TabAudio(tab.id);
                        let icon_cx = tx + (tw - 16) / 2;
                        let icon_cy = ty + (th - 16) / 2;

                        if has_audio {
                            let audio_idx = if tab.is_muted {
                                if is_audio_hover { ICON_VOLUMEX_HOVER } else { ICON_VOLUMEX_NORMAL }
                            } else {
                                if is_audio_hover { ICON_VOLUME2_HOVER } else { ICON_VOLUME2_NORMAL }
                            };
                            Self::draw_atlas_icon(mem_dc, self.atlas_dc, audio_idx, icon_cx, icon_cy, 16, 16);
                        } else {
                            let pin_idx = if is_hovered { ICON_PIN_HOVER } else { ICON_PIN_NORMAL };
                            Self::draw_atlas_icon(mem_dc, self.atlas_dc, pin_idx, icon_cx, icon_cy, 16, 16);
                        }
                    } else {
                        let text_color = if is_active && !tab.is_suspended() {
                            self.theme.tab_text_active
                        } else {
                            self.theme.tab_text_inactive
                        };
                        SetTextColor(mem_dc, text_color);

                        let title=Self::tab_label(tab);
                        if tab.url.starts_with("nexora://"){
                            Self::draw_atlas_icon(mem_dc,self.atlas_dc,ICON_LOGO,tx+9,ty+7,16,16);
                        }else if !super::favicon::draw(self.hwnd_parent,mem_dc,tab,tx+9,ty+(th-16)/2,is_active){
                            let mut letter=tab.strip_title().chars().find(|c|c.is_alphanumeric()).unwrap_or('•').to_uppercase().to_string().encode_utf16().collect::<Vec<_>>();
                            let mut icon=RECT{left:tx+7,top:ty,right:tx+27,bottom:ty+th};
                            DrawTextW(mem_dc,&mut letter,&mut icon,DT_CENTER|DT_VCENTER|DT_SINGLELINE);
                        }

                        let has_audio = tab.is_playing_audio || tab.is_muted;
                        let right_text_limit = if has_audio { tx + tw - 44 } else { tx + tw - 24 };

                        let mut wide_title: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
                        let mut text_rect = RECT {
                            left: tx + 33,
                            top: ty,
                            right: right_text_limit,
                            bottom: ty + th,
                        };
                        let title_slice_len = wide_title.len() - 1;
                        DrawTextW(
                            mem_dc,
                            &mut wide_title[..title_slice_len],
                            &mut text_rect,
                            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | windows::Win32::Graphics::Gdi::DT_NOPREFIX,
                        );

                        if has_audio {
                            let is_audio_hover = self.hovered_item == ChromeHitResult::TabAudio(tab.id);
                            let audio_cx = tx + tw - 34;
                            let audio_cy = ty + th / 2;
                            if is_audio_hover {
                                let r = RECT { left: audio_cx - 8, top: audio_cy - 8, right: audio_cx + 8, bottom: audio_cy + 8 };
                                FillRect(mem_dc, &r, gdi.brush_hover);
                            }
                            let audio_idx = if tab.is_muted {
                                if is_audio_hover { ICON_VOLUMEX_HOVER } else { ICON_VOLUMEX_NORMAL }
                            } else {
                                if is_audio_hover { ICON_VOLUME2_HOVER } else { ICON_VOLUME2_NORMAL }
                            };
                            Self::draw_atlas_icon(mem_dc, self.atlas_dc, audio_idx, audio_cx - 8, audio_cy - 8, 16, 16);
                        }

                        let is_close_hovered = self.hovered_item == ChromeHitResult::TabClose(tab.id);
                        let close_cx = tx + tw - 13;
                        let close_cy = ty + th / 2;
                        if is_close_hovered {
                            let r = RECT { left: close_cx - 8, top: close_cy - 8, right: close_cx + 8, bottom: close_cy + 8 };
                            FillRect(mem_dc, &r, gdi.brush_hover);
                        }
                        let close_idx = if is_close_hovered {
                            ICON_CLOSE_HOVER
                        } else if is_active {
                            ICON_CLOSE_ACTIVE
                        } else {
                            ICON_CLOSE_NORMAL
                        };
                        Self::draw_atlas_icon(mem_dc, self.atlas_dc, close_idx, close_cx - 8, close_cy - 8, 16, 16);
                    }
                }

                if let Some(insert_idx) = self.drag_insert_idx {
                    let insert_x = if insert_idx == 0 {
                        if !tab_rects.is_empty() { tab_rects[0].0 } else { 0 }
                    } else if insert_idx <= tab_rects.len() {
                        let prev = &tab_rects[insert_idx - 1];
                        prev.0 + prev.2
                    } else {
                        0
                    };
                    if insert_x > 0 {
                        let _ = SelectObject(mem_dc, gdi.pen_accent);
                        let _ = MoveToEx(mem_dc, insert_x, 2, None);
                        let _ = LineTo(mem_dc, insert_x, TAB_BAR_HEIGHT - 2);
                        let _ = SelectObject(mem_dc, div_pen);
                    }
                }

                // 6. Render New Tab "+" Button (Lucide Plus)
                let new_tab = layout.new_tab_button_rect_for_tabs(tabs);
                let is_new_tab_hovered = self.hovered_item == ChromeHitResult::NewTab;
                if is_new_tab_hovered {
                    let r = RECT { left: new_tab.0, top: new_tab.1, right: new_tab.0 + new_tab.2, bottom: new_tab.1 + new_tab.3 };
                    FillRect(mem_dc, &r, gdi.brush_hover);
                }
                let plus_idx = if is_new_tab_hovered { ICON_PLUS_HOVER } else { ICON_PLUS_NORMAL };
                let plus_x = new_tab.0 + (new_tab.2 - 18) / 2;
                let plus_y = new_tab.1 + (new_tab.3 - 18) / 2;
                Self::draw_atlas_icon(mem_dc, self.atlas_dc, plus_idx, plus_x, plus_y, 18, 18);
            }

            // 7. Render Custom Caption Buttons on Top-Right
            let min_rect = layout.caption_minimize_rect();
            let max_rect = layout.caption_maximize_rect();
            let close_rect = layout.caption_close_rect();

            // Minimize
            let is_min_hover = self.hovered_item == ChromeHitResult::CaptionMinimize;
            if is_min_hover {
                let r = RECT { left: min_rect.0, top: min_rect.1, right: min_rect.0 + min_rect.2, bottom: min_rect.1 + min_rect.3 };
                FillRect(mem_dc, &r, gdi.brush_hover);
            }
            let min_idx = if is_min_hover { ICON_CAP_MIN_HOVER } else { ICON_CAP_MIN_NORMAL };
            Self::draw_atlas_icon(mem_dc, self.atlas_dc, min_idx, min_rect.0 + (min_rect.2 - 16) / 2, min_rect.1 + (min_rect.3 - 16) / 2, 16, 16);

            // Maximize / Restore
            let is_max_hover = self.hovered_item == ChromeHitResult::CaptionMaximize;
            if is_max_hover {
                let r = RECT { left: max_rect.0, top: max_rect.1, right: max_rect.0 + max_rect.2, bottom: max_rect.1 + max_rect.3 };
                FillRect(mem_dc, &r, gdi.brush_hover);
            }
            let max_idx = if is_maximized {
                if is_max_hover { ICON_CAP_RESTORE_HOVER } else { ICON_CAP_RESTORE_NORMAL }
            } else {
                if is_max_hover { ICON_CAP_MAX_HOVER } else { ICON_CAP_MAX_NORMAL }
            };
            Self::draw_atlas_icon(mem_dc, self.atlas_dc, max_idx, max_rect.0 + (max_rect.2 - 16) / 2, max_rect.1 + (max_rect.3 - 16) / 2, 16, 16);

            // Close
            let is_close_hover = self.hovered_item == ChromeHitResult::CaptionClose;
            if is_close_hover {
                let r = RECT { left: close_rect.0, top: close_rect.1, right: close_rect.0 + close_rect.2, bottom: close_rect.1 + close_rect.3 };
                FillRect(mem_dc, &r, gdi.brush_close_red);
            }
            let cap_close_idx = if is_close_hover { ICON_CAP_CLOSE_HOVER } else { ICON_CAP_CLOSE_NORMAL };
            Self::draw_atlas_icon(mem_dc, self.atlas_dc, cap_close_idx, close_rect.0 + (close_rect.2 - 16) / 2, close_rect.1 + (close_rect.3 - 16) / 2, 16, 16);

            // 8. Render Navigation Toolbar Buttons with Antialiased Vector Lucide Icons
            let active_tab = tabs.iter().find(|t| Some(t.id) == active_tab_id);
            let can_back = active_tab.map(|t| t.can_go_back()).unwrap_or(false);
            let can_fwd = active_tab.map(|t| t.can_go_forward()).unwrap_or(false);

            // Back Button
            let back = layout.back_button_rect();
            let is_back_hover = self.hovered_item == ChromeHitResult::BtnBack;
            let back_idx = if !can_back {
                ICON_BACK_DISABLED
            } else if is_back_hover {
                ICON_BACK_HOVER
            } else {
                ICON_BACK_NORMAL
            };
            Self::render_toolbar_button(mem_dc, self.atlas_dc, back, is_back_hover && can_back, gdi.brush_hover, back_idx);

            // Forward Button
            let fwd = layout.forward_button_rect();
            let is_fwd_hover = self.hovered_item == ChromeHitResult::BtnForward;
            let fwd_idx = if !can_fwd {
                ICON_FWD_DISABLED
            } else if is_fwd_hover {
                ICON_FWD_HOVER
            } else {
                ICON_FWD_NORMAL
            };
            Self::render_toolbar_button(mem_dc, self.atlas_dc, fwd, is_fwd_hover && can_fwd, gdi.brush_hover, fwd_idx);

            // Reload Button
            let reload = layout.reload_button_rect();
            let is_reload_hover = self.hovered_item == ChromeHitResult::BtnReload;
            Self::render_toolbar_button(mem_dc, self.atlas_dc, reload, is_reload_hover, gdi.brush_hover, if is_reload_hover { ICON_RELOAD_HOVER } else { ICON_RELOAD_NORMAL });

            // Home Button
            let home = layout.home_button_rect();
            let is_home_hover = self.hovered_item == ChromeHitResult::BtnHome;
            Self::render_toolbar_button(mem_dc, self.atlas_dc, home, is_home_hover, gdi.brush_hover, if is_home_hover { ICON_HOME_HOVER } else { ICON_HOME_NORMAL });

            // Bookmark Button (Dynamic Fill Status)
            let bm = layout.bookmark_button_rect();
            let is_bm_hover = self.hovered_item == ChromeHitResult::BtnBookmark;
            let bm_idx = if self.is_current_page_bookmarked {
                if is_bm_hover { ICON_BM_FILLED_HOVER } else { ICON_BM_FILLED_NORMAL }
            } else {
                if is_bm_hover { ICON_BM_OUTLINE_HOVER } else { ICON_BM_OUTLINE_NORMAL }
            };


            // Menu Button
            let menu = layout.menu_button_rect();
            let is_menu_hover = self.hovered_item == ChromeHitResult::BtnMenu;
            Self::render_toolbar_button(mem_dc, self.atlas_dc, menu, is_menu_hover, gdi.brush_hover, if is_menu_hover { ICON_MENU_HOVER } else { ICON_MENU_NORMAL });

            // 9. Render Omnibox Container Frame
            let omnibox = layout.omnibox_rect();
            let focused=windows::Win32::UI::Input::KeyboardAndMouse::GetFocus()==self.hwnd_omnibox;
            let old=SelectObject(mem_dc,gdi.brush_omnibox_bg);
            let _=SelectObject(mem_dc,if focused {gdi.pen_accent}else{gdi.pen_omnibox_border});
            let _=windows::Win32::Graphics::Gdi::RoundRect(mem_dc,omnibox.0,omnibox.1,omnibox.0+omnibox.2,omnibox.1+omnibox.3,14,14);
            let _=SelectObject(mem_dc,old);
            let _=SelectObject(mem_dc,div_pen);
            Self::render_toolbar_button(mem_dc,self.atlas_dc,bm,is_bm_hover,gdi.brush_hover,bm_idx);
            let pen=CreatePen(PS_SOLID,1,self.theme.tab_text_inactive);
            let _=SelectObject(mem_dc,pen);
            for (slot,hit) in [(3,ChromeHitResult::Downloads),(2,ChromeHitResult::PrivateTab),(1,ChromeHitResult::Stats)]{
                let (x,y,w,h)=layout.utility(slot);
                if w==0{continue}
                if self.hovered_item==hit{FillRect(mem_dc,&RECT{left:x,top:y,right:x+w,bottom:y+h},gdi.brush_hover);}
                let line=|a,b,c,d|{let _=MoveToEx(mem_dc,x+15+a,y+15+b,None);let _=LineTo(mem_dc,x+15+c,y+15+d);};
                match slot{
                    3=>{line(0,-6,0,3);line(-4,-1,0,3);line(0,3,5,-2);line(-5,5,6,5);}
                    2=>{line(-7,0,8,0);line(-4,0,-3,-5);line(-3,-5,3,-5);line(3,-5,4,0);
                        let old=SelectObject(mem_dc,gdi.brush_tab_inactive);
                        for dx in [-4,4]{let _=windows::Win32::Graphics::Gdi::Ellipse(mem_dc,x+dx+12,y+16,x+dx+18,y+22);}
                        let _=SelectObject(mem_dc,old);line(-1,3,2,3);}
                    _=>{line(-5,5,6,5);line(-4,4,-4,0);line(0,4,0,-5);line(4,4,4,-2);}
                }
            }
            let _=SelectObject(mem_dc,div_pen);let _=DeleteObject(pen);
            if active_tab.is_some_and(|t|t.is_private) && !is_vertical && layout.new_tab_button_rect_for_tabs(tabs).0+36<layout.window_width-230{
                let mut r=RECT{left:layout.window_width-228,top:8,right:layout.window_width-150,bottom:35};
                let purple=CreateSolidBrush(windows::Win32::Foundation::COLORREF(0x784132));
                let prev=SelectObject(mem_dc,purple);
                let _=windows::Win32::Graphics::Gdi::RoundRect(mem_dc,r.left,r.top,r.right,r.bottom,22,22);
                let _=SelectObject(mem_dc,prev);let _=DeleteObject(purple);
                SetTextColor(mem_dc,windows::Win32::Foundation::COLORREF(0xffffff));
                let mut label="Private".encode_utf16().collect::<Vec<_>>();
                DrawTextW(mem_dc,&mut label,&mut r,DT_CENTER|DT_VCENTER|DT_SINGLELINE);
            }
            // Render Lucide ShieldCheck security icon on the left of omnibox
            if self.hovered_item == ChromeHitResult::BtnShield {
                let r = RECT {
                    left: omnibox.0 + 5,
                    top: omnibox.1 + (omnibox.3 - 22) / 2,
                    right: omnibox.0 + 29,
                    bottom: omnibox.1 + (omnibox.3 + 22) / 2,
                };
                FillRect(mem_dc, &r, gdi.brush_hover);
            }
            Self::draw_atlas_icon(mem_dc, self.atlas_dc, ICON_SHIELD_CHECK, omnibox.0 + 8, omnibox.1 + (omnibox.3 - 18) / 2, 18, 18);

            let _ = SelectObject(mem_dc, old_pen);
            if mem_dc == hdc {
                let _ = SelectObject(mem_dc, old_font);
                return;
            }

            // BitBlt double buffer to screen HDC (split regions in vertical mode so WebView2 child HWND isn't overdrawn)
            if is_vertical {
                let _ = BitBlt(hdc, 0, 0, layout.window_width, TOOLBAR_HEIGHT, mem_dc, 0, 0, SRCCOPY);
                let _ = BitBlt(
                    hdc,
                    0,
                    TOOLBAR_HEIGHT,
                    sidebar_w,
                    (layout.window_height - TOOLBAR_HEIGHT).max(0),
                    mem_dc,
                    0,
                    TOOLBAR_HEIGHT,
                    SRCCOPY,
                );
            } else {
                let _ = BitBlt(
                    hdc,
                    0,
                    0,
                    layout.window_width,
                    TOP_CHROME_HEIGHT,
                    mem_dc,
                    0,
                    0,
                    SRCCOPY,
                );
            }

            let _ = SelectObject(mem_dc, old_font);
        }
    }

    unsafe fn render_sidebar_toggle_button(
        mem_dc: HDC,
        rect: (i32, i32, i32, i32),
        is_hovered: bool,
        hover_brush: HBRUSH,
        icon_pen: HPEN,
        restore_pen: HPEN,
        is_collapsed: bool,
    ) {
        if is_hovered {
            let r = RECT {
                left: rect.0 + 2,
                top: rect.1 + 2,
                right: rect.0 + rect.2 - 2,
                bottom: rect.1 + rect.3 - 2,
            };
            FillRect(mem_dc, &r, hover_brush);
        }

        // Draw crisp 14x12 sidebar panel icon in GDI (box with vertical split line)
        let _ = SelectObject(mem_dc, icon_pen);
        let left = rect.0 + (rect.2 - 14) / 2;
        let top = rect.1 + (rect.3 - 12) / 2;
        let right = left + 14;
        let bottom = top + 12;

        let _ = MoveToEx(mem_dc, left, top, None);
        let _ = LineTo(mem_dc, right, top);
        let _ = LineTo(mem_dc, right, bottom);
        let _ = LineTo(mem_dc, left, bottom);
        let _ = LineTo(mem_dc, left, top);

        let split_x = if is_collapsed { left + 4 } else { left + 6 };
        let _ = MoveToEx(mem_dc, split_x, top + 1, None);
        let _ = LineTo(mem_dc, split_x, bottom);

        let _ = SelectObject(mem_dc, restore_pen);
    }

    // --- Vector Icon Atlas Drawing Helpers ---

    unsafe fn draw_atlas_icon(
        mem_dc: HDC,
        atlas_dc: HDC,
        icon_idx: usize,
        dest_x: i32,
        dest_y: i32,
        dest_w: i32,
        dest_h: i32,
    ) {
        let src_x = (icon_idx as i32) * ATLAS_ICON_SIZE;
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let _ = AlphaBlend(
            mem_dc,
            dest_x,
            dest_y,
            dest_w,
            dest_h,
            atlas_dc,
            src_x,
            0,
            ATLAS_ICON_SIZE,
            ATLAS_ICON_SIZE,
            blend,
        );
    }

    unsafe fn render_toolbar_button(
        mem_dc: HDC,
        atlas_dc: HDC,
        rect: (i32, i32, i32, i32),
        is_hovered: bool,
        hover_brush: HBRUSH,
        icon_idx: usize,
    ) {
        if is_hovered {
            let r = RECT {
                left: rect.0 + 2,
                top: rect.1 + 2,
                right: rect.0 + rect.2 - 2,
                bottom: rect.1 + rect.3 - 2,
            };
            FillRect(mem_dc, &r, hover_brush);
        }

        let icon_w = 16;
        let icon_h = 16;
        let icon_x = rect.0 + (rect.2 - icon_w) / 2;
        let icon_y = rect.1 + (rect.3 - icon_h) / 2;
        Self::draw_atlas_icon(mem_dc, atlas_dc, icon_idx, icon_x, icon_y, icon_w, icon_h);
    }

    unsafe extern "system" fn omnibox_subclass_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut OmniboxSubclassContext;
        if ptr.is_null() {
            return LRESULT(0);
        }

        if msg == WM_SETFOCUS || msg == WM_KILLFOCUS {
            use windows::Win32::UI::WindowsAndMessaging::{GetAncestor,GA_ROOT};
            let root = GetAncestor(hwnd,GA_ROOT);
            if !root.0.is_null() {let _ = windows::Win32::Graphics::Gdi::InvalidateRect(root, None, false);}
        }
        match msg {
            WM_SETFOCUS => {
                (*ptr).local.load(hwnd); (*ptr).just_got_focus = true;
            }
            WM_KILLFOCUS => {
                (*ptr).local=Default::default();
                (*ptr).just_got_focus = false;
            }
            WM_LBUTTONUP => {
                let res = CallWindowProcW((*ptr).orig_proc, hwnd, msg, wparam, lparam);
                if (*ptr).just_got_focus {
                    (*ptr).just_got_focus = false;
                    let _ = SendMessageW(hwnd, EM_SETSEL, WPARAM(0), LPARAM(-1));
                }
                return res;
            }
            0x10d => {(*ptr).local.dismiss();(*ptr).local.composing=true;}
            0x10e => (*ptr).local.composing=false,
            0x302 => {
 let result=CallWindowProcW((*ptr).orig_proc,hwnd,msg,wparam,lparam);
 let mut b=[0u16;2048];let n=GetWindowTextW(hwnd,&mut b);
 let q=String::from_utf16_lossy(&b[..n as usize]);(*ptr).local.search(&q);(*ptr).local.preview(hwnd,&q,true);return result
 }
 0x819b=>{if (*ptr).local.pick(wparam.0){SendMessageW(hwnd,WM_KEYDOWN,WPARAM(13),LPARAM(0));}return LRESULT(0)}
 0x300 | 0x303 | 0x201 => (*ptr).local.dismiss(),
            WM_KEYDOWN => {
                if (*ptr).local.composing{return CallWindowProcW((*ptr).orig_proc,hwnd,msg,wparam,lparam)}
                (*ptr).local.ensure_current(hwnd);
                if matches!(wparam.0,38|40){
                    if let Some(value)=(*ptr).local.cycle(wparam.0==38){(*ptr).local.show(hwnd,&value);return LRESULT(0)}
                }
                if wparam.0!=13 {(*ptr).local.dismiss()}

                if wparam.0 == VK_RETURN.0 as usize {
                    let len = GetWindowTextLengthW(hwnd);
                    if len > 0 {
                        let mut buf: Vec<u16> = vec![0; (len + 1) as usize];
                        let read = GetWindowTextW(hwnd, &mut buf);
                        if read > 0 {
                            let text = String::from_utf16_lossy(&buf[..read as usize]);
                            let selection=(*ptr).local.selected().cloned();
                            (*ptr).local.dismiss();
                            if let Some((url,id))=selection{
                                if let Some(id)=id {
                                    use windows::Win32::UI::WindowsAndMessaging::*;
                                    let root=GetAncestor(hwnd,GA_ROOT);
                                    let p=GetWindowLongPtrW(root,GWLP_USERDATA) as *mut crate::browser::host_window::WindowContext;
                                    if !p.is_null(){
                                        let valid={let tabs=(*p).tab_manager.borrow();tabs.get_tab(id).is_some_and(|t|t.url==url&&tabs.get_active_tab().is_some_and(|a|a.is_private==t.is_private))};
                                        if valid{crate::browser::HostWindow::select_tab(root,p,id);return LRESULT(0)}
                                    }
                                }
                                ((*ptr).on_enter)(url);
                            }else if !text.starts_with('%'){((*ptr).on_enter)(text);}
                        }
                    }
                    return LRESULT(0);
                }

                // Handle Ctrl + A (Select All)
                if wparam.0 == 0x41 || wparam.0 == b'a' as usize || wparam.0 == b'A' as usize {
                    let ctrl_pressed = (GetKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0;
                    if ctrl_pressed {
                        let _ = SendMessageW(hwnd, EM_SETSEL, WPARAM(0), LPARAM(-1));
                        return LRESULT(0);
                    }
                }
            }
            WM_CHAR => {
                if wparam.0>=32 && !(*ptr).local.composing {
                    let result=CallWindowProcW((*ptr).orig_proc,hwnd,msg,wparam,lparam);
                    let len=GetWindowTextLengthW(hwnd);
                    if (1..512).contains(&len)&&SendMessageW(hwnd,0xb0,WPARAM(0),LPARAM(0)).0&65535==len as isize{
                        let mut buf=vec![0u16;len as usize+1];GetWindowTextW(hwnd,&mut buf);
                        if let Ok(text)=String::from_utf16(&buf[..len as usize]){
                            if let Some(value)=(*ptr).local.search(&text){(*ptr).local.show(hwnd,&value)} (*ptr).local.preview(hwnd,&text,false);
                        }
                    }
                    return result
                }
                if wparam.0 == VK_RETURN.0 as usize {
                    // Suppress ding sound on Enter
                    return LRESULT(0);
                }
                if wparam.0 == 1 {
                    // Suppress ding/beep sound on Ctrl + A
                    return LRESULT(0);
                }
            }
            _ => {}
        }

        CallWindowProcW((*ptr).orig_proc, hwnd, msg, wparam, lparam)
    }
}

impl Drop for BrowserChrome {
    fn drop(&mut self) {
        unsafe {
            let ptr = GetWindowLongPtrW(self.hwnd_omnibox, GWLP_USERDATA) as *mut OmniboxSubclassContext;
            if !ptr.is_null() {
                let _ = Box::from_raw(ptr);
                SetWindowLongPtrW(self.hwnd_omnibox, GWLP_USERDATA, 0);
            }
            let _ = DeleteDC(self.atlas_dc);
            let _ = DeleteObject(self.atlas_bmp);
            let _ = DeleteObject(self.font);
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn test_loader_animation_lifecycle() {
        // Start loading
        let mut is_loading = true;
        let mut loader_progress = 0.15f32;
        let mut loader_anim_tick = 0u32;
        let mut loader_completed_fade = 0u8;

        assert!(is_loading);
        assert_eq!(loader_progress, 0.15);
        assert_eq!(loader_completed_fade, 0);

        // Step ticks
        for _ in 0..10 {
            loader_anim_tick = (loader_anim_tick + 1) % 180;
            if loader_progress < 0.90 {
                loader_progress += 0.008;
            }
        }
        assert!(loader_progress > 0.15);
        assert_eq!(loader_anim_tick, 10);

        // Finish loading
        is_loading = false;
        loader_progress = 1.0;
        loader_completed_fade = 15;

        let mut continuing = true;
        while continuing {
            if is_loading {
                loader_anim_tick = (loader_anim_tick + 1) % 180;
                if loader_progress < 0.90 {
                    loader_progress += 0.008;
                }
            } else if loader_completed_fade > 0 {
                loader_completed_fade = loader_completed_fade.saturating_sub(1);
                loader_progress = 1.0;
                continuing = loader_completed_fade > 0;
            } else {
                continuing = false;
            }
        }
        assert_eq!(loader_completed_fade, 0);
        assert!(!continuing);
    }
}
