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
    let created = build(ptr, url, true);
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
pub(super) unsafe fn app_window(p:*mut WindowContext,url:&str)->Option<HWND>{build(p,url,false)}
unsafe fn build(ptr: *mut WindowContext, url: &str, private: bool) -> Option<HWND> {
    let data = ApplicationPaths::resolve().ok()?.engine_data_dir;
    let mode = (*ptr).streaming_engine_mode;
    let parent = (*ptr).webview.clone()?;
    let tabs = Rc::new(RefCell::new(crate::tabs::TabManager::new()));
    let id = if private {
        tabs.borrow_mut()
            .create_private_tab(url, Some("Private · New tab"))
    } else {
        tabs.borrow_mut().create_tab(url, None)
    };
    let win = HostWindow::new(
        if private {
            "Private · Nexora"
        } else {
            "Nexora"
        },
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
    (*ctx).private_window = private;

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
pub(super) unsafe fn move_to_window(
    h: HWND,
    p: *mut WindowContext,
    id: usize,
    target: Option<HWND>,
) {
    let Some(url) = (*p)
        .tab_manager
        .borrow()
        .get_tab(id)
        .filter(|t| !t.is_private && !t.locked && crate::app::application::valid_launch_url(&t.url))
        .map(|t| t.url.clone())
    else {
        return;
    };
    let choice = HostWindow::choose(
        h,
        "Reopen the address in another window? Unsaved edits and back history stay here.",
        &[
            "Open copy".into(),
            "Move address and close original".into(),
            "Cancel".into(),
        ],
    );
    if !matches!(choice, 1 | 2) || GetWindowLongPtrW(h, GWLP_USERDATA) != p as isize {
        return;
    }
    let opened = if let Some(other) = target {
        if self::target(other).is_none() || is_private(other) {
            return;
        }
        let dest = GetWindowLongPtrW(other, GWLP_USERDATA) as *mut WindowContext;
        if dest.is_null() || dest == p {
            return;
        }
        let before = (*dest).tab_manager.borrow().tab_count();
        HostWindow::open_tab_at(other, dest, false, url.clone());
        (*dest).tab_manager.borrow().tab_count() > before
    } else {
        build(p, &url, false).is_some()
    };
    if choice == 2
        && opened
        && GetWindowLongPtrW(h, GWLP_USERDATA) == p as isize
        && (*p)
            .tab_manager
            .borrow()
            .get_tab(id)
            .is_some_and(|t| t.url == url)
    {
        HostWindow::close_tabs(h, p, id, IDM_TAB_CLOSE_TAB);
    }
}
pub(super) unsafe fn close_all(h: HWND) {
    let list = WINDOWS
        .with(|w| w.borrow().clone())
        .into_iter()
        .filter(|&win| is_private(win))
        .collect::<Vec<_>>();
    if HostWindow::choose(
        h,
        "Close private windows? Unsaved work will be lost.",
        &[
            "Cancel".into(),
            format!("Close {} private windows", list.len()),
        ],
    ) != 2
    {
        return;
    }
    for win in list {
        if is_private(win) {
            let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                win,
                WM_CLOSE,
                WPARAM(0),
                LPARAM(0),
            );
        }
    }
}
