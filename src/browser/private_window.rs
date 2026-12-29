use super::*;
use crate::app::application::ApplicationPaths;
use windows::Win32::UI::WindowsAndMessaging::{DestroyWindow, MessageBoxW, MB_ICONERROR};

thread_local! {
    static WINDOWS: RefCell<Vec<HWND>>=const {RefCell::new(Vec::new())};
}
pub(super) fn register(hwnd: HWND) {
    WINDOWS.with(|w| w.borrow_mut().push(hwnd))
}
pub(super) fn unregister(hwnd: HWND) -> bool {
    WINDOWS.with(|w| {
        let mut list = w.borrow_mut();
        list.retain(|h| *h != hwnd);
        list.is_empty()
    })
}
pub(super) fn target(root: HWND) -> Option<HWND> {
    WINDOWS.with(|w| {
        let w = w.borrow();
        if w.contains(&root) {
            Some(root)
        } else {
            None
        }
    })
}
pub(crate) unsafe fn is_private(hwnd: HWND) -> bool {
    if target(hwnd).is_none() {
        return false;
    }
    let p = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut WindowContext;
    !p.is_null() && (*p).private_window
}
pub(crate) unsafe fn open(owner: HWND, ptr: *mut WindowContext, url: &str) -> Option<HWND> {
    let created = build(ptr, url);
    if created.is_none() {
        MessageBoxW(
            owner,
            w!("Nexora could not start a private session. No regular tab was opened."),
            w!("Private window unavailable"),
            MB_ICONERROR,
        );
    }
    created
}
unsafe fn build(ptr: *mut WindowContext, url: &str) -> Option<HWND> {
    let data = ApplicationPaths::resolve().ok()?.engine_data_dir;
    let mode = (*ptr).streaming_engine_mode;
    let parent = (*ptr).webview.clone()?;
    let tabs = Rc::new(RefCell::new(crate::tabs::TabManager::new()));
    let id = tabs
        .borrow_mut()
        .create_private_tab(url, Some("Private · New tab"));
    let win = HostWindow::new(
        "Private · Nexora",
        1100,
        730,
        (*ptr).theme,
        "nexora://home",
        &(*ptr).default_search_engine,
        tabs,
        true,
        10,
        mode,
    )
    .ok()?;
    let h = win.hwnd();
    let ctx = GetWindowLongPtrW(h, GWLP_USERDATA) as *mut WindowContext;
    (*ctx).private_window = true;

    if win.init_chrome().is_err() {
        let _ = DestroyWindow(h);
        return None;
    }
    let (x, y, width, height) = (*ctx).current_webview_rect();
    let rect = RECT {
        left: x,
        top: y,
        right: x + width,
        bottom: y + height,
    };
    // Privacy is set on the model before any controller, session or renderer starts.
    let created = match parent.as_ref() {
        BrowserEngine::Ultralight(ul) => ul.sibling(h, rect, url).map(BrowserEngine::Ultralight),
        _ => BrowserEngine::new_for_tab(mode, h, &data, id, url, rect),
    };
    let Ok(engine) = created else {
        let _ = DestroyWindow(h);
        return None;
    };
    win.set_webview(Rc::new(engine));
    win.update_omnibox_url(url);
    win.show();
    Some(h)
}
