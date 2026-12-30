use super::*;
use crate::app::application::{valid_launch_url, ApplicationPaths};
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyWindow, GetWindowRect, IsZoomed, MoveWindow, SW_MAXIMIZE, SW_RESTORE,
};
#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Snapshot {
    name: String,
    urls: Vec<String>,
    groups: Vec<Option<usize>>,
    collapsed: Vec<bool>,
    selected: usize,
    side: Option<String>,
}
const STORE: &str = "workspace-layouts.json";
const LAST: &str = "last-layout.json";
fn save(file: &str, value: &impl serde::Serialize) -> bool {
    let Some(path) = collection_path(file) else {
        return false;
    };
    let Ok(bytes) = serde_json::to_vec(value) else {
        return false;
    };
    let tmp = path.with_extension("part");
    std::fs::write(&tmp, bytes)
        .and_then(|_| std::fs::rename(tmp, path))
        .is_ok()
}
fn load() -> Vec<Snapshot> {
    let mut slots: Vec<Snapshot> = collection_path(STORE)
        .and_then(|p| std::fs::read(p).ok())
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_else(|| {
            read_collection(WORKSPACES)
                .into_iter()
                .enumerate()
                .map(|(i, urls)| Snapshot {
                    groups: vec![Some(i); urls.len()],
                    urls,
                    ..Default::default()
                })
                .collect()
        });
    slots.resize_with(GROUPS.len(), Default::default);
    for (slot, name) in slots.iter_mut().zip(GROUPS) {
        if slot.name.is_empty() {
            slot.name = name.into()
        }
    }
    slots
}
fn capture(tabs: &[crate::tabs::Tab], filter: Option<&str>, side: Option<String>) -> Snapshot {
    let mut snap = Snapshot {
        side,
        ..Default::default()
    };
    for t in tabs.iter().filter(|t| {
        !t.is_private && valid_launch_url(&t.url) && filter.is_none_or(|g| t.group == Some(g))
    }) {
        if t.is_active() {
            snap.selected = snap.urls.len()
        }
        snap.urls.push(t.url.clone());
        snap.groups
            .push(GROUPS.iter().position(|g| Some(*g) == t.group));
        snap.collapsed.push(t.collapsed);
    }
    snap
}
fn apply(tabs: &mut [crate::tabs::Tab], snap: &Snapshot) -> Option<usize> {
    if snap.urls.is_empty() || workspace_urls(tabs, None) != snap.urls {
        return None;
    }
    let mut selected = None;
    for (i, t) in tabs
        .iter_mut()
        .filter(|t| !t.is_private && valid_launch_url(&t.url))
        .enumerate()
    {
        t.group = snap
            .groups
            .get(i)
            .copied()
            .flatten()
            .and_then(|n| GROUPS.get(n).copied());
        t.collapsed = t.group.is_some() && snap.collapsed.get(i) == Some(&true);
        if i == snap.selected || selected.is_none() {
            selected = Some(t.id)
        }
    }
    selected
}
unsafe fn context(h: HWND) -> *mut WindowContext {
    GetWindowLongPtrW(h, GWLP_USERDATA) as *mut WindowContext
}
unsafe fn side_url(p: *mut WindowContext) -> Option<String> {
    let pane = context((*p).side?).as_ref()?;
    let tabs = pane.tab_manager.borrow();
    tabs.get_active_tab()
        .filter(|t| !t.is_private && valid_launch_url(&t.url))
        .map(|t| t.url.clone())
}
pub(crate) unsafe fn checkpoint(p: *mut WindowContext) {
    if (*p).parent_pane.is_some() {
        return;
    }
    let snap = capture((*p).tab_manager.borrow().tabs(), None, side_url(p));
    let _ = save(LAST, &snap);
}
pub(crate) unsafe fn restore(h: HWND) {
    let p = context(h);
    if p.is_null() {
        return;
    }
    let Some(snap): Option<Snapshot> = collection_path(LAST)
        .and_then(|path| std::fs::read(path).ok())
        .and_then(|b| serde_json::from_slice(&b).ok())
    else {
        return;
    };
    if apply((*p).tab_manager.borrow_mut().tabs_mut(), &snap).is_none() {
        return;
    }
    if let Some(url) = snap.side {
        split(h, p, &url);
    }
}
pub(crate) unsafe fn detach(p: *mut WindowContext) -> bool {
    if let Some(main) = (*p).parent_pane {
        if let Some(owner) = context(main).as_mut() {
            owner.side = None;
            if !owner.is_closing.load(Ordering::SeqCst) {
                let r = owner.before_split;
                let zoomed = owner.was_zoomed;
                let _ = MoveWindow(
                    main,
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    true,
                );
                if zoomed {
                    let _ = ShowWindow(main, SW_MAXIMIZE);
                }
            }
        }
        return true;
    }
    if let Some(side) = (*p).side.take() {
        let _ = DestroyWindow(side);
    }
    false
}
pub(crate) unsafe fn split(h: HWND, p: *mut WindowContext, url: &str) -> bool {
    if !valid_launch_url(url) || (*p).side.is_some() || (*p).parent_pane.is_some() {
        return false;
    }
    let mode = (*p).streaming_engine_mode;
    let tabs = Rc::new(RefCell::new(crate::tabs::TabManager::new()));
    tabs.borrow_mut().create_tab(url, None);
    let Ok(paths) = ApplicationPaths::resolve() else {
        return false;
    };
    let Ok(win) = HostWindow::new(
        "Nexora · Split",
        720,
        600,
        (*p).theme,
        &(*p).homepage,
        &(*p).default_search_engine,
        tabs,
        true,
        10,
        mode,
    ) else {
        return false;
    };
    let side = win.hwnd();
    let q = context(side);
    (*q).parent_pane = Some(h);
    (*q).recovery_manager = None;
    (*q).session_manager = None;
    let mut r = RECT::default();
    let _ = GetWindowRect(h, &mut r);
    (*p).before_split = r;
    (*p).was_zoomed = IsZoomed(h).as_bool();
    if win.init_chrome().is_err() {
        let _ = DestroyWindow(side);
        return false;
    }
    let bounds = RECT {
        left: 0,
        top: 80,
        right: 720,
        bottom: 600,
    };
    let created = match (*p).webview.as_deref() {
        Some(BrowserEngine::Ultralight(ul)) => {
            ul.sibling(side, bounds, url).map(BrowserEngine::Ultralight)
        }
        _ => BrowserEngine::new_for_mode(mode, side, &paths.engine_data_dir, url, bounds),
    };
    let Ok(engine) = created else {
        let _ = DestroyWindow(side);
        return false;
    };
    win.set_webview(Rc::new(engine));
    win.update_omnibox_url(url);
    (*p).side = Some(side);
    if (*p).was_zoomed {
        let _ = ShowWindow(h, SW_RESTORE);
        let _ = GetWindowRect(h, &mut (*p).before_split);
    }
    let width = (r.right - r.left) / 2;
    let height = r.bottom - r.top;
    let _ = MoveWindow(h, r.left, r.top, width, height, true);
    let _ = MoveWindow(side, r.left + width, r.top, width, height, true);
    win.show();
    true
}

