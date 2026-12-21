//! GitHub release notifications. Only signed, digest-verified browser packages
//! are eligible for a binary swap. Unverified releases use manual setup.
pub mod installer;
pub mod detector;

pub mod banner;

pub use detector::{CheckStatus, ReleaseInfo, UpdateDetector};

pub use banner::UpdateBanner;

#[derive(Debug, Clone)]
pub enum UpdateCheckOutcome {
    UpdateAvailable(ReleaseInfo),
    UpToDate { current: String, latest: Option<String> },
    Error(String),
}

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

pub const DEFAULT_REPO_OWNER: &str = "aksh120";
pub const DEFAULT_REPO_NAME: &str = "Nexora";

#[derive(Clone)]
pub struct UpdateService {
    repo_owner: String,
    repo_name: String,
    cached_release: Arc<Mutex<Option<ReleaseInfo>>>,
    is_checking: Arc<AtomicBool>,
    is_updating: Arc<AtomicBool>,
    dismissed: Arc<AtomicBool>,
}

impl Default for UpdateService {
    fn default() -> Self {
        Self::new(DEFAULT_REPO_OWNER, DEFAULT_REPO_NAME)
    }
}

impl UpdateService {
    pub fn new(repo_owner: &str, repo_name: &str) -> Self {
        Self {
            repo_owner: repo_owner.to_string(),
            repo_name: repo_name.to_string(),
            cached_release: Arc::new(Mutex::new(None)),
            is_checking: Arc::new(AtomicBool::new(false)),
            is_updating: Arc::new(AtomicBool::new(false)),
            dismissed: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn cached_update(&self) -> Option<ReleaseInfo> {
        self.cached_release.lock().ok().and_then(|g| g.clone())
    }

    pub fn is_dismissed(&self) -> bool {
        self.dismissed.load(Ordering::SeqCst)
    }

    pub fn dismiss(&self) {
        self.dismissed.store(true, Ordering::SeqCst);
    }

    pub fn is_updating(&self) -> bool {
        self.is_updating.load(Ordering::SeqCst)
    }

    /// Spawns an asynchronous background check for GitHub releases.
    pub fn check_in_background<F>(&self, on_update_found: F)
    where
        F: Fn(ReleaseInfo) + Send + 'static,
    {
        self.check_in_background_with_outcome(false, move |outcome| {
            if let UpdateCheckOutcome::UpdateAvailable(rel) = outcome {
                on_update_found(rel);
            }
        });
    }

    /// Spawns an asynchronous background check returning detailed status (Available / Up-to-date / Error).
    pub fn check_in_background_with_outcome<F>(&self, reset_dismissed: bool, on_complete: F)
    where
        F: Fn(UpdateCheckOutcome) + Send + 'static,
    {
        if self.is_checking.swap(true, Ordering::SeqCst) {
            return; // Check already in flight
        }
        if reset_dismissed {
            self.dismissed.store(false, Ordering::SeqCst);
        }

        let owner = self.repo_owner.clone();
        let name = self.repo_name.clone();
        let is_checking = self.is_checking.clone();
        let cached = self.cached_release.clone();
        let current_version = env!("CARGO_PKG_VERSION").to_string();

        std::thread::Builder::new()
            .name("nexora-update-checker".into())
            .spawn(move || {
                log::info!("[UpdateService] Querying GitHub releases for {}/{}...", owner, name);
                let outcome = match UpdateDetector::check_for_updates_detailed(&owner, &name, &current_version) {
                    Ok(CheckStatus::UpdateAvailable(release)) => {
                        log::info!("[UpdateService] Found update: {}", release.version);
                        if let Ok(mut g) = cached.lock() {
                            *g = Some(release.clone());
                        }
                        UpdateCheckOutcome::UpdateAvailable(release)
                    }
                    Ok(CheckStatus::UpToDate { current, latest }) => {
                        log::info!("[UpdateService] Current version {} is up to date (latest: {:?}).", current, latest);
                        if let Ok(mut g) = cached.lock() {
                            *g = None;
                        }
                        UpdateCheckOutcome::UpToDate { current, latest }
                    }
                    Err(e) => {
                        let msg = e.to_string();
                        log::warn!("[UpdateService] Update check failed: {}", msg);
                        UpdateCheckOutcome::Error(msg)
                    }
                };
                is_checking.store(false, Ordering::SeqCst);
                on_complete(outcome);
            })
            .expect("Failed to spawn update checker thread");
    }

}
