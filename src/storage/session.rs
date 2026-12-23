use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::core::error::Result;
use crate::storage::db::{SqliteConnection, SqliteValue};
use crate::tabs::Tab;

#[derive(Debug, Clone, PartialEq)]
pub struct SavedTab {
    pub id: usize,
    pub position: i32,
    pub url: String,
    pub title: String,
    pub is_active: bool,
    pub is_suspended: bool,
    pub is_pinned: bool,
    pub zoom_factor: f64,
}

#[derive(Debug, Clone, Default)]
pub struct SavedSession {
    pub tabs: Vec<SavedTab>,
    pub active_tab_id: Option<usize>,
}

pub struct SessionManager {
    db: Arc<SqliteConnection>,
}

impl SessionManager {
    pub fn new(db: Arc<SqliteConnection>) -> Self {
        Self { db }
    }

    pub fn save_session(&self, tabs: &[Tab], active_tab_id: Option<usize>) -> Result<()> {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64;

        let mut rows = Vec::new();
        let public_tabs = tabs.iter().filter(|tab| !tab.is_private);
        let active_tab_id = active_tab_id.filter(|id| public_tabs.clone().any(|tab| tab.id == *id))
            .or_else(|| public_tabs.clone().next().map(|tab| tab.id));
        for (pos, tab) in public_tabs.enumerate() {
            let is_active = if Some(tab.id) == active_tab_id { 1 } else { 0 };
            let is_suspended = if tab.is_suspended() { 1 } else { 0 };
            let is_pinned = if tab.is_pinned { 1 } else { 0 };
            let zoom = tab.zoom_factor;

            rows.push(vec![
                    SqliteValue::Integer(tab.id as i64),
                    SqliteValue::Integer(pos as i64),
                    SqliteValue::Text(tab.url.clone()),
                    SqliteValue::Text(tab.title.clone()),
                    SqliteValue::Integer(is_active),
                    SqliteValue::Integer(is_suspended),
                    SqliteValue::Integer(is_pinned),
                    SqliteValue::Real(zoom),
                    SqliteValue::Integer(now),
            ]);
        }
        self.db.replace_rows("DELETE FROM session_tabs", "INSERT INTO session_tabs (id, position, url, title, is_active, is_suspended, is_pinned, zoom_factor, created_at) \
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?);", &rows)?;
        log::info!("Saved session with {} tabs", tabs.len());
        Ok(())
    }

    pub fn load_session(&self) -> Result<SavedSession> {
        let sql = "SELECT id, position, url, title, is_active, is_suspended, is_pinned, zoom_factor \
                   FROM session_tabs ORDER BY position ASC;";

        let mut active_id = None;

        let tabs = self.db.query(sql, &[], |row| {
            let id = row.get_i64(0) as usize;
            let is_active = row.get_i32(4) != 0;
            if is_active {
                active_id = Some(id);
            }

            Ok(SavedTab {
                id,
                position: row.get_i32(1),
                url: row.get_text(2),
                title: row.get_text(3),
                is_active,
                is_suspended: row.get_i32(5) != 0,
                is_pinned: row.get_i32(6) != 0,
                zoom_factor: {
                    let z = row.get_f64(7);
                    if z > 0.1 { z } else { 1.0 }
                },
            })
        })?;

        Ok(SavedSession {
            tabs,
            active_tab_id: active_id,
        })
    }

    pub fn clear_session(&self) -> Result<()> {
        self.db.execute("DELETE FROM session_tabs;")?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_session_replacement_preserves_prior_session_and_allows_retry() {
        let db = Arc::new(SqliteConnection::open_in_memory().unwrap());
        db.migrate().unwrap();
        let sm = SessionManager::new(db.clone());
        let saved = Tab::new(1, "https://saved.example", None);
        sm.save_session(&[saved.clone()], Some(1)).unwrap();
        db.execute("CREATE TRIGGER fail_second BEFORE INSERT ON session_tabs WHEN NEW.id=2 BEGIN SELECT RAISE(ABORT,'fixture'); END;").unwrap();
        let next = Tab::new(2,"https://next.example",None);
        assert!(sm.save_session(&[saved, next.clone()],Some(2)).is_err());
        assert_eq!(sm.load_session().unwrap().active_tab_id, Some(1));
        db.execute("DROP TRIGGER fail_second").unwrap();
        sm.save_session(&[next],Some(2)).unwrap();
        assert_eq!(sm.load_session().unwrap().active_tab_id, Some(2));
    }

    #[test]
    fn test_session_save_and_load() {
        let db = Arc::new(SqliteConnection::open_in_memory().unwrap());
        db.migrate().unwrap();

        let sm = SessionManager::new(db);

        let tab1 = Tab::new(1, "https://google.com", Some("Google"));
        let mut tab2 = Tab::new(2, "https://youtube.com", Some("YouTube"));
        tab2.state = crate::tabs::TabState::Inactive;
        assert!(tab2.suspend(), "Inactive tab should suspend");

        let mut private = Tab::new(3, "https://private.example", None);
        private.is_private = true;
        let tabs = vec![tab1.clone(), private, tab2.clone()];
        sm.save_session(&tabs, Some(3)).unwrap();

        let loaded = sm.load_session().unwrap();
        assert_eq!(loaded.tabs.len(), 2);
        assert_eq!(loaded.active_tab_id, Some(1));
        assert_eq!(loaded.tabs[0].url, "https://google.com");
        assert_eq!(loaded.tabs[1].url, "https://youtube.com");
        assert!(loaded.tabs[1].is_suspended);

        // Clear session
        sm.clear_session().unwrap();
        assert_eq!(sm.load_session().unwrap().tabs.len(), 0);
    }
}

