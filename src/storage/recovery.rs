use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use serde::{Deserialize, Serialize};
use crate::core::error::{NexoraError, Result};
use crate::tabs::Tab;

fn default_zoom() -> f64 { 1.0 }

/// Checkpoint information for a single tab
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct CheckpointTab {
    pub id: usize,
    pub url: String,
    pub title: String,
    pub is_suspended: bool,
    #[serde(default)]
    pub is_pinned: bool,
    #[serde(default = "default_zoom")]
    pub zoom_factor: f64,
}

/// Structured session checkpoint saved periodically to disk
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SessionCheckpoint {
    pub timestamp: u64,
    pub active_tab_id: Option<usize>,
    pub tabs: Vec<CheckpointTab>,
}

/// Crash Recovery Manager orchestrating clean shutdown markers
/// and periodic atomic session checkpointing.
pub struct CrashRecoveryManager {
    checkpoint_file: PathBuf,
    marker_file: PathBuf,
}

impl From<&Tab> for CheckpointTab {
    fn from(tab: &Tab) -> Self {
        Self {
            id: tab.id,
            url: tab.url.clone(),
            title: tab.title.clone(),
            is_suspended: tab.is_suspended(),
            is_pinned: tab.is_pinned,
            zoom_factor: tab.zoom_factor,
        }
    }
}

impl CrashRecoveryManager {
    pub fn new(data_dir: &Path) -> Self {
        Self {
            checkpoint_file: data_dir.join("session_checkpoint.json"),
            marker_file: data_dir.join("clean_exit.marker"),
        }
    }

    /// Checks whether the previous browser session terminated abnormally (e.g. power loss, crash, taskkill)
    pub fn detect_abnormal_shutdown(&self) -> bool {
        // If a session checkpoint exists AND the clean exit marker is missing, the previous session crashed
        self.checkpoint_file.exists() && !self.marker_file.exists()
    }

    /// Marks the start of an active browser session (clears previous clean exit marker)
    pub fn mark_session_active(&self) -> Result<()> {
        if self.marker_file.exists() {
            fs::remove_file(&self.marker_file)?;
        }
        log::debug!("Session marked active. Clean exit marker cleared.");
        Ok(())
    }

    /// Records an atomic crash-recovery checkpoint
    pub fn save_checkpoint(&self, tabs: &[Tab], active_id: Option<usize>) -> Result<()> {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();

        let public_tabs: Vec<_> = tabs.iter().filter(|tab| !tab.is_private).map(CheckpointTab::from).collect();
        let checkpoint = SessionCheckpoint {
            timestamp: now,
            active_tab_id: active_id.filter(|id| public_tabs.iter().any(|tab| tab.id == *id))
                .or_else(|| public_tabs.first().map(|tab| tab.id)),
            tabs: public_tabs,
        };

        let json = serde_json::to_string_pretty(&checkpoint)?;

        // Atomic write via temp file rename
        let temp_file = self.checkpoint_file.with_extension("tmp");
        {
            use std::io::Write;
            let mut file = fs::File::create(&temp_file)?;
            file.write_all(json.as_bytes())?;
            file.sync_all()?;
        }
        // Same-directory replacement preserves the old file if rename fails.
        fs::rename(&temp_file, &self.checkpoint_file)?;

        log::debug!(
            "Saved crash checkpoint with {} tabs (active: {:?})",
            checkpoint.tabs.len(),
            active_id
        );

        Ok(())
    }

    /// Loads the latest checkpoint if available
    pub fn load_checkpoint(&self) -> Result<Option<SessionCheckpoint>> {
        if !self.checkpoint_file.exists() {
            return Ok(None);
        }

        let content = fs::read_to_string(&self.checkpoint_file)?;
        let checkpoint: SessionCheckpoint = serde_json::from_str(&content)
            .map_err(|e| NexoraError::Serialization(format!("Corrupt checkpoint JSON: {}", e)))?;

        log::info!(
            "Loaded crash checkpoint containing {} tabs from {:?}",
            checkpoint.tabs.len(),
            self.checkpoint_file
        );

        Ok(Some(checkpoint))
    }

