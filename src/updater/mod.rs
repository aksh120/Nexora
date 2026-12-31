mod detector;
mod installer;
use detector::{ReleaseInfo, UpdateDetector};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};
const CURRENT: &str = env!("CARGO_PKG_VERSION");

#[derive(Default)]
struct State {
    phase: &'static str,
    release: Option<ReleaseInfo>,
    received: u64,
    checked: u64,
    message: &'static str,
}
#[derive(Default, Clone)]
pub struct UpdateService(Arc<Mutex<State>>);
impl UpdateService {
    pub fn snapshot(&self) -> String {
        let s = self.0.lock().unwrap();
        let rel = s.release.as_ref();
        serde_json::json!({"phase":s.phase,"version":rel.map(|r|&r.version),"total":rel.and_then(|r|r.asset_size),"received":s.received,"checked":s.checked,"message":s.message,"downloadable":rel.is_some_and(installer::valid)}).to_string()
    }
    pub fn request(&self, action: &str, version: Option<&str>) {
        let mut s = self.0.lock().unwrap();
        if matches!(s.phase, "checking" | "downloading" | "verifying") {
            return;
        }
        if action == "update_status" && !s.phase.is_empty() {
            return;
        }
        let svc = self.clone();
        let download = action == "download_update";
        let rel = if download {
            let Some(r) = s.release.as_ref().filter(|r| {
                Some(r.version.as_str()) == version
                    && installer::valid(r)
                    && UpdateDetector::is_newer_version(CURRENT, &r.version)
            }) else {
                return;
            };
            Some(r.clone())
        } else {
            None
        };
        s.received = 0;
        s.message = "";
        s.phase = if download {
            "downloading"
        } else {
            s.release = None;
            "checking"
        };
        if std::thread::Builder::new().name("nexora-updates".into()).spawn(move||{
 if let Some(r)=rel{
 let outcome=installer::download(&r,|n|{let mut s=svc.0.lock().unwrap();s.received=n;if Some(n)==r.asset_size{s.phase="verifying"}});
 let mut s=svc.0.lock().unwrap();
 match outcome{
 Ok(())=>s.phase="ready",
 Err(msg)=>{s.phase="failed";s.message=msg;}
 }
 }else{
 #[cfg(not(test))]
let result = UpdateDetector::latest();
#[cfg(test)]
let result=UpdateDetector::parse_release_json(r#"{"tag_name":"v0.9.9","prerelease":false}"#).map(|x|x.unwrap());
 let mut s=svc.0.lock().unwrap();
 match result {
 Ok(r)=>{s.checked=SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
 if UpdateDetector::is_newer_version(CURRENT,&r.version){s.phase="available";s.release=Some(r)}else{s.phase="current"}},
 Err(err)=>{log::warn!("Update check failed: {err}");s.phase="error";s.message="Could not reach a stable GitHub release. Check your connection or try again later."}
 }
 }
 }).is_err(){s.phase="error";s.message="Could not start the update worker. Try again."}
    }
}
#[test]
fn old_or_mismatched_download_is_rejected() {
    let service = UpdateService::default();
    service.request("download_update", Some("0.9.9"));
    assert!(service.0.lock().unwrap().phase.is_empty());
}
