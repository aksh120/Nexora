use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};
use crate::core::error::Result;
use crate::storage::db::{SqliteConnection, SqliteValue};

pub struct ZoomManager {
    db: Arc<SqliteConnection>,
}

impl ZoomManager {
    pub fn new(db: Arc<SqliteConnection>) -> Self {
        Self { db }
    }

    /// Extracts clean origin (scheme + host + optional port) from any URL
    pub fn extract_origin(url: &str) -> String {
        url::Url::parse(url.trim()).ok()
            .filter(|u| matches!(u.scheme(), "http" | "https"))
            .map(|u| u.origin().ascii_serialization())
            .unwrap_or_else(|| "nexora://".to_owned())
    }

    pub fn remember(tab: &mut crate::tabs::tab::Tab, value: f64) {
        let origin = Self::extract_origin(&tab.url);
        if origin == "nexora://" { return; }
        if tab.is_private {
            tab.private_zoom.insert(origin, value);
        } else if let Ok(db) = crate::storage::db::shared_db() {
            let manager = Self::new(db);
            let saved = if value == 1.0 { manager.remove_zoom(&origin) } else { manager.set_zoom(&origin, value) };
            if let Err(e) = saved { log::warn!("Zoom save failed: {e}"); }
        }
    }

    pub unsafe fn restore(ptr: *mut crate::browser::host_window::WindowContext, id: usize, url: &str) {
        if ptr.is_null() { return; }
        let origin = Self::extract_origin(url);
        let Ok(mut tabs) = (*ptr).tab_manager.try_borrow_mut() else {return};
        let Some(tab) = tabs.get_tab_mut(id) else {return};
        let value = if tab.is_private {
            tab.private_zoom.get(&origin).copied()
        } else if origin != "nexora://" {
            crate::storage::db::shared_db().ok().and_then(|db| Self::new(db).get_zoom(&origin).ok().flatten())
        } else { None }.unwrap_or(1.0);
        let value=if !tab.is_private{
            (*ptr).website_profiles.get(&origin).map(|v|v.0.clamp(25,500) as f64/100.).unwrap_or(value)
        }else{value};
        tab.set_zoom(value);
        drop(tabs);
        if let Some(engine) = &(*ptr).webview { let _ = engine.set_tab_zoom(id, value); }
    }

    /// Retrieve persisted zoom factor for an origin (returns None if not stored)
    pub fn get_zoom(&self, origin: &str) -> Result<Option<f64>> {
        let sql = "SELECT zoom_factor FROM site_zoom WHERE origin = ?;";
        let rows = self.db.query(sql, &[SqliteValue::Text(origin.to_string())], |row| {
            Ok(row.get_f64(0))
        })?;
        Ok(rows.first().copied())
    }

    /// Persist zoom factor for an origin
    pub fn set_zoom(&self, origin: &str, zoom: f64) -> Result<()> {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64;

        let sql = "INSERT INTO site_zoom (origin, zoom_factor, updated_at) \
                   VALUES (?, ?, ?) \
                   ON CONFLICT(origin) DO UPDATE SET zoom_factor = excluded.zoom_factor, updated_at = excluded.updated_at;";
        self.db.execute_with_params(
            sql,
            &[
                SqliteValue::Text(origin.to_string()),
                SqliteValue::Real(zoom),
                SqliteValue::Integer(now),
            ],
        )?;
        Ok(())
    }

    /// Remove origin zoom override (reset to 100%)
    pub fn remove_zoom(&self, origin: &str) -> Result<()> {
        let sql = "DELETE FROM site_zoom WHERE origin = ?;";
        self.db.execute_with_params(sql, &[SqliteValue::Text(origin.to_string())])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_extract_origin() {
        assert_eq!(ZoomManager::extract_origin("https://login@EXAMPLE.COM:443?secret"), "https://example.com");
        assert_eq!(ZoomManager::extract_origin("https://www.youtube.com/watch?v=123"), "https://www.youtube.com");
        assert_eq!(ZoomManager::extract_origin("http://localhost:8080/path"), "http://localhost:8080");
        assert_eq!(ZoomManager::extract_origin("nexora://home"), "nexora://");
    }

    #[test]
    fn private_zoom_is_tab_local() {
        let mut tab = crate::tabs::tab::Tab::new(1,"https://a.test?q",None);
        tab.is_private = true;
        ZoomManager::remember(&mut tab, 1.5);
        assert_eq!(tab.private_zoom["https://a.test"],1.5);
        ZoomManager::remember(&mut tab, 1.0);
        assert_eq!(tab.private_zoom["https://a.test"],1.0);
    }

    #[test]
    fn test_zoom_crud() {
        let db = Arc::new(SqliteConnection::open_in_memory().unwrap());
        db.migrate().unwrap();
        let mgr = ZoomManager::new(db);

        assert_eq!(mgr.get_zoom("https://example.com").unwrap(), None);
        mgr.set_zoom("https://example.com", 1.25).unwrap();
        assert_eq!(mgr.get_zoom("https://example.com").unwrap(), Some(1.25));

        mgr.set_zoom("https://example.com", 1.5).unwrap();
        assert_eq!(mgr.get_zoom("https://example.com").unwrap(), Some(1.5));

        mgr.remove_zoom("https://example.com").unwrap();
        assert_eq!(mgr.get_zoom("https://example.com").unwrap(), None);
    }
}