    /// Marks that the browser exited cleanly (writes clean exit marker)
    pub fn mark_clean_exit(&self) -> Result<()> {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();

        fs::write(&self.marker_file, format!("clean_exit={}\npid={}", now, std::process::id()))?;
        log::info!("Clean exit marker recorded at {:?}", self.marker_file);
        Ok(())
    }

    /// Clears the checkpoint file (e.g. after clean restore or user reset)
    pub fn clear_checkpoint(&self) -> Result<()> {
        if self.checkpoint_file.exists() {
            let _ = fs::remove_file(&self.checkpoint_file);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_checkpoint_preserves_previous_and_excludes_private_tabs() {
        let dir = std::env::temp_dir().join(format!("nexora-checkpoint-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let mgr = CrashRecoveryManager::new(&dir);
        let saved = Tab::new(1,"https://old.example",None);
        let mut private = Tab::new(2,"https://private.example",None);
        private.is_private = true;
        mgr.save_checkpoint(&[saved,private],Some(2)).unwrap();
        let path = mgr.checkpoint_file.with_extension("tmp");
        fs::create_dir(&path).unwrap();
        assert!(mgr.save_checkpoint(&[],None).is_err());
        let old = mgr.load_checkpoint().unwrap().unwrap();
        assert_eq!((old.tabs.len(),old.active_tab_id),(1,Some(1)));
        fs::remove_dir(path).unwrap();
        mgr.save_checkpoint(&[], None).unwrap();
        assert!(mgr.load_checkpoint().unwrap().unwrap().tabs.is_empty());
        mgr.clear_checkpoint().unwrap();
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn test_checkpoint_save_and_load() {
        let temp_dir = std::env::temp_dir().join(format!("nexora_recovery_test_{}", std::process::id()));
        let _ = fs::create_dir_all(&temp_dir);

        let mgr = CrashRecoveryManager::new(&temp_dir);

        let tab1 = Tab::new(1, "https://youtube.com", Some("YouTube"));
        let tab2 = Tab::new(2, "https://netflix.com", Some("Netflix"));
        let tabs = vec![tab1, tab2];

        mgr.save_checkpoint(&tabs, Some(1)).expect("save checkpoint");

        let loaded = mgr.load_checkpoint().expect("load checkpoint");
        assert!(loaded.is_some());
        let cp = loaded.unwrap();
        assert_eq!(cp.tabs.len(), 2);
        assert_eq!(cp.active_tab_id, Some(1));
        assert_eq!(cp.tabs[0].url, "https://youtube.com");
        assert_eq!(cp.tabs[1].url, "https://netflix.com");

        let _ = fs::remove_dir_all(temp_dir);
    }

    #[test]
    fn test_abnormal_shutdown_detection() {
        let temp_dir = std::env::temp_dir().join(format!("nexora_crash_test_{}", std::process::id()));
        let _ = fs::create_dir_all(&temp_dir);

        let mgr = CrashRecoveryManager::new(&temp_dir);

        // Scenario 1: Initial boot with no prior files
        assert!(!mgr.detect_abnormal_shutdown());

        // Scenario 2: Active session crashes (checkpoint saved, no clean exit marker)
        mgr.mark_session_active().unwrap();
        let tabs = vec![Tab::new(1, "https://google.com", None)];
        mgr.save_checkpoint(&tabs, Some(1)).unwrap();
        assert!(mgr.detect_abnormal_shutdown(), "Should detect abnormal shutdown when marker is missing");

        // Scenario 3: Clean exit
        mgr.mark_clean_exit().unwrap();
        assert!(!mgr.detect_abnormal_shutdown(), "Should NOT detect crash after clean exit marker is written");

        let _ = fs::remove_dir_all(temp_dir);
    }
}

