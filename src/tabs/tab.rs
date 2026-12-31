use std::time::Instant;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabState {
    Active,
    Inactive,
    Suspended,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EngineKind {
    WebView2,
    Ultralight,
    Servo,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryEntry {
    pub url: String,
    pub engine: EngineKind,
    pub scroll_x: i32,
    pub scroll_y: i32,
}

#[derive(Debug, Clone)]
pub struct Tab {
    pub id: usize,
    pub island: Option<usize>,
    pub island_folded:bool,
    pub alias: Option<String>,
    pub locked: bool,
    pub title: String,
    pub url: String,
    pub state: TabState,
    pub is_playing_audio: bool,
    pub is_muted: bool,
    pub is_pinned: bool,
    pub is_private: bool,
    pub is_loading: bool,
    pub private_zoom: std::collections::HashMap<String,f64>,
    pub pending_history: Option<usize>,
    pub last_visit: Option<String>,
    pub zoom_factor: f64,
    pub has_active_pip: bool,
    pub media_active: bool,
    pub edited_form: bool,
    pub recent_returns: u8,
    pub profile_origin:Option<(String,(u16,bool,bool),f64,bool)>,
    pub profile_awake:bool,
    pub preserve_background_work: bool,
    pub collapsed: bool,
    pub group: Option<&'static str>,
    pub blocked_count:u32,
    pub blocked_hosts: Vec<String>,
    pub failed_loads:u8,
    pub block_counts:[u32;2],
    pub page_issue: Option<&'static str>,
    pub page_metrics: Option<(u64,u64,u64)>,
    pub playback: Option<(u64,u64,u64)>,
    pub suspension_reason: Option<&'static str>,
    pub preview_excerpt: Option<String>,
    pub thumbnail_data: Option<Vec<u8>>,
    pub favicon_url: Option<String>,
    pub scroll_position: (i32, i32),
    pub pending_restore_scroll: Option<(i32, i32)>,
    pub created_at: Instant,
    pub last_accessed: Instant,
    pub history: Vec<String>,
    pub history_entries: Vec<HistoryEntry>,
    pub history_index: usize,
}

impl Tab {
    pub fn new(id: usize, url: &str, title: Option<&str>) -> Self {
        let now = Instant::now();
        let display_title = title.unwrap_or(if url.is_empty() || url == "about:blank" {
            "New Tab"
        } else {
            url
        });

        let (initial_history, initial_entries) = if !url.is_empty() && url != "about:blank" {
            (
                vec![url.to_string()],
                vec![HistoryEntry {
                    url: url.to_string(),
                    engine: EngineKind::WebView2,
                    scroll_x: 0,
                    scroll_y: 0,
                }],
            )
        } else {
            (Vec::new(), Vec::new())
        };

        Self {
            id,
            island:None, island_folded:false,
            alias:None, locked:false,
            title: display_title.to_string(),
            url: url.to_string(),
            state: TabState::Active,
            is_playing_audio: false,
            is_muted: false,
            is_pinned: false,
            is_private: false,
            is_loading: false,
            private_zoom: Default::default(),
            pending_history: None,
            last_visit: None,
            zoom_factor: 1.0,
            has_active_pip: false,
            media_active: false,
            edited_form: false,
            recent_returns: 0,
            profile_origin:None,profile_awake:false,
            preserve_background_work: false,
            collapsed:false,
            group: None,
            failed_loads:0,block_counts:[0;2],blocked_count:0,blocked_hosts:Vec::new(),page_issue: None,
            page_metrics: None,
            playback: None,
            suspension_reason: None,
            preview_excerpt: None,
            thumbnail_data: None,
            favicon_url: None,
            scroll_position: (0, 0),
            pending_restore_scroll: None,
            created_at: now,
            last_accessed: now,
            history: initial_history,
            history_entries: initial_entries,
            history_index: 0,
        }
    }

    pub fn update_scroll(&mut self, sx: i32, sy: i32) {
        self.scroll_position = (sx, sy);
        if let Some(entry) = self.history_entries.get_mut(self.history_index) {
            entry.scroll_x = sx;
            entry.scroll_y = sy;
        }
    }

    pub fn push_history(&mut self, new_url: &str) {
        let current_engine = self
            .history_entries
            .get(self.history_index)
            .map(|e| e.engine)
            .unwrap_or(EngineKind::WebView2);
        self.push_history_for(new_url, current_engine);
    }

    /// Prepare traversal without replacing the displayed URL or committing a cursor.
    pub fn request_traversal(&mut self, forward: bool) -> Option<String> {
        let current = self.pending_history.unwrap_or(self.history_index);
        let next = if forward { current.checked_add(1)? } else { current.checked_sub(1)? };
        let url = self.history.get(next)?.clone();
        self.pending_history = Some(next);
        self.pending_restore_scroll = self.history_entries.get(next)
            .map(|entry|(entry.scroll_x,entry.scroll_y)).filter(|&pos|pos!=(0,0));
        Some(url)
    }

    pub fn record_visit(&mut self, url: &str) {
        if self.is_private || self.last_visit.as_deref()==Some(url) {return;}
        self.last_visit=Some(url.to_string());
        if url.starts_with("http://") || url.starts_with("https://") {
            crate::storage::db::enqueue_history_visit(url,&self.title);
        }
    }

    pub fn push_history_for(&mut self, new_url: &str, engine: EngineKind) {
        if new_url.is_empty() || new_url == "about:blank" {
            return;
        }
        if let Some(target) = self.pending_history {
            let step = if self.history_index > target { self.history_index.saturating_sub(1) } else { self.history_index+1 };
            let confirmed = [target,step].into_iter().find(|&i|self.history.get(i).is_some_and(|u|u==new_url));
            if let Some(index) = confirmed {
                if let Some(cur) = self.history_entries.get_mut(self.history_index) {
                    (cur.scroll_x,cur.scroll_y) = self.scroll_position;
                }
                self.history_index=index;
                if index==target { self.pending_history=None; }
                return;
            }
            if self.history.get(self.history_index).is_none_or(|u|u!=new_url) { self.pending_history=None; }
        }
        if !self.history.is_empty() && self.history_index < self.history.len() {
            if self.history[self.history_index] == new_url {
                if let Some(entry) = self.history_entries.get_mut(self.history_index) {
                    entry.engine = engine;
                }
                return;
            }
            // Save scroll offset on the entry we are leaving before truncating forward stack
            if let Some(cur) = self.history_entries.get_mut(self.history_index) {
                cur.scroll_x = self.scroll_position.0;
                cur.scroll_y = self.scroll_position.1;
            }
            self.history.truncate(self.history_index + 1);
            if self.history_entries.len() > self.history_index + 1 {
                self.history_entries.truncate(self.history_index + 1);
            }
        }
        self.history.push(new_url.to_string());
        self.history_entries.push(HistoryEntry {
            url: new_url.to_string(),
            engine,
            scroll_x: 0,
            scroll_y: 0,
        });
        self.history_index = self.history.len().saturating_sub(1);
        self.scroll_position = (0, 0);
    }

    pub fn current_engine(&self) -> Option<EngineKind> {
        self.history_entries.get(self.history_index).map(|e| e.engine)
    }

    pub fn can_go_back(&self) -> bool {
        self.history_index > 0 && !self.history.is_empty()
    }

    pub fn can_go_forward(&self) -> bool {
        !self.history.is_empty() && self.history_index + 1 < self.history.len()
    }

    pub fn go_back(&mut self) -> Option<String> {
        self.go_back_with_engine().map(|(entry, _)| entry.url)
    }

    pub fn go_forward(&mut self) -> Option<String> {
        self.go_forward_with_engine().map(|(entry, _)| entry.url)
    }

    pub fn go_back_with_engine(&mut self) -> Option<(HistoryEntry, EngineKind)> {
        if !self.can_go_back() {
            return None;
        }
        let departing_engine = self
            .history_entries
            .get(self.history_index)
            .map(|e| e.engine)
            .unwrap_or(EngineKind::WebView2);
        if let Some(cur) = self.history_entries.get_mut(self.history_index) {
            cur.scroll_x = self.scroll_position.0;
            cur.scroll_y = self.scroll_position.1;
        }
        self.history_index -= 1;
        let url = self.history[self.history_index].clone();
        self.url = url.clone();
        let entry = self.history_entries.get(self.history_index).cloned().unwrap_or(HistoryEntry {
            url,
            engine: departing_engine,
            scroll_x: 0,
            scroll_y: 0,
        });
        self.scroll_position = (entry.scroll_x, entry.scroll_y);
        self.pending_restore_scroll = if entry.scroll_x != 0 || entry.scroll_y != 0 {
            Some((entry.scroll_x, entry.scroll_y))
        } else {
            None
        };
        Some((entry, departing_engine))
    }

    pub fn go_forward_with_engine(&mut self) -> Option<(HistoryEntry, EngineKind)> {
        if !self.can_go_forward() {
            return None;
        }
        let departing_engine = self
            .history_entries
            .get(self.history_index)
            .map(|e| e.engine)
            .unwrap_or(EngineKind::WebView2);
        if let Some(cur) = self.history_entries.get_mut(self.history_index) {
            cur.scroll_x = self.scroll_position.0;
            cur.scroll_y = self.scroll_position.1;
        }
        self.history_index += 1;
        let url = self.history[self.history_index].clone();
        self.url = url.clone();
        let entry = self.history_entries.get(self.history_index).cloned().unwrap_or(HistoryEntry {
            url,
            engine: departing_engine,
            scroll_x: 0,
            scroll_y: 0,
        });
        self.scroll_position = (entry.scroll_x, entry.scroll_y);
        self.pending_restore_scroll = if entry.scroll_x != 0 || entry.scroll_y != 0 {
            Some((entry.scroll_x, entry.scroll_y))
        } else {
            None
        };
        Some((entry, departing_engine))
    }

    pub fn hidden_in_strip(&self)->bool { (self.collapsed || self.island_folded && self.island!=Some(self.id)) && !self.is_active() && !self.is_pinned }
    pub fn strip_title(&self) -> String {
        let title=self.alias.as_ref().unwrap_or(&self.title);
        let title=if self.island==Some(self.id){format!("{} {}",if self.island_folded{"▸"}else{"▾"},title)}else{title.clone()};
        let lock=if self.locked{"🔒 "}else{""};
        match self.group { Some(group) => format!("{lock}[{group}] {title}"), None => format!("{lock}{title}") }
    }

    pub fn is_active(&self) -> bool {
        self.state == TabState::Active
    }

    pub fn is_suspended(&self) -> bool {
        self.state == TabState::Suspended
    }

    pub fn can_be_suspended(&self) -> bool {
        !self.is_active() && !self.is_playing_audio && !self.is_loading && !self.is_pinned
            && !self.edited_form && !self.has_active_pip && !self.media_active && !self.preserve_background_work && !self.profile_awake
    }

    pub fn toggle_mute(&mut self) -> bool {
        self.is_muted = !self.is_muted;
        self.is_muted
    }

    pub fn set_muted(&mut self, muted: bool) {
        self.is_muted = muted;
    }

    pub fn set_pinned(&mut self, pinned: bool) {
        self.is_pinned = pinned;
    }

    pub fn set_zoom(&mut self, zoom: f64) {
        self.zoom_factor = zoom.clamp(0.25, 5.0);
    }

    pub fn set_active_pip(&mut self, active: bool) {
        self.has_active_pip = active;
    }

    pub fn set_thumbnail(&mut self, data: Option<Vec<u8>>) {
        self.thumbnail_data = data;
    }

    pub fn suspend(&mut self) -> bool {
        if self.can_be_suspended() {
            self.state = TabState::Suspended;
            self.suspension_reason = Some("Manual suspension");
            true
        } else {
            false
        }
    }

    pub fn restore(&mut self) {
        if self.is_suspended() {
            self.state = TabState::Inactive;
            self.suspension_reason = None;
            self.last_accessed = Instant::now();
        }
    }

    pub fn idle_grace_secs(&self) -> u64 {
        30 + u64::from(self.recent_returns) * 30
    }

    pub fn touch(&mut self) {
        self.last_accessed = Instant::now();
    }
}


pub const RENDERER_STOPPED: &str = "Renderer unavailable · Reload to recreate tab";

#[test]
fn traversal_waits_for_commit() {
    let mut tab=Tab::new(1,"https://a.test",None);
    tab.push_history("https://a.test");
    tab.push_history("https://b.test");
    tab.url="https://b.test".into();
    assert_eq!(tab.request_traversal(false).as_deref(),Some("https://a.test"));
    assert_eq!(tab.url,"https://b.test");
    assert!(!tab.can_go_forward());
    tab.push_history("https://a.test");
    assert!(tab.can_go_forward());
}