pub(crate) unsafe fn rename(h: HWND, p: *mut WindowContext, text: &str) -> bool {
    if let Some(arg)=text.strip_prefix(":tabname "){
        let (id,name)=arg.split_once(' ').unwrap_or((arg,""));
        let mut tabs=(*p).tab_manager.borrow_mut();
        if let Some(tab)=id.parse().ok().and_then(|id|tabs.get_tab_mut(id)){
            let label=menu_text(name.trim());
            tab.alias=(!label.is_empty()).then_some(label);
        }
        if let Some(c)=&(*p).chrome{c.set_omnibox_text(tabs.get_active_tab().map(|t|t.url.as_str()).unwrap_or(""))}
        drop(tabs);(*p).invalidate_chrome(h);return true;
    }
    let Some(arg) = text.strip_prefix(":workspace ") else {
        return false;
    };
    if let Some((i, name)) = arg.trim().split_once(' ') {
        let mut slots = load();
        if let Some(s) = i
            .parse::<usize>()
            .ok()
            .and_then(|i| i.checked_sub(1))
            .and_then(|i| slots.get_mut(i))
        {
            s.name = name
                .trim()
                .chars()
                .filter(|c| !c.is_control())
                .take(40)
                .collect();
            if !s.name.is_empty() && save(STORE, &slots) {
                let url = (*p)
                    .tab_manager
                    .borrow()
                    .get_active_tab()
                    .map(|t| t.url.clone())
                    .unwrap_or_default();
                if let Some(c) = &(*p).chrome {
                    c.set_omnibox_text(&url)
                }
                return true;
            }
        }
    }
    HostWindow::choose(h, "Enter a workspace number and a name", &[]);
    true
}
pub(crate) unsafe fn menu(h: HWND, p: *mut WindowContext) {
    let mut slots = load();
    let choose = HostWindow::choose;
    let mut items = vec![
        "Assign active tab".into(),
        "Ungroup active tab".into(),
        if (*p).side.is_some() {
            "Close split view".into()
        } else {
            "Open public address beside this window…".into()
        },
    ];
    for (i, s) in slots.iter().enumerate() {
        let count = (*p)
            .tab_manager
            .borrow()
            .tabs()
            .iter()
            .filter(|t| !t.is_private && t.group == Some(GROUPS[i]))
            .count();
        items.push(format!(
            "{}\t{count} live · {} saved",
            menu_text(&s.name),
            s.urls.len()
        ));
    }
    let cmd = HostWindow::picker(h, "Groups and workspaces", &items, "\u{e8f1}", &["\u{e710}","\u{e738}","\u{e8a9}","\u{e821}","\u{e77b}","\u{e82d}","\u{e8b7}","\u{e8f1}","\u{e768}"], &[3]);
    if cmd == 0 {
        return;
    }
    if cmd <= 2 {
        let group = if cmd == 1 {
            let n = HostWindow::picker(
                h,
                "Assign tab",
                &slots.iter().map(|s| menu_text(&s.name)).collect::<Vec<_>>(), "\u{e8f1}", &["\u{e821}","\u{e77b}","\u{e82d}","\u{e8b7}","\u{e8f1}","\u{e768}"], &[]);
            let Some(&g) = GROUPS.get(n.wrapping_sub(1)) else {
                return;
            };
            Some(g)
        } else {
            None
        };
        if let Some(t) = (*p)
            .tab_manager
            .borrow_mut()
            .get_active_tab_mut()
            .filter(|t| !t.is_private)
        {
            t.group = group;
            t.collapsed = false
        }
    } else if cmd == 3 {
        if let Some(side) = (*p).side {
            let _ = DestroyWindow(side);
            return;
        }
        let url = (*p)
            .tab_manager
            .borrow()
            .get_active_tab()
            .filter(|t| !t.is_private)
            .map(|t| t.url.clone());
        if let Some(url) = url.filter(|s| valid_launch_url(s)) {
            if choose(
                h,
                "Opens a second copy of the address. Form data stays here.",
                &["Open split view".into()],
            ) == 1
                && !split(h, p, &url)
            {
                choose(h, "Split view unavailable", &[]);
            }
        } else {
            choose(h, "Choose a public website first", &[]);
        }
    } else {
        let i = cmd - 4;
        let Some(&g) = GROUPS.get(i) else { return };
        let slot = &slots[i];
        let tabs = (*p).tab_manager.borrow();
        let members: Vec<_> = tabs
            .tabs()
            .iter()
            .filter(|t| !t.is_private && t.group == Some(g))
            .collect();
        let folded = members.iter().any(|t| t.collapsed);
        let mut actions = [
            "Save group snapshot",
            "Save all public tabs",
            "Open snapshot",
            "Delete snapshot",
            "Rename workspace…",
            "Collect tabs from this origin",
            if folded {
                "Expand group"
            } else {
                "Collapse group"
            },
        ]
        .map(String::from)
        .to_vec();
        for t in &members {
            actions.push(format!("Switch to {}", menu_text(&t.title)))
        }
        let ids: Vec<_> = members.iter().map(|t| t.id).collect();
        drop(tabs);
        match HostWindow::picker(h, &menu_text(&slot.name), &actions, "\u{e8a5}", &["\u{e74e}","\u{e792}","\u{e8e5}","\u{e74d}","\u{e70f}","\u{e8b7}","\u{e8cb}"], &[4,7]) {
            a @ (1 | 2 | 4) => {
                let mut snap = if a == 4 {
                    Snapshot::default()
                } else {
                    capture(
                        (*p).tab_manager.borrow().tabs(),
                        (a == 1).then_some(g),
                        side_url(p),
                    )
                };
                if a != 4 && snap.urls.is_empty() {
                    choose(h, "No public websites to save", &[]);
                    return;
                }
                if !slot.urls.is_empty()
                    && choose(
                        h,
                        "Replace the saved snapshot?",
                        &[if a == 4 {
                            "Delete".into()
                        } else {
                            "Replace".into()
                        }],
                    ) != 1
                {
                    return;
                }
                snap.name = slot.name.clone();
                slots[i] = snap;
                if !save(STORE, &slots) {
                    choose(h, "Could not save snapshot", &[]);
                }
            }
            3 => {
                if slot.urls.is_empty() || !slot.urls.iter().all(|u| valid_launch_url(u)) {
                    choose(h, "No valid saved pages", &[]);
                    return;
                }
                let mut tabs = (*p).tab_manager.borrow_mut();
                let start = tabs.tab_count();
                tabs.append_dormant(&slot.urls);
                let selected = apply(&mut tabs.tabs_mut()[start..], slot);
                drop(tabs);
                if let Some(id) = selected {
                    HostWindow::select_tab(h, p, id)
                }
                if let Some(url) = &slot.side {
                    split(h, p, url);
                }
            }
            5 => {
                if let Some(c) = &(*p).chrome {
                    let prefix = format!(":workspace {} ", i + 1);
                    let _ = SetFocus(c.hwnd_omnibox);
                    c.set_omnibox_text(&format!("{}{}", prefix, slot.name));
                    SendMessageW(c.hwnd_omnibox, EM_SETSEL, WPARAM(prefix.len()), LPARAM(-1));
                }
            }
            6 => {
                let mut tabs = (*p).tab_manager.borrow_mut();
                let Some(origin) = tabs
                    .get_active_tab()
                    .filter(|t| !t.is_private)
                    .and_then(|t| filter_origin(&t.url))
                else {
                    return;
                };
                for t in tabs
                    .tabs_mut()
                    .iter_mut()
                    .filter(|t| !t.is_private && filter_origin(&t.url).as_ref() == Some(&origin))
                {
                    t.group = Some(g);
                    t.collapsed = false;
                }
            }
            7 => {
                for t in (*p)
                    .tab_manager
                    .borrow_mut()
                    .tabs_mut()
                    .iter_mut()
                    .filter(|t| !t.is_private && t.group == Some(g))
                {
                    t.collapsed = !folded;
                }
            }
            n => {
                if let Some(&id) = ids.get(n.wrapping_sub(8)) {
                    HostWindow::select_tab(h, p, id)
                }
            }
        }
    }
    crate::navigation::local::invalidate();
    let _ = InvalidateRect(h, None, false);
}
#[test]
fn restores_public_selection_and_layout() {
    let mut tm = crate::tabs::TabManager::new();
    tm.create_tab("https://one.test", None);
    tm.create_private_tab("https://secret.test", None);
    let id = tm.create_tab("https://two.test", None);
    let t = tm.get_tab_mut(id).unwrap();
    t.group = Some("Work");
    t.collapsed = true;
    let snap = capture(tm.tabs(), None, None);
    assert_eq!(snap.urls.len(), 2);
    assert!(!serde_json::to_string(&snap).unwrap().contains("secret"));
    let mut tm = crate::tabs::TabManager::new();
    tm.append_dormant(&snap.urls);
    let selected = apply(tm.tabs_mut(), &snap);
    assert_eq!(selected, Some(tm.tabs()[1].id));
    assert!(tm.tabs()[1].collapsed);
}
