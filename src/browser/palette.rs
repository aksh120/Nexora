use super::*;
use windows::core::{w, HSTRING};
use windows::Win32::UI::WindowsAndMessaging::*;
#[derive(Clone)]
enum Action {
    Tool(usize),
    Tab(usize),
    Page(String),
    Recent,
    Workspace,
    Settings,
    New,
}
struct Palette {
    owner: HWND,
    edit: HWND,
    list: HWND,
    tab: usize,
    all: Vec<(String, Action)>,
    shown: Vec<usize>,
}
fn same_area(a: &crate::tabs::Tab, b: &crate::tabs::Tab) -> bool {
    a.is_private == b.is_private && a.group == b.group
}
fn entries(
    tabs: &[crate::tabs::Tab],
    active: &crate::tabs::Tab,
    local: &crate::navigation::local::Local,
) -> Vec<(String, Action)> {
    let mut rows = vec![
        ("Focus address bar     Ctrl+L".into(), Action::Tool(2)),
        ("Task manager     Shift+Esc".into(), Action::Tool(3)),
        ("Media center     Ctrl+Shift+M".into(), Action::Tool(4)),
        ("New tab".into(), Action::New),
    ];
    if !active.is_private {
        rows.extend([
            ("Groups and workspaces".into(), Action::Workspace),
            ("Restore last closed tab".into(),Action::Tool(1)),
            ("Open private window".into(),Action::Tool(6)),
            ("Show tools sidebar".into(),Action::Tool(8)),
            ("Reload page".into(),Action::Tool(11)),
            ("Mute or unmute tab".into(),Action::Tool(12)),
            ("Change tab layout".into(),Action::Tool(14)),
            ("Battery saver and performance profiles".into(),Action::Tool(15)),
            ("Picture in picture".into(),Action::Tool(16)),
            ("Website and engine actions".into(),Action::Tool(17)),
            ("Customize toolbar".into(),Action::Tool(18)),
            ("Downloads".into(),Action::Tool(19)),
            ("Bookmarks".into(),Action::Tool(20)),
            ("History".into(),Action::Tool(21)),
            ("Recently closed tabs and windows".into(), Action::Recent),
            ("Settings".into(), Action::Settings),
        ])
    }
    let mut counts = std::collections::HashMap::new();
    for t in tabs.iter().filter(|t| same_area(t, active)) {
        *counts.entry(&t.url).or_insert(0) += 1;
    }
    for t in tabs.iter().filter(|t| same_area(t, active)) {
        let kind = if counts[&t.url] > 1 {
            "Duplicate"
        } else {
            "Tab"
        };
        rows.push((
            format!("{kind} #{}    {}    {}", t.id, t.title, t.url),
            Action::Tab(t.id),
        ));
    }
    if !active.is_private {
        let mut seen = std::collections::HashSet::new();
        for (url, title, id, rank) in local.entries() {
            if id.is_none() && crate::app::application::valid_launch_url(url) && seen.insert(url) {
                let source = if *rank == 60 { "Bookmark" } else { "History" };
                rows.push((
                    format!("{source}    {title}    {url}"),
                    Action::Page(url.clone()),
                ));
            }
        }
    }
    rows
}
impl Palette {
    unsafe fn update(&mut self) {
        let mut buf = [0u16; 512];
        let n = GetWindowTextW(self.edit, &mut buf);
        let query = String::from_utf16_lossy(&buf[..n as usize]).to_lowercase();
        self.shown.clear();
        SendMessageW(self.list, WM_SETREDRAW, WPARAM(0), LPARAM(0));
        SendMessageW(self.list, LB_RESETCONTENT, WPARAM(0), LPARAM(0));
        for (i, (name, _)) in self.all.iter().enumerate() {
            let lower = name.to_lowercase();
            if query.split_whitespace().all(|q| lower.contains(q)) {
                let text = HSTRING::from(
                    name.chars()
                        .filter(|c| {
                            !c.is_control()
                                && !matches!(*c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
                        })
                        .take(200)
                        .collect::<String>(),
                );
                if SendMessageW(
                    self.list,
                    LB_ADDSTRING,
                    WPARAM(0),
                    LPARAM(text.as_ptr() as isize),
                )
                .0 >= 0
                {
                    self.shown.push(i)
                }
                if self.shown.len() == 60 {
                    break;
                }
            }
        }
        SendMessageW(self.list, LB_SETCURSEL, WPARAM(0), LPARAM(0));
        SendMessageW(self.list, WM_SETREDRAW, WPARAM(1), LPARAM(0));
        let _ = InvalidateRect(self.list, None, true);
    }
}
unsafe fn run(h: HWND) {
    let p = GetWindowLongPtrW(h, GWLP_USERDATA) as *mut Palette;
    if p.is_null() {
        return;
    }
    let owner = (*p).owner;
    let tab = (*p).tab;
    let selected = SendMessageW((*p).list, LB_GETCURSEL, WPARAM(0), LPARAM(0)).0 as usize;
    let Some(action) = (&(*p).shown)
        .get(selected)
        .map(|&i| (&(*p).all)[i].1.clone())
    else {
        return;
    };
    let _ = DestroyWindow(h);
    let ptr = GetWindowLongPtrW(owner, GWLP_USERDATA) as *mut WindowContext;
    if ptr.is_null() {
        return;
    }
    let tabs = (*ptr).tab_manager.borrow();
    let Some(active) = tabs.get_active_tab().filter(|t| t.id == tab) else {
        return;
    };
    let private = active.is_private;
    if let Action::Tab(id) = &action {
        if tabs.get_tab(*id).is_none_or(|t| !same_area(t, active)) {
            return;
        }
    }
    drop(tabs);
    match action {
        Action::Tool(i) => {
            SendMessageW(owner, WM_TOOL_SHORTCUT, WPARAM(i), LPARAM(0));
        }
        Action::New => HostWindow::open_tab_at(owner, ptr, private, (*ptr).homepage.clone()),
        Action::Workspace => HostWindow::workspaces(owner, ptr),
        Action::Recent => HostWindow::recent(owner, ptr),
        Action::Settings => HostWindow::open_tab_at(owner, ptr, false, "nexora://settings".into()),
        Action::Tab(id) => HostWindow::select_tab(owner, ptr, id),
        Action::Page(url) => HostWindow::open_tab_at(owner, ptr, false, url),
    }
}
unsafe extern "system" fn proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let p = GetWindowLongPtrW(h, GWLP_USERDATA) as *mut Palette;
    if !p.is_null() {
        match msg {
            WM_NCDESTROY => {
                SetWindowLongPtrW(h, GWLP_USERDATA, 0);
                drop(Box::from_raw(p));
            }
            WM_COMMAND if w.0 & 65535 == 1 && w.0 >> 16 == 0x300 => {
                (*p).update();
                return LRESULT(0);
            }
            WM_COMMAND if w.0 & 65535 == 2 && w.0 >> 16 == 2 => {
                run(h);
                return LRESULT(0);
            }
            WM_ACTIVATE if w.0 & 65535 == 0 => {
                let _ = PostMessageW(h, WM_CLOSE, WPARAM(0), LPARAM(0));
            }
            _ => {}
        }
    }
    DefWindowProcW(h, msg, w, l)
}
pub(crate) unsafe fn key(root: HWND, key: usize) -> bool {
    let mut name = [0u16; 32];
    let len = GetClassNameW(root, &mut name);
    if String::from_utf16_lossy(&name[..len as usize]) != "NexoraCommands" {
        return false;
    }
    match key {
        13 => run(root),
        27 => {
            let _ = DestroyWindow(root);
        }
        38 | 40 => {
            let Ok(list) = GetDlgItem(root, 2) else {
                return false;
            };
            let n = SendMessageW(list, LB_GETCOUNT, WPARAM(0), LPARAM(0)).0;
            let i = SendMessageW(list, LB_GETCURSEL, WPARAM(0), LPARAM(0)).0;
            if n > 0 {
                SendMessageW(
                    list,
                    LB_SETCURSEL,
                    WPARAM((i + if key == 38 { -1 } else { 1 }).rem_euclid(n) as usize),
                    LPARAM(0),
                );
            }
        }
        _ => return false,
    }
    true
}
pub(crate) unsafe fn open(owner: HWND) -> windows::core::Result<HWND> {
    let ptr = GetWindowLongPtrW(owner, GWLP_USERDATA) as *mut WindowContext;
    let mut local = crate::navigation::local::Local::default();
    local.load(owner);
    let (tab, all) = {
        let tabs = (*ptr).tab_manager.borrow();
        let active = tabs
            .get_active_tab()
            .ok_or_else(windows::core::Error::from_win32)?;
        (active.id, entries(tabs.tabs(), active, &local))
    };
    let class = w!("NexoraCommands");
    let instance: HINSTANCE = GetModuleHandleW(None)?.into();
    let wc = WNDCLASSW {
        lpszClassName: class,
        hInstance: instance,
        lpfnWndProc: Some(proc),
        hCursor: LoadCursorW(None, IDC_ARROW)?,
        hbrBackground: HBRUSH(16 as _),
        ..Default::default()
    };
    RegisterClassW(&wc);
    let mut r = RECT::default();
    GetWindowRect(owner, &mut r)?;
    let width = (r.right - r.left - 36).clamp(350, 740);
    let h = CreateWindowExW(
        WS_EX_TOOLWINDOW,
        class,
        w!("Search tabs and commands    ·    ↑ ↓ to choose    Enter to open    Esc to close"),
        WS_CAPTION | WS_SYSMENU,
        (r.left + r.right - width) / 2,
        r.top + 75,
        width,
        390,
        owner,
        None,
        instance,
        None,
    )?;
    let child = |class: PCWSTR, y, height, id, style: WINDOW_STYLE| {
        let c = CreateWindowExW(
            WS_EX_CLIENTEDGE,
            class,
            w!(""),
            WS_VISIBLE | WS_CHILD | style,
            12,
            y,
            width - 42,
            height,
            h,
            HMENU(id as _),
            instance,
            None,
        )?;
        use windows::Win32::Graphics::Gdi::{GetStockObject, DEFAULT_GUI_FONT};
        SendMessageW(
            c,
            WM_SETFONT,
            WPARAM(GetStockObject(DEFAULT_GUI_FONT).0 as usize),
            LPARAM(0),
        );
        Ok::<_, windows::core::Error>(c)
    };
    let edit = child(w!("EDIT"), 10, 30, 1, WINDOW_STYLE(0x80))?;
    let list = child(w!("LISTBOX"), 50, 290, 2, WS_VSCROLL | WINDOW_STYLE(1))?;
    let state = Box::into_raw(Box::new(Palette {
        owner,
        edit,
        list,
        tab,
        all,
        shown: vec![],
    }));
    SetWindowLongPtrW(h, GWLP_USERDATA, state as isize);
    (*state).update();
    let _ = ShowWindow(h, SW_SHOW);
    let _ = SetFocus(edit);
    Ok(h)
}
#[test]
fn duplicate_boundaries() {
    let mut tm = crate::tabs::TabManager::new();
    for _ in 0..3 {
        tm.create_tab("https://site.test", None);
    }
    tm.get_tab_mut(3).unwrap().group = Some("Work");
    tm.create_private_tab("https://site.test", None);
    let local = crate::navigation::local::Local::default();
    for (id, n) in [(1, 2), (3, 0), (4, 0)] {
        let rows = entries(tm.tabs(), tm.get_tab(id).unwrap(), &local);
        assert_eq!(rows.iter().filter(|r| r.0.contains("Duplicate")).count(), n);
    }
}
