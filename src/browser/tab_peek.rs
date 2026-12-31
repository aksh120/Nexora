use super::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::*;
pub(super) unsafe fn hide(p: *mut WindowContext) {
    let popup = std::mem::take(&mut (*p).preview_window);
    if !popup.0.is_null() {
        let _ = DestroyWindow(popup);
    }
}
pub(super) unsafe fn open(h: HWND, p: *mut WindowContext) {
    if (*p).private_window || (*p).drag_tab_idx.is_some() || GetForegroundWindow() != h {
        return;
    }
    let mut pt = POINT::default();
    if GetCursorPos(&mut pt).is_err() {
        return;
    }
    let mut frame = RECT::default();
    let _ = GetWindowRect(h, &mut frame);
    let class = w!("NexoraTabPeek");
    let instance =
        windows::Win32::System::LibraryLoader::GetModuleHandleW(None).unwrap_or_default();
    let _ = RegisterClassW(&WNDCLASSW {
        lpfnWndProc: Some(paint),
        lpszClassName: class,
        hInstance: instance.into(),
        ..Default::default()
    });
    let x = pt.x.min(frame.right - 335).max(frame.left);
    let y = if pt.y + 150 > frame.bottom {
        pt.y - 138
    } else {
        pt.y + 22
    };
    if let Ok(card) = CreateWindowExW(
        WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT,
        class,
        w!("Tab preview"),
        WS_POPUP | WS_VISIBLE,
        x,
        y,
        324,
        114,
        h,
        None,
        windows::Win32::Foundation::HINSTANCE(instance.0),
        None,
    ) {
        (*p).preview_window = card;
        let _=SetTimer(card,2,800,None);let _ = SetTimer(card, 1, 4200, None);
    }
}
unsafe extern "system" fn paint(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let owner = GetWindow(h, GW_OWNER).unwrap_or_default();
    let p = GetWindowLongPtrW(owner, GWLP_USERDATA) as *mut WindowContext;
    if m == WM_NCHITTEST {
        return LRESULT(HTTRANSPARENT as isize);
    }
    if m==WM_TIMER&&w.0==2{let _=InvalidateRect(h,None,false);return LRESULT(0)}
    if m == WM_TIMER && !p.is_null() {
        hide(p);
        return LRESULT(0);
    }
    if m != WM_PAINT || p.is_null() {
        return DefWindowProcW(h, m, w, l);
    }
    let mut ps = PAINTSTRUCT::default();
    let dc = BeginPaint(h, &mut ps);
    let c = surface::colors((*p).theme.is_dark);
    surface::fill(dc, surface::rect(0, 0, 324, 114), c.line, 0);
    surface::fill(dc, surface::rect(1, 1, 322, 112), c.bg, 0);
    if let Ok(tabs) = (*p).tab_manager.try_borrow() {
        if let Some(tab) = (*p)
            .hovered_tab_id
            .and_then(|id| tabs.get_tab(id))
            .filter(|t| !t.is_private)
        {
            let site = url::Url::parse(&tab.url)
                .ok()
                .and_then(|u| u.host_str().map(String::from))
                .unwrap_or_default();
            let state = if tab.is_suspended() {
                "Sleeping"
            } else if tab.media_active || tab.is_playing_audio {
                "Playing"
            } else if tab.is_loading {
                "Loading"
            } else if tab.is_active() {
                "Active"
            } else {
                "Ready"
            };
            surface::text(
                dc,
                surface::rect(15, 8, 294, 23),
                &tab.strip_title(),
                c.text,
                15,
                600,
                DT_LEFT,
            );
            surface::text(
                dc,
                surface::rect(15, 33, 294, 20),
                &{let pid=match (*p).webview.as_deref(){Some(BrowserEngine::Servo(s))=>s.tab_pid(tab.id),Some(BrowserEngine::Ultralight(u))=>u.media.get().and_then(|s|s.tab_pid(tab.id)),_=>None};
            let ram=pid.and_then(crate::performance::memory::renderer_mib).map(|(n,_)|format!("{n} MiB")).unwrap_or_else(||"Shared".into());
            format!("{state} · {ram} · {site}")},
                c.accent,
                13,
                400,
                DT_LEFT,
            );
            surface::text(
                dc,
                surface::rect(15, 60, 294, 42),
                tab.preview_excerpt.as_deref().unwrap_or(&tab.title),
                c.muted,
                13,
                400,
                DT_WORDBREAK,
            );
        }
    }
    let _ = EndPaint(h, &ps);
    LRESULT(0)
}
