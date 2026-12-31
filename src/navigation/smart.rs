use crate::browser::host_window::surface::{fill, rect, text};
use windows::{
    core::w,
    Win32::{Foundation::*, Graphics::Gdi::*, UI::WindowsAndMessaging::*},
};
pub fn answer(q: &str) -> Option<String> {
    let mut it = q.split_whitespace();
    let a = it.next()?.parse::<f64>().ok()?;
    let op = it.next()?.to_lowercase();
    let b = it.next()?;
    let (v, unit) = if let Ok(n) = b.parse::<f64>() {
        (
            match op.as_str() {
                "+" => a + n,
                "-" => a - n,
                "*" => a * n,
                "/" if n != 0. => a / n,
                _ => return None,
            },
            "".into(),
        )
    } else {
        if b != "to" {
            return None;
        }
        let dest = it.next()?.to_lowercase();
        let factor = |s: &str| {
            Some(match s {
                "m" => (0, 1.),
                "km" => (0, 1000.),
                "mi" => (0, 1609.344),
                "ft" => (0, 0.3048),
                "cm" => (0, 0.01),
                "in" => (0, 0.0254),
                "kg" => (1, 1.),
                "lb" => (1, 0.45359237),
                "g" => (1, 0.001),
                "min" => (2, 60.),
                "h" => (2, 3600.),
                "s" => (2, 1.),
                _ => return None,
            })
        };
        let value = match (op.as_str(), dest.as_str()) {
            ("c", "f") => a * 1.8 + 32.,
            ("f", "c") => (a - 32.) / 1.8,
            _ => {
                let (i, x) = factor(&op)?;
                let (j, y) = factor(&dest)?;
                if i != j {
                    return None;
                }
                a * x / y
            }
        };
        (value, dest)
    };
    if it.next().is_some() || !v.is_finite() {
        return None;
    }
    Some(
        format!(
            "{} {}",
            format!("{v:.8}")
                .trim_end_matches('0')
                .trim_end_matches('.'),
            unit
        )
        .trim()
        .into(),
    )
}
pub fn shortcut(input: &str) -> Option<String> {
    let (key, query) = input.strip_prefix('!')?.split_once(' ')?;
    let query = query.trim();
    if query.is_empty() {
        return None;
    }
    let url = match key {
        "yt" => "https://www.youtube.com/results?search_query={q}".to_owned(),
        "w" => "https://en.wikipedia.org/wiki/Special:Search?search={q}".into(),
        "gh" => "https://github.com/search?q={q}".into(),
        "ddg" => "https://duckduckgo.com/?q={q}".into(),
        _ => {
            let paths = crate::app::application::ApplicationPaths::resolve().ok()?;
            let data =
                std::fs::read_to_string(paths.app_data_dir.join("search-shortcuts.json")).ok()?;
            serde_json::from_str::<std::collections::BTreeMap<String, String>>(&data)
                .ok()?
                .remove(key)?
        }
    };
    (url.starts_with("https://") && url.contains("{q}"))
        .then(|| url.replace("{q}", &super::search::SearchEngine::percent_encode(query)))
}
struct List {
    edit: HWND,
    owner: HWND,
    items: Vec<(String, String)>,
    selected: Option<usize>,
}
#[derive(Default)]
pub struct Popup(HWND);
impl Drop for Popup {
    fn drop(&mut self) {
        unsafe {
            if !self.0.is_invalid() {
                let _ = DestroyWindow(self.0);
            }
        }
    }
}
impl Popup {
    pub fn hide(&self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = ShowWindow(self.0, SW_HIDE);
            }
        }
    }
    pub unsafe fn display(
        &mut self,
        edit: HWND,
        items: Vec<(String, String)>,
        selected: Option<usize>,
    ) {
        if items.is_empty() {
            self.hide();
            return;
        }
        let owner = GetAncestor(edit, GA_ROOT);
        if self.0.is_invalid() {
            let name = w!("NxSuggest");
            let _ = RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(proc),
                lpszClassName: name,
                ..Default::default()
            });
            let Ok(win) = CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                name,
                w!("Suggestions"),
                WS_POPUP,
                0,
                0,
                0,
                0,
                owner,
                None,
                None,
                None,
            ) else {
                return;
            };
            self.0 = win;
        }
        let mut r = RECT::default();
        let _ = GetWindowRect(edit, &mut r);
        let height = items.len() as i32 * 42 + 8;
        let old = SetWindowLongPtrW(
            self.0,
            GWLP_USERDATA,
            Box::into_raw(Box::new(List {
                edit,
                owner,
                items,
                selected,
            })) as isize,
        );
        if old != 0 {
            drop(Box::from_raw(old as *mut List))
        }
        let _ = SetWindowPos(
            self.0,
            HWND_TOP,
            r.left - 8,
            r.bottom + 7,
            r.right - r.left + 16,
            height,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
        let _ = InvalidateRect(self.0, None, false);
    }
}
unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let p = GetWindowLongPtrW(h, GWLP_USERDATA) as *mut List;
    if !p.is_null() {
        match m {
            WM_NCDESTROY => {
                SetWindowLongPtrW(h, GWLP_USERDATA, 0);
                drop(Box::from_raw(p));
            }
            WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as _),
            WM_LBUTTONUP => {
                let i = ((l.0 >> 16) - 4) / 42;
                if i >= 0 && (i as usize) < (*p).items.len() {
                    let _ = PostMessageW((*p).edit, WM_APP + 411, WPARAM(i as usize), LPARAM(0));
                }
                return LRESULT(0);
            }
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(h, &mut ps);
                let mut r = RECT::default();
                let _ = GetClientRect(h, &mut r);
                fill(dc, r, 0x191c22, 0);
                for (i, (label, url)) in (*p).items.iter().enumerate() {
                    let y = i as i32 * 42 + 4;
                    if Some(i) == (*p).selected {
                        fill(dc, rect(4, y, r.right - 8, 42), 0x303845, 6)
                    }
                    if !crate::ui::favicon::cached((*p).owner, dc, url, 14, y + 13) {
                        text(dc, rect(12, y, 20, 42), "↗", 0xa9b7ca, 15, 500, DT_CENTER)
                    }
                    text(
                        dc,
                        rect(43, y + 2, r.right - 55, 21),
                        label,
                        0xf6f6fa,
                        14,
                        500,
                        DT_LEFT,
                    );
                    text(
                        dc,
                        rect(43, y + 22, r.right - 55, 17),
                        url,
                        0xabb7c9,
                        12,
                        400,
                        DT_LEFT,
                    );
                }
                let _ = EndPaint(h, &ps);
                return LRESULT(0);
            }
            _ => {}
        }
    }
    DefWindowProcW(h, m, w, l)
}
