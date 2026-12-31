mod detector;
mod installer;
use detector::{ReleaseInfo, UpdateDetector};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
const CURRENT: &str = env!("CARGO_PKG_VERSION");
#[derive(Default)]
struct State {
    phase: &'static str,
    release: Option<ReleaseInfo>,
    received: u64,
    checked: u64,
    message: &'static str,
    next: Option<Instant>,
}
#[derive(Default, Clone)]
pub struct UpdateService(Arc<Mutex<State>>);
impl UpdateService {
    pub fn snapshot(&self) -> String {
        let s = self.0.lock().unwrap();
        let rel = s.release.as_ref();
        serde_json::json!({"phase":s.phase,"version":rel.map(|r|&r.version),"total":rel.and_then(|r|r.asset_size),"received":s.received,"checked":s.checked,"message":s.message,"downloadable":rel.is_some_and(installer::valid)}).to_string()
    }
    pub fn ready(&self) -> Option<String> {
        let s = self.0.lock().unwrap();
        s.release
            .as_ref()
            .filter(|_| s.phase == "ready")
            .map(|r| r.version.clone())
    }
    pub fn tick(&self) {
        if cfg!(test)
            || crate::app::application::container().is_some()
            || crate::app::application::site_mode().is_some()
        {
            return;
        }
        if self
            .0
            .lock()
            .unwrap()
            .next
            .is_none_or(|n| Instant::now() >= n)
            && installer::installed()
        {
            self.request("check_for_updates", None);
        }
    }
    pub fn request(&self, action: &str, version: Option<&str>) {
        let mut s = self.0.lock().unwrap();
        if matches!(
            s.phase,
            "checking" | "downloading" | "verifying" | "installing"
        ) {
            return;
        }
        if action == "update_status" && !s.phase.is_empty() {
            return;
        }
        let install = action == "relaunch_update";
        let retry = action == "download_update";
        if install || retry {
            if (install && s.phase != "ready")
                || !s.release.as_ref().is_some_and(|r| {
                    Some(r.version.as_str()) == version
                        && installer::valid(r)
                        && UpdateDetector::is_newer_version(CURRENT, &r.version)
                })
            {
                return;
            }
        } else {
            s.release = None
        }
        s.next = Some(Instant::now() + Duration::from_secs(6 * 3600));
        s.received = 0;
        s.message = "";
        s.phase = if install {
            "installing"
        } else if retry {
            "downloading"
        } else {
            "checking"
        };
        let svc = self.clone();
        if std::thread::Builder::new()
            .name("nexora-updates".into())
            .spawn(move || svc.work(install, retry))
            .is_err()
        {
            s.phase = "error";
            s.message = "Could not start the update worker. Try again."
        }
    }
    fn work(&self, install: bool, retry: bool) {
        if !install && !retry {
            let cfg=crate::app::application::ApplicationPaths::resolve().ok().map(|p|crate::app::config::NexoraConfig::load_or_default(&p.app_data_dir));
            #[cfg(not(test))]
            let result = UpdateDetector::channel(cfg.as_ref().is_some_and(|c|c.beta_updates));
            #[cfg(test)]
            let result =
                UpdateDetector::parse_release_json(r#"{"tag_name":"v0.9.9"}"#).map(|x| x.unwrap());
            let mut s = self.0.lock().unwrap();
            let Ok(r) = result else {
                s.phase = "error";
                s.message = "Could not check GitHub. Try again later.";
                s.next = Some(Instant::now() + Duration::from_secs(1800));
                return;
            };
            s.checked = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs();
            if !UpdateDetector::is_newer_version(CURRENT, &r.version) {
                s.phase = "current";
                return;
            }
            let auto = cfg.is_some_and(|c|!c.manual_updates)&& installer::valid(&r)
                && installer::installed()
                && crate::app::application::container().is_none()
                && crate::app::application::site_mode().is_none();
            s.release = Some(r);
            if !auto {
                s.phase = "available";
                return;
            }
            s.phase = "downloading";
        }
        let r = self.0.lock().unwrap().release.clone().unwrap();
        let outcome = if install {
            installer::launch(&r)
        } else {
            installer::download(&r, |n| {
                let mut s = self.0.lock().unwrap();
                s.received = n;
                if Some(n) == r.asset_size {
                    s.phase = "verifying"
                }
            })
        };
        let mut s = self.0.lock().unwrap();
        match outcome {
            Ok(()) if install => {
                s.phase = "installing";
            }
            Ok(()) => s.phase = "ready",
            Err(msg) => {
                s.phase = "failed";
                s.message = msg
            }
        }
    }
}
#[test]
fn old_or_mismatched_download_is_rejected() {
    let service = UpdateService::default();
    service.request("download_update", Some("0.9.9"));
    service.request("relaunch_update", Some("0.9.9"));
    assert!(service.0.lock().unwrap().phase.is_empty());
}
