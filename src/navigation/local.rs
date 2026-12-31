use crate::browser::host_window::WindowContext;
use std::sync::atomic::{AtomicUsize, Ordering};
use windows::Win32::{Foundation::HWND, UI::WindowsAndMessaging::*};
static REV: AtomicUsize = AtomicUsize::new(1);
pub fn invalidate() {
    REV.fetch_add(1, Ordering::Relaxed);
}
#[derive(Default)]
pub struct Local {
    popup: super::smart::Popup,
    revision: usize,
    owner: Option<usize>,
    rows: Vec<(String, String, Option<usize>, i32)>,
    matches: Vec<(String, Option<usize>)>,
    index: Option<usize>,
    prefix: usize,
    pub composing: bool,
}
impl Local {
    pub(crate) fn entries(&self) -> &[(String, String, Option<usize>, i32)] {
        &self.rows
    }
    pub unsafe fn ensure_current(&mut self, edit: HWND) {
        let p = GetWindowLongPtrW(GetAncestor(edit, GA_ROOT), GWLP_USERDATA) as *mut WindowContext;
        let id = if p.is_null() {
            None
        } else {
            (*p).tab_manager
                .try_borrow()
                .ok()
                .and_then(|tabs| tabs.active_tab_id())
        };
        if id.is_none() || id != self.owner || self.revision != REV.load(Ordering::Relaxed) {
            self.load(edit);
        }
    }
    pub unsafe fn load(&mut self, edit: HWND) {
        *self = Self::default();
        let p = GetWindowLongPtrW(GetAncestor(edit, GA_ROOT), GWLP_USERDATA) as *mut WindowContext;
        if p.is_null() {
            return;
        }
        let Ok(tabs) = (*p).tab_manager.try_borrow() else {
            return;
        };
        let Some(active) = tabs.get_active_tab() else {
            return;
        };
        self.owner = Some(active.id);
        self.revision = REV.load(Ordering::Relaxed);
        for t in tabs
            .tabs()
            .iter()
            .filter(|t| t.is_private == active.is_private && t.group == active.group)
        {
            self.rows
                .push((t.url.clone(), t.title.clone(), Some(t.id), 80));
        }
        if active.is_private {
            return;
        }
        if let Ok(db) = crate::storage::db::shared_db() {
            for b in crate::storage::BookmarkManager::new(db.clone())
                .get_all()
                .unwrap_or_default()
                .into_iter()
                .filter(|b| !b.is_folder)
            {
                self.rows.push((b.url, b.title, None, 60));
            }
            for h in crate::storage::HistoryManager::new(db)
                .get_recent(500)
                .unwrap_or_default()
            {
                self.rows
                    .push((h.url, h.title, None, h.visit_count.clamp(0, 40)));
            }
        }
    }
    pub fn search(&mut self, text: &str) -> Option<String> {
        self.index = None;
        self.matches.clear();
        let tabs = text.starts_with('%');
        let q = text.trim_start_matches('%').trim().to_lowercase();
        if q.is_empty() {
            return None;
        }
        let mut results = vec![];
        for (url, title, id, rank) in &self.rows {
            if tabs && id.is_none() {
                continue;
            }
            let short = url
                .strip_prefix("https://")
                .or_else(|| url.strip_prefix("http://"));
            if short.is_none() && id.is_none() {
                continue;
            }
            let prefix = [
                Some(url.as_str()),
                short,
                short.and_then(|s| s.strip_prefix("www.")),
            ]
            .into_iter()
            .flatten()
            .any(|s| s.to_lowercase().starts_with(&q));
            let score = if prefix {
                200
            } else if title.to_lowercase().contains(&q) {
                100
            } else if url.to_lowercase().contains(&q) {
                50
            } else {
                continue;
            };
            results.push((score + rank, url.clone(), *id));
        }
        results.sort_by_key(|r| std::cmp::Reverse(r.0));
        let mut seen = std::collections::HashSet::new();
        self.matches = results
            .into_iter()
            .filter(|r| tabs || seen.insert(r.1.clone()))
            .take(12)
            .map(|r| (r.1, r.2))
            .collect();
        let (url, _) = self.matches.first()?;
        self.prefix = text.encode_utf16().count();
        if tabs {
            self.index = Some(0);
            return Some(format!("{text} → {url}"));
        }
        // Keep the scheme for HTTP so accepting a suggestion never silently changes protocol.
        if !text.is_ascii() {
            return None;
        }
        let shown = if url.starts_with("https://") && !url.to_ascii_lowercase().starts_with(&q) {
            &url[8..]
        } else {
            url
        };
        if !shown
            .to_ascii_lowercase()
            .starts_with(&text.to_ascii_lowercase())
        {
            return None;
        }
        self.index = Some(0);
        Some(shown.to_owned())
    }
    pub fn cycle(&mut self, up: bool) -> Option<String> {
        let n = self.matches.len();
        if n == 0 {
            return None;
        }
        let i = self
            .index
            .map(|i| if up { (i + n - 1) % n } else { (i + 1) % n })
            .unwrap_or(if up { n - 1 } else { 0 });
        self.index = Some(i);
        self.prefix = 0;
        Some(self.matches[i].0.clone())
    }
    pub fn selected(&self) -> Option<&(String, Option<usize>)> {
        self.matches.get(self.index?)
    }
    pub fn pick(&mut self, i: usize) -> bool {
        if i >= self.matches.len() {
            return false;
        }
        self.index = Some(i);
        true
    }
    pub unsafe fn preview(&mut self, h: HWND, q: &str, pasted: bool) {
        if let Some(ans) = super::smart::answer(q) {
            self.matches.insert(0, (q.to_owned(), None));
            self.index = None;
            self.popup
                .display(h, vec![(format!("= {ans}"), q.into())], None);
            return;
        }
        if pasted && crate::app::application::valid_launch_url(q) {
            self.matches.insert(0, (q.into(), None));
            self.index = None;
        }
        let mut rows: Vec<_> = self
            .matches
            .iter()
            .take(6)
            .enumerate()
            .map(|(i, (url, id))| {
                let row = self.rows.iter().find(|r| r.0 == *url && r.2 == *id);
                let kind = if pasted && i == 0 {
                    "Pasted address"
                } else if id.is_some() {
                    "Switch to tab"
                } else if row.is_some_and(|r| r.3 == 60) {
                    "Bookmark"
                } else {
                    "History"
                };
                (
                    format!("{kind}   {}", row.map(|r| r.1.as_str()).unwrap_or("")),
                    url.clone(),
                )
            })
            .collect();
        if !q.starts_with('%') && !pasted && !q.trim().is_empty() && rows.len() < 6 {
            rows.push(("Search the web".into(), q.to_string()));
            self.matches.push((q.into(), None));
        }
        self.matches.truncate(rows.len());
        self.popup.display(h, rows, self.index);
    }
    pub fn dismiss(&mut self) {
        self.popup.hide();
        self.matches.clear();
        self.index = None;
    }
    pub unsafe fn show(&self, h: HWND, s: &str) {
        let w: Vec<_> = s.encode_utf16().chain([0]).collect();
        let _ = SetWindowTextW(h, windows::core::PCWSTR(w.as_ptr()));
        SendMessageW(
            h,
            0xb1,
            windows::Win32::Foundation::WPARAM(self.prefix),
            windows::Win32::Foundation::LPARAM(-1),
        );
    }
}
#[test]
fn local_ranking() {
    let mut s = Local::default();
    s.rows = vec![
        ("https://example.org".into(), "Library".into(), None, 20),
        ("https://example.com".into(), "Library".into(), Some(5), 80),
    ];
    assert_eq!(s.search("exa").as_deref(), Some("example.com"));
    assert_eq!(s.cycle(false).as_deref(), Some("https://example.org"));
    assert_eq!(
        s.search("%lib").as_deref(),
        Some("%lib → https://example.com")
    );
    s.dismiss();
    assert!(s.selected().is_none());
    assert_eq!(s.search("世界"), None);
}
