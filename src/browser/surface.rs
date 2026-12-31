//! Shared drawing for the browser menu and tab monitor. Native controls retain keyboard handling.
use super::*;
use windows::Win32::Foundation::COLORREF;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Controls::{DRAWITEMSTRUCT, MEASUREITEMSTRUCT, ODS_SELECTED, ODT_MENU};
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy)]
pub(super) struct Colors {
    pub bg: u32,
    pub card: u32,
    pub text: u32,
    pub muted: u32,
    pub accent: u32,
    pub selected: u32,
    pub line: u32,
}
pub(super) fn colors(dark: bool) -> Colors {
    if dark {
        Colors {
            bg: 0x181c24,
            card: 0x242a36,
            text: 0xf2f5fb,
            muted: 0xabb6ca,
            accent: 0x86b0ff,
            selected: 0x283c60,
            line: 0x303845,
        }
    } else {
        Colors {
            bg: 0xffffff,
            card: 0xf3f6fc,
            text: 0x172238,
            muted: 0x506079,
            accent: 0x224fc2,
            selected: 0xe3edff,
            line: 0xdce2eb,
        }
    }
}
pub(super) fn rgb(c: u32) -> COLORREF {
    COLORREF(c.swap_bytes() >> 8)
}
pub(crate) fn rect(x: i32, y: i32, w: i32, h: i32) -> RECT {
    RECT {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    }
}
pub(crate) unsafe fn fill(dc: HDC, r: RECT, c: u32, radius: i32) {
    let brush = CreateSolidBrush(rgb(c));
    if radius == 0 {
        FillRect(dc, &r, brush);
    } else {
        let old = SelectObject(dc, brush);
        let pen = SelectObject(dc, GetStockObject(NULL_PEN));
        let _ = RoundRect(dc, r.left, r.top, r.right, r.bottom, radius * 2, radius * 2);
        let _ = SelectObject(dc, pen);
        let _ = SelectObject(dc, old);
    }
    let _ = DeleteObject(brush);
}
pub(crate) unsafe fn text(
    dc: HDC,
    mut r: RECT,
    s: &str,
    c: u32,
    size: i32,
    weight: i32,
    align: DRAW_TEXT_FORMAT,
) {
    if s.is_empty() {
        return;
    }
    let font = CreateFontW(
        -size,
        0,
        0,
        0,
        weight.max(400),
        0,
        0,
        0,
        0,
        0,
        0,
        5,
        0,
        if weight == 0 {
            w!("Segoe MDL2 Assets")
        } else {
            w!("Segoe UI")
        },
    );
    let prev = SelectObject(dc, font);
    let mode = SetBkMode(dc, TRANSPARENT);
    let old = SetTextColor(dc, rgb(c));
    let mut wide: Vec<u16> = s.encode_utf16().collect();
    DrawTextW(
        dc,
        &mut wide,
        &mut r,
        if align == DT_WORDBREAK {
            align | DT_EDITCONTROL | DT_END_ELLIPSIS | DT_NOPREFIX
        } else {
            align | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX
        },
    );
    SetTextColor(dc, old);
    SetBkMode(dc, BACKGROUND_MODE(mode as u32));
    let _ = SelectObject(dc, prev);
    let _ = DeleteObject(font);
}
type Item = (usize, &'static str, &'static str, &'static str, bool);
const ITEMS: &[Item] = &[
    (IDM_NEW_TAB, "\u{e710}", "New tab", "Ctrl+T", false),
    (
        IDM_NEW_PRIVATE_TAB,
        "\u{e72e}",
        "New private window",
        "Ctrl+Shift+N",
        false,
    ),
    (
        5027,
        "\u{e721}",
        "Search tabs and commands",
        "Ctrl+K",
        false,
    ),
    (IDM_HISTORY, "\u{e81c}", "History", "Ctrl+H", true),
    (5028, "\u{e896}", "Downloads", "Ctrl+J", false),
    (IDM_BOOKMARKS, "\u{e734}", "Bookmarks", "Ctrl+B", false),
    (5025, "\u{e777}", "Recently closed", "Ctrl+Shift+T", false),
    (5026, "\u{e8f1}", "Groups and workspaces", "", false),
    (5038, "\u{e77b}", "Profiles", "", true),
    (5037, "\u{e83d}", "Nexora Shields and tools", "", true),
    (5036, "\u{e768}", "Media sidebar", "", false),
    (5022, "\u{e768}", "Media center", "Ctrl+Shift+M", true),
    (5020, "\u{e9d9}", "Task manager", "Shift+Esc", false),
    (5021, "\u{e945}", "Performance profile", "", false),
    (5024, "\u{e73d}", "Website permissions", "", true),
    (5023, "\u{e774}", "Website engine", "", false),
    (
        IDM_DIAGNOSTICS,
        "\u{e9ce}",
        "Diagnostics",
        "Ctrl+Shift+D",
        false,
    ),
    (5035, "\u{e81c}", "Session timeline", "", true),
    (5034, "\u{e765}", "Shortcuts and gestures", "", false),
    (5033, "\u{e8a9}", "Split view", "", false),
    (5032, "\u{e8a9}", "Toggle tools sidebar", "", true),
    (5031, "\u{e8a9}", "Tab layout", "", false),
    (5030, "\u{e790}", "Customize browser", "", true),
    (IDM_SETTINGS, "\u{e713}", "Settings", "Ctrl+,", false),
    (IDM_EXIT, "\u{e7e8}", "Close window", "Alt+F4", false),
];
#[derive(Default)]
pub(super) struct Row {
    pub id: usize,
    pub icon: &'static str,
    pub label: String,
    pub hint: String,
    pub line: bool,
    pub checked: bool,
    pub children: Vec<Row>,
}
impl Row {
    pub fn new(id: usize, icon: &'static str, label: &str) -> Self {
        let (label, hint) = label.split_once('\t').unwrap_or((label, ""));
        Self {
            id,
            icon,
            label: label.into(),
            hint: hint.into(),
            ..Default::default()
        }
    }
    pub fn group(mut self) -> Self {
        self.line = true;
        self
    }
}
use std::cell::RefCell;
use std::rc::Rc;
thread_local! {
    // A popup can run a nested message loop. Keep each menu's data live until it closes.
    static ROWS: RefCell<Vec<(Rc<Row>,u32)>> = const {RefCell::new(Vec::new())};
}
fn lookup(key: usize) -> Option<(Rc<Row>, u32)> {
    ROWS.with(|v| v.borrow().get(key.checked_sub(1)?).cloned())
}
unsafe fn build(rows: Vec<Row>, brush: HBRUSH, width: u32) -> Option<HMENU> {
    let menu = CreatePopupMenu().ok()?;
    let info = MENUINFO {
        cbSize: std::mem::size_of::<MENUINFO>() as _,
        fMask: MIM_BACKGROUND,
        hbrBack: brush,
        ..Default::default()
    };
    let _ = SetMenuInfo(menu, &info);
    for mut row in rows {
        let mut item = MENUITEMINFOW {
            cbSize: std::mem::size_of::<MENUITEMINFOW>() as _,
            fMask: MIIM_ID | MIIM_STRING | MIIM_FTYPE | MIIM_DATA | MIIM_STATE,
            fType: MFT_OWNERDRAW,
            wID: row.id as _,
            ..Default::default()
        };
        if !row.children.is_empty() {
            let Some(child) = build(std::mem::take(&mut row.children), brush, 208) else {
                let _ = DestroyMenu(menu);
                return None;
            };
            item.hSubMenu = child;
            item.fMask |= MIIM_SUBMENU;
        } else if row.id == 0 {
            item.fState = MFS_DISABLED;
        }
        if row.checked {
            item.fState |= MFS_CHECKED;
        }
        let title = windows::core::HSTRING::from(row.label.replace('&', "&&"));
        item.dwTypeData = windows::core::PWSTR(title.as_ptr() as _);
        item.dwItemData = ROWS.with(|v| {
            let mut v = v.borrow_mut();
            v.push((Rc::new(row), width));
            v.len()
        });
        if InsertMenuItemW(menu, u32::MAX, true, &item).is_err() {
            if !item.hSubMenu.is_invalid() {
                let _ = DestroyMenu(item.hSubMenu);
            }
            let _ = DestroyMenu(menu);
            return None;
        }
    }
    Some(menu)
}
pub(super) unsafe fn popup(
    hwnd: HWND,
    pt: POINT,
    rows: Vec<Row>,
    width: u32,
    right: bool,
) -> usize {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut WindowContext;
    if ptr.is_null() {
        return 0;
    }
    let brush = CreateSolidBrush(rgb(colors((*ptr).theme.is_dark).bg));
    let base = ROWS.with(|v| v.borrow().len());
    let mut cmd = 0;
    if let Some(menu) = build(rows, brush, width) {
        let align = if right {
            TPM_RIGHTALIGN.0
        } else {
            TPM_LEFTALIGN.0
        };
        cmd = TrackPopupMenuEx(
            menu,
            align | TPM_TOPALIGN.0 | TPM_RETURNCMD.0 | TPM_NONOTIFY.0,
            pt.x,
            pt.y,
            hwnd,
            None,
        )
        .0 as usize;
        let _ = DestroyMenu(menu);
    }
    ROWS.with(|v| v.borrow_mut().truncate(base));
    let _ = DeleteObject(brush);
    cmd
}
pub(super) unsafe fn menu(hwnd: HWND, x: i32, y: i32, private: bool, ready:bool) -> usize {
    let mut rows:Vec<Row> = ITEMS
        .iter()
        .filter_map(|&(id, icon, label, hint, line)| {
            if private && matches!(id, 5038 | 5037 | 5036 | 5035 | 5033 | 5025 | 5026 | 5022 | 5023 | IDM_HISTORY | IDM_BOOKMARKS) {
                return None;
            }
            Some(Row {
                line,
                hint: hint.into(),
                ..Row::new(id, icon, label)
            })
        })
        .collect();
    if ready && !private {rows.insert(0,Row::new(5059,"\u{e72c}","Relaunch to update"));}
    popup(hwnd, POINT { x, y: y + 4 }, rows, 312, true)
}
fn height(row: &Row, width: u32) -> i32 {
    if row.id != 0 {
        34
    } else {
        16 + 19 * ((row.label.chars().count() as i32 * 9) / (width as i32 - 76) + 1).clamp(1, 6)
    }
}
pub(super) unsafe fn measure(l: LPARAM) -> bool {
    let Some(m) = (l.0 as *mut MEASUREITEMSTRUCT).as_mut() else {
        return false;
    };
    if m.CtlType != ODT_MENU {
        return false;
    }
    let Some((row, width)) = lookup(m.itemData) else {
        return false;
    };
    m.itemWidth = width;
    m.itemHeight = height(&row, width) as u32 + if row.line { 9 } else { 0 };
    true
}
pub(super) unsafe fn draw(l: LPARAM, dark: bool) -> bool {
    let Some(d) = (l.0 as *const DRAWITEMSTRUCT).as_ref() else {
        return false;
    };
    if d.CtlType != ODT_MENU {
        return false;
    }
    let Some((row, width)) = lookup(d.itemData) else {
        return false;
    };
    let dc = d.hDC;
    let c = colors(dark);
    let r = d.rcItem;
    fill(dc, r, c.bg, 0);
    let x = r.left;
    let w = r.right - x;
    let h = height(&row, width);
    let y = r.bottom - h;
    if row.line {
        fill(dc, rect(x + 12, y - 5, w - 24, 1), c.line, 0)
    }
    let heading = row.id == 0;
    let hot = !heading && d.itemState.0 & ODS_SELECTED.0 != 0;
    if hot {
        fill(dc, rect(x + 5, y + 1, w - 10, h - 2), c.selected, 7)
    }
    let accent = hot || row.checked || heading;
    if hot || row.checked { fill(dc,rect(x+5,y+9,3,h-18),c.accent,1); }
    text(
        dc,
        rect(x + 10, y, 28, h),
        row.icon,
        if accent { c.accent } else { c.muted },
        15,
        0,
        DT_CENTER,
    );
    let reserve = if row.checked {
        45
    } else if row.hint.is_empty() {
        20
    } else {
        (row.hint.chars().count() as i32 * 7 + 28).clamp(85, 155)
    };
    let wrapped = heading && h > 35;
    text(
        dc,
        rect(
            x + 45,
            y + if wrapped { 8 } else { 0 },
            w - 45 - reserve,
            h - if wrapped { 12 } else { 0 },
        ),
        &row.label,
        if heading { c.accent } else { c.text },
        14,
        if heading || row.checked { 600 } else { 400 },
        if wrapped { DT_WORDBREAK } else { DT_LEFT },
    );
    if row.checked {
        text(
            dc,
            rect(r.right - 45, y, 28, h),
            "\u{e73e}",
            c.accent,
            14,
            0,
            DT_CENTER,
        )
    } else {
        text(
            dc,
            rect(r.right - reserve + 5, y, reserve - 22, h),
            &row.hint,
            c.muted,
            12,
            400,
            DT_RIGHT,
        )
    }
    true
}
#[cfg(test)]
pub(crate) unsafe fn preview(hwnd: HWND) {
    unsafe extern "system" fn dismiss(hwnd: HWND, _: u32, id: usize, _: u32) {
        let _ = KillTimer(hwnd, id);
        let _ = EndMenu();
    }
    let timer = SetTimer(hwnd, 4912, 5500, Some(dismiss));
    assert_ne!(timer, 0);
    if std::env::var_os("NEXORA_REVIEW_WORKSPACES").is_some() {
        HostWindow::workspaces(
            hwnd,
            GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut WindowContext,
        );
    } else {
        let _ = menu(hwnd, 700, 120, false, true);
    }
    let _ = KillTimer(hwnd, timer);
}

#[test]
fn nested_menu_preserves_commands_and_checks() {
    unsafe {
        let mut parent = Row::new(12, "", "Camera");
        parent.children = vec![
            Row::new(12, "", "Allow"),
            Row {
                checked: true,
                ..Row::new(13, "", "Ask")
            },
            Row::new(14, "", "Block"),
        ];
        let brush = CreateSolidBrush(rgb(colors(true).bg));
        let root = build(vec![parent], brush, 304).unwrap();
        let child = GetSubMenu(root, 0);
        assert_eq!(GetMenuItemCount(child), 3);
        for i in 0..3 {
            let mut info = MENUITEMINFOW {
                cbSize: std::mem::size_of::<MENUITEMINFOW>() as _,
                fMask: MIIM_ID | MIIM_DATA | MIIM_STATE | MIIM_FTYPE,
                ..Default::default()
            };
            GetMenuItemInfoW(child, i, true, &mut info).unwrap();
            assert_eq!(info.wID, i + 12);
            assert_eq!(info.fState.contains(MFS_CHECKED), i == 1);
            assert!(info.fType.contains(MFT_OWNERDRAW));
            assert_eq!(lookup(info.dwItemData).unwrap().0.checked, i == 1);
        }
        DestroyMenu(root).unwrap();
        ROWS.with(|v| v.borrow_mut().clear());
        let _ = DeleteObject(brush);
    }
}

pub(super) unsafe fn restore_card(
    dc: HDC,
    area: RECT,
    tab: &crate::tabs::tab::Tab,
    pending: bool,
    dark: bool,
) {
    let c = colors(dark);
    let width = (area.right - area.left - 40).min(500);
    if width < 100 || area.bottom - area.top < 140 {
        return;
    }
    let x = (area.left + area.right - width) / 2;
    let y = (area.top + area.bottom) / 2 - 57;
    let label = if pending {
        "Restoring tab…"
    } else {
        "Page unavailable. Press Ctrl+R to retry."
    };
    text(
        dc,
        rect(x, y, width, 24),
        label,
        c.accent,
        14,
        600,
        DT_CENTER,
    );
    if tab.is_private {
        return;
    }
    text(
        dc,
        rect(x, y + 28, width, 32),
        &tab.title,
        c.text,
        20,
        600,
        DT_CENTER,
    );
    if let Some(excerpt) = tab.preview_excerpt.as_deref().filter(|_| pending) {
        text(
            dc,
            rect(x, y + 70, width, 48),
            excerpt,
            c.muted,
            14,
            400,
            DT_WORDBREAK,
        );
    } else if tab.scroll_position.1 > 0 && pending {
        text(
            dc,
            rect(x, y + 70, width, 22),
            &format!("Saved position · {} px", tab.scroll_position.1),
            c.muted,
            13,
            400,
            DT_CENTER,
        );
    }
}
