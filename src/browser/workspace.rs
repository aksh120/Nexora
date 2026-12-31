use super::*;
use crate::app::application::{valid_launch_url, ApplicationPaths};
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyWindow, GetWindowRect, IsZoomed, MoveWindow, SW_MAXIMIZE, SW_RESTORE,
};
#[derive(Default, Clone, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Snapshot {
    aliases:Vec<Option<String>>,
    locks:Vec<bool>,
    appearance:Option<crate::ui::theme::Appearance>,
    vertical:Option<u8>,
    profile:Option<Profile>,
    rail:Option<bool>,
    home:Option<String>,
    search:Option<String>,
    name: String,
    urls: Vec<String>,
    groups: Vec<Option<usize>>,
    collapsed: Vec<bool>,
    selected: usize,
    side: Option<String>,
    #[serde(default)] extras:Vec<String>,
    #[serde(default)] stacked:bool,
    #[serde(default)] division:i32,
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
        snap.aliases.push(t.alias.clone());
        snap.locks.push(t.locked);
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
        t.alias=snap.aliases.get(i).cloned().flatten();
        t.locked=snap.locks.get(i).copied().unwrap_or(false);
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
    let mut snap = capture((*p).tab_manager.borrow().tabs(), None, side_url(p));
    enrich(p,&mut snap);
    if !(*p).private_window{let _=remember(&snap);}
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
    restore_panes(h,p,&snap);
}
pub(crate) unsafe fn detach(p: *mut WindowContext) -> bool {
    if let Some(main) = (*p).parent_pane {
        if let Some(owner) = context(main).as_mut() {
            owner.extras.retain(|w|context(*w)!=p);
            if owner.side.is_some_and(|w|context(w)==p){
                owner.side=if owner.extras.is_empty(){None}else{Some(owner.extras.remove(0))};
            }
            if owner.side.is_some(){if !owner.is_closing.load(Ordering::SeqCst){tile(main,owner);}return true;}
            owner.sync_scroll=false;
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
    for w in std::mem::take(&mut (*p).extras){let _=DestroyWindow(w);}
    if let Some(side) = (*p).side.take() {
        let _ = DestroyWindow(side);
    }
    false
}
pub(crate) unsafe fn split(h: HWND, p: *mut WindowContext, url: &str) -> bool {
    if !valid_launch_url(url) || (*p).private_window || (*p).extras.len()>=2 || (*p).parent_pane.is_some() {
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
    if (*p).side.is_none(){(*p).before_split=r;(*p).tile_area=r;(*p).was_zoomed=IsZoomed(h).as_bool();}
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
    if (*p).side.is_none(){(*p).side=Some(side)}else{(*p).extras.push(side)}
    if (*p).was_zoomed && (*p).extras.is_empty() {
        let _ = ShowWindow(h, SW_RESTORE);
        let _ = GetWindowRect(h, &mut (*p).before_split);
    }
    win.show();
    tile(h,p);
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
        if (*p).side.is_some() {
            close_sides(p);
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
        actions.extend(["Focus workspace".into(),"Expand all groups".into(),"Sleep eligible members".into()]);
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
                if a!=4{enrich(p,&mut snap);}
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
                open_snapshot(h,p,slot);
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
            a @ (8|9)=>{
                let mut tm=(*p).tab_manager.borrow_mut();
                for t in tm.tabs_mut().iter_mut().filter(|t|!t.is_private&&t.group.is_some()){
                    t.collapsed=a==8&&t.group!=Some(g)&&!t.is_active()
                }
            }
            10=>{
                if let Some(engine)=(*p).webview.clone(){
                    for &id in &ids{
                        if !engine.protects_background_work(id)&&(*p).tab_manager.borrow_mut().suspend_tab(id){engine.suspend_tab_view(id)}
                    }
                }
            }
            n => {
                if let Some(&id) = ids.get(n.wrapping_sub(11)) {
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

unsafe fn pane_urls(p: *mut WindowContext) -> Vec<String> {
    (*p).side
        .into_iter()
        .chain((*p).extras.iter().copied())
        .filter_map(|w| {
            let ctx = context(w).as_ref()?;
            let tabs = ctx.tab_manager.borrow();
            tabs.get_active_tab()
                .filter(|t| !t.is_private && valid_launch_url(&t.url))
                .map(|t| t.url.clone())
        })
        .collect()
}
unsafe fn tile(h: HWND, p: *mut WindowContext) {
    let mut windows = vec![h];
    windows.extend((*p).side);
    windows.extend((*p).extras.iter().copied());
    let n = windows.len();
    if n < 2 {
        return;
    }
    let frame = (*p).tile_area;
    let w = frame.right - frame.left;
    let height = frame.bottom - frame.top;
    let first = (w * (*p).division / 100).clamp(w.min(400), (w - 400).max(w.min(400)));
    let mid = height * (*p).division / 100;
    for (i, window) in windows.into_iter().enumerate() {
        let (x, y, cw, ch) = match (n, i) {
            (2, 0) if (*p).stacked => (0, 0, w, mid),
            (2, 1) if (*p).stacked => (0, mid, w, height - mid),
            (2, 0) | (3, 0) => (0, 0, first, height),
            (2, 1) => (first, 0, w - first, height),
            (3, 2) => (first, height / 2, w - first, height - height / 2),
            _ => {
                let right = i % 2 == 1;
                let lower = i > 1;
                (
                    if right { first } else { 0 },
                    if lower { height / 2 } else { 0 },
                    if right { w - first } else { first },
                    if lower {
                        height - height / 2
                    } else {
                        height / 2
                    },
                )
            }
        };
        if IsZoomed(window).as_bool() {
            let _ = ShowWindow(window, SW_RESTORE);
        }
        let _ = MoveWindow(
            window,
            frame.left + x,
            frame.top + y,
            cw.max(1),
            ch.max(1),
            true,
        );
    }
}
pub(crate) unsafe fn resized(h: HWND, p: *mut WindowContext) {
    if (*p).side.is_none() || IsZoomed(h).as_bool() {
        return;
    }
    let mut r = RECT::default();
    if GetWindowRect(h, &mut r).is_err() {
        return;
    }
    let a = (*p).tile_area;
    if (r.left - a.left).abs() > 8 || (r.top - a.top).abs() > 8 {
        return;
    }
    let (size, span) = if (*p).stacked && (*p).extras.is_empty() {
        (r.bottom - r.top, a.bottom - a.top)
    } else {
        (r.right - r.left, a.right - a.left)
    };
    (*p).division = (size * 100 / span.max(1)).clamp(28, 72);
    tile(h, p);
}
unsafe fn close_sides(p: *mut WindowContext) {
    let children = std::mem::take(&mut (*p).extras);
    for side in children {
        let _ = DestroyWindow(side);
    }
    if let Some(side) = (*p).side {
        let _ = DestroyWindow(side);
    }
}
pub(crate) unsafe fn panes(h: HWND, p: *mut WindowContext) {
    if (*p).private_window {
        return;
    }
    if (*p).parent_pane.is_some() {
        HostWindow::choose(h, "Manage split view from the first window", &[]);
        return;
    }
    let tabs = (*p)
        .tab_manager
        .borrow()
        .tabs()
        .iter()
        .filter(|t| !t.is_private && valid_launch_url(&t.url))
        .map(|t| (menu_text(&t.title), t.url.clone()))
        .collect::<Vec<_>>();
    let mut actions = vec![
        "Side by side".into(),
        "Stack vertically · two panes".into(),
        "Equal widths".into(),
        if (*p).sync_scroll {
            "Unlink scrolling"
        } else {
            "Link scrolling"
        }
        .into(),
        "Close extra panes".into(),
        "Narrow first pane · 35%".into(),"Wide first pane · 65%".into(),"Swap secondary panes".into(),
    ];
    for (title, _) in &tabs {
        actions.push(format!("Add · {title}"));
    }
    let n = HostWindow::picker(
        h,
        "Split view · up to four panes",
        &actions,
        "\u{e8a9}",
        &["\u{e8a9}", "\u{e8a4}", "\u{e7f8}", "\u{e71b}", "\u{e711}"],
        &[5],
    );
    if context(h) != p {
        return;
    }
    match n {
        1 | 2 => {
            (*p).stacked = n == 2;
            tile(h, p);
        }
        3 => {
            (*p).division = 50;
            tile(h, p);
        }
        4 => {
            (*p).sync_scroll = !(*p).sync_scroll;
        }
        5 => close_sides(p),
        6|7=>{(*p).division=if n==6{35}else{65};tile(h,p);}
        8=>{if !(*p).extras.is_empty(){if let Some(side)=(*p).side.replace((&(*p).extras)[0]){(&mut (*p).extras)[0]=side;}tile(h,p);}}
        _ => {
            if let Some((_, url)) = tabs.get(n.wrapping_sub(9)) {
                if !split(h, p, url) {
                    HostWindow::choose(
                        h,
                        "Cannot add pane. Close an existing pane or enlarge the window.",
                        &[],
                    );
                }
            }
        }
    }
}
pub(crate) unsafe fn scroll(h: HWND, delta: i16) {
    let Some(ctx) = context(h).as_ref() else {
        return;
    };
    let main = ctx.parent_pane.unwrap_or(h);
    let Some(root) = context(main).as_ref() else {
        return;
    };
    if !root.sync_scroll || root.private_window {
        return;
    }
    let script = format!("window.scrollBy(0,{})", -i32::from(delta));
    for pane in std::iter::once(main)
        .chain(root.side)
        .chain(root.extras.iter().copied())
        .filter(|w| *w != h)
    {
        if let Some(e) = context(pane).as_ref().and_then(|c| c.webview.as_ref()) {
            let _ = e.execute_script(&script);
        }
    }
}
unsafe fn restore_panes(h: HWND, p: *mut WindowContext, snap: &Snapshot) {
    if (*p).side.is_some() {
        return;
    }
    (*p).stacked = snap.stacked;
    (*p).division = if snap.division == 0 {
        50
    } else {
        snap.division.clamp(28, 72)
    };
    for url in snap.side.iter().chain(&snap.extras).take(3) {
        if !split(h, p, url) {
            break;
        }
    }
}

const TIMELINE: &str = "session-timeline.json";

fn timeline_data() -> Vec<Snapshot> {
    let mut list: Vec<Snapshot> = collection_path(TIMELINE)
        .and_then(|file| std::fs::read(file).ok())
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    list.retain(|s| !s.urls.is_empty() && s.urls.iter().all(|url| valid_launch_url(url)));
    list.truncate(48);
    list
}
pub(crate) fn clear_timeline() {
    let _ = save(TIMELINE, &Vec::<Snapshot>::new());
}

unsafe fn enrich(p: *mut WindowContext, s: &mut Snapshot) {
    s.extras = pane_urls(p).into_iter().skip(1).collect();
    s.stacked = (*p).stacked;
    s.division = (*p).division;
    s.appearance = Some((*p).layout.appearance);
    s.vertical = match (*p).layout.orientation {
        crate::ui::TabOrientation::Horizontal => Some(0),
        crate::ui::TabOrientation::Vertical { collapsed } => Some(if collapsed { 2 } else { 1 }),
    };
    s.profile = Some((*p).profile);
    s.search = Some((*p).default_search_engine.clone());
    s.home = Some((*p).homepage.clone());
    s.rail = Some((*p).library.enabled);
}
pub(crate) unsafe fn periodic(p:*mut WindowContext){
    if (*p).private_window||(*p).parent_pane.is_some()||crate::app::application::ephemeral(){return}
    let mut snap=capture((*p).tab_manager.borrow().tabs(),None,side_url(p));
    if snap.urls.is_empty(){return}
    enrich(p,&mut snap);
    if timeline_data().first().is_some_and(|s|s.urls==snap.urls&&s.selected==snap.selected&&s.groups==snap.groups&&s.extras==snap.extras&&s.side==snap.side){return}
    let _=remember(&snap);
}
unsafe fn remember(snap: &Snapshot) -> bool {
    if snap.urls.is_empty() {
        return false;
    }
    let now = windows::Win32::System::SystemInformation::GetLocalTime();
    let mut list = timeline_data();
    let mut item = snap.clone();
    item.name = format!(
        "{:04}-{:02}-{:02}  {:02}:{:02}",
        now.wYear, now.wMonth, now.wDay, now.wHour, now.wMinute
    );
    list.insert(0, item);
    list.truncate(48);
    save(TIMELINE, &list)
}
unsafe fn open_snapshot(h: HWND, p: *mut WindowContext, s: &Snapshot) {
    if (*p).private_window || s.urls.is_empty() || !s.urls.iter().all(|u| valid_launch_url(u)) {
        return;
    }
    let id = {
        let mut tabs = (*p).tab_manager.borrow_mut();
        let start = tabs.tab_count();
        tabs.append_dormant(&s.urls);
        apply(&mut tabs.tabs_mut()[start..], s)
    };
    let Some(id) = id else { return };
    if let Some(a) = s.appearance {
        (*p).layout.appearance = a;
        let base = if crate::ui::design_system::DesignTokens::current_is_dark() {
            ThemePalette::dark()
        } else {
            ThemePalette::light()
        };
        (*p).apply_theme(h, a.apply(base));
    }
    if let Some(v) = s.vertical {
        (*p).layout.orientation = if v == 0 {
            crate::ui::TabOrientation::Horizontal
        } else {
            crate::ui::TabOrientation::Vertical { collapsed: v == 2 }
        };
        (*p).layout.vertical_offset = 0;
    }
    if let Some(enabled) = s.rail {
        (*p).library.enabled = enabled;
    }
    if let Some(profile) = s.profile {
        (*p).profile = profile;
        let base = ApplicationPaths::resolve()
            .map(|paths| {
                crate::app::config::NexoraConfig::load_or_default(&paths.app_data_dir)
                    .suspension_timeout_minutes
            })
            .unwrap_or(10);
        (*p).suspension_engine.base_timeout_minutes = profile.policy(base).0;
    }
    if let Some(search) = &s.search {
        (*p).default_search_engine = search.clone()
    }
    if let Some(home) = s
        .home
        .as_ref()
        .filter(|u| valid_launch_url(u) || u.as_str() == "nexora://home")
    {
        (*p).homepage = home.clone()
    }
    (*p).relayout(h, false);
    HostWindow::select_tab(h, p, id);
    restore_panes(h, p, s);
}
pub(crate) unsafe fn timeline(h: HWND, p: *mut WindowContext) {
    if (*p).private_window {
        return;
    }
    let mut list = timeline_data();
    let mut rows = vec!["Save current session".into()];
    rows.extend(
        list.iter()
            .map(|s| format!("{}\t{} tabs", s.name, s.urls.len())),
    );
    rows.push(if (*p).timeline_clock.is_some(){"Stop scheduled snapshots"}else{"Save changes every 15 minutes"}.into());
    rows.push("Clear timeline…".into());
    let n = HostWindow::picker(
        h,
        "Session timeline · local time",
        &rows,
        "\u{e81c}",
        &["\u{e74e}"],
        &[1, rows.len() - 1],
    );
    if context(h) != p || n == 0 {
        return;
    }
    if n == 1 {
        let mut snap = capture((*p).tab_manager.borrow().tabs(), None, side_url(p));
        enrich(p, &mut snap);
        if !remember(&snap) {
            HostWindow::choose(h, "No public tabs to save or storage unavailable", &[]);
        }
        return;
    }
    if n+1==rows.len(){
        if (*p).timeline_clock.take().is_none(){
            if crate::app::application::ephemeral(){return}
            (*p).timeline_clock=Some(std::time::Instant::now());periodic(p);
        }
        return
    }
    if n == rows.len() {
        if HostWindow::choose(
            h,
            "Clear all timeline entries?",
            &["Clear".into(), "Cancel".into()],
        ) == 1
        {
            if context(h)==p{(*p).timeline_clock=None;}
            clear_timeline();
        }
        return;
    }
    let i = n - 2;
    let Some(s) = list.get(i) else { return };
    let mut entries = vec![
        "Open session alongside current tabs".into(),
        "Remove this entry".into(),
    ];
    entries.extend(s.urls.iter().map(|u| menu_text(u)));
    let choice = HostWindow::picker(
        h,
        &s.name,
        &entries,
        "\u{e774}",
        &["\u{e777}", "\u{e74d}"],
        &[2],
    );
    if context(h) != p {
        return;
    }
    match choice {
        1 => open_snapshot(h, p, s),
        2 => {
            list.remove(i);
            let _ = save(TIMELINE, &list);
        }
        k => {
            if let Some(url) = s.urls.get(k.wrapping_sub(3)) {
                HostWindow::open_tab_at(h, p, false, url.clone())
            }
        }
    }
}
