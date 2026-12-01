//! GitHub Release Detector & Semantic Version Comparator
//!
//! Queries the GitHub Releases API to detect new binary distributions
//! and compares semantic versions without external runtime dependencies.

use crate::core::error::{NexoraError, Result};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseInfo {
    pub tag_name: String,
    pub version: String,
    pub name: String,
    pub body: String,
    pub html_url: String,
    pub download_url: Option<String>,
    pub asset_name: Option<String>,
    pub asset_size: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CheckStatus {
    UpdateAvailable(ReleaseInfo),
    UpToDate { current: String, latest: Option<String> },
}

pub struct UpdateDetector;

impl UpdateDetector {
    /// Checks the specified GitHub repository for releases newer than `current_version`.
    pub fn check_for_updates(
        repo_owner: &str,
        repo_name: &str,
        current_version: &str,
    ) -> Result<Option<ReleaseInfo>> {
        match Self::check_for_updates_detailed(repo_owner, repo_name, current_version)? {
            CheckStatus::UpdateAvailable(rel) => Ok(Some(rel)),
            CheckStatus::UpToDate { .. } => Ok(None),
        }
    }

    /// Detailed release check returning either a newer `ReleaseInfo` or current vs latest version info.
    pub fn check_for_updates_detailed(
        repo_owner: &str,
        repo_name: &str,
        current_version: &str,
    ) -> Result<CheckStatus> {
        // Query full releases feed first so both standard releases and pre-releases/tags are inspected,
        // selecting the highest semantic version among non-draft releases.
        let releases_url = format!(
            "https://api.github.com/repos/{}/{}/releases?per_page=25",
            repo_owner, repo_name
        );
        let latest_url = format!(
            "https://api.github.com/repos/{}/{}/releases/latest",
            repo_owner, repo_name
        );

        log::info!("[Updater] Checking GitHub releases at: {}", releases_url);

        let candidate = match Self::fetch_http(&releases_url).and_then(|b| Self::parse_release_json(&b)) {
            Ok(Some(rel)) => Some(rel),
            Ok(None) => {
                log::info!("[Updater] Releases list empty; checking latest endpoint: {}", latest_url);
                let latest_body = Self::fetch_http(&latest_url)?;
                Self::parse_release_json(&latest_body)?
            }
            Err(first_err) => {
                log::warn!("[Updater] Releases endpoint failed ({}); trying latest endpoint: {}", first_err, latest_url);
                let latest_body = Self::fetch_http(&latest_url).map_err(|_| first_err)?;
                Self::parse_release_json(&latest_body)?
            }
        };

        if let Some(release) = candidate {
            if Self::is_newer_version(current_version, &release.version) {
                log::info!(
                    "[Updater] New version detected: {} (Current: {})",
                    release.version,
                    current_version
                );
                return Ok(CheckStatus::UpdateAvailable(release));
            }
            log::info!(
                "[Updater] Up to date (Current: {}, Latest on GitHub: {})",
                current_version,
                release.version
            );
            return Ok(CheckStatus::UpToDate {
                current: current_version.to_string(),
                latest: Some(release.version),
            });
        }

        Ok(CheckStatus::UpToDate {
            current: current_version.to_string(),
            latest: None,
        })
    }

    /// Fetches response text using Windows built-in curl.exe with WinINet fallback.
    pub fn fetch_http(url: &str) -> Result<String> {
        // 1. Try unauthenticated request first (works reliably for public repos even if local gh CLI token is stale)
        if let Ok(output) = Self::fetch_with_curl(url, false) {
            if !Self::is_auth_or_not_found_error(&output) {
                return Ok(output);
            }
        }

        // 2. Retry with auth token (for private repos or authenticated rate limits)
        if let Ok(output) = Self::fetch_with_curl(url, true) {
            return Ok(output);
        }

        // 3. WinINet native fallback
        Self::fetch_with_wininet(url)
    }

    fn is_auth_or_not_found_error(body: &str) -> bool {
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(body) {
            if let Some(msg) = val.get("message").and_then(|m| m.as_str()) {
                let lower = msg.to_lowercase();
                return lower.contains("not found")
                    || lower.contains("bad credentials")
                    || lower.contains("requires authentication")
                    || lower.contains("rate limit");
            }
        }
        false
    }

    fn resolve_github_token() -> Option<String> {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;

        if let Ok(token) = std::env::var("GITHUB_TOKEN").or_else(|_| std::env::var("GH_TOKEN")) {
            let trimmed = token.trim().to_string();
            if !trimmed.is_empty() {
                return Some(trimmed);
            }
        }
        if let Ok(out) = std::process::Command::new("gh.exe")
            .args(["auth", "token"])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
        {
            if out.status.success() {
                let token = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if !token.is_empty() {
                    return Some(token);
                }
            }
        }
        None
    }

    fn fetch_with_curl(url: &str, use_auth: bool) -> Result<String> {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;

        let mut cmd = std::process::Command::new("curl.exe");
        cmd.args([
            "-s",
            "-L",
            "--max-time",
            "15",
            "-H",
            "User-Agent: Nexora-Browser",
            "-H",
            "Accept: application/vnd.github.v3+json",
            "-H",
            "Cache-Control: no-cache",
        ]);

        if use_auth {
            let token = Self::resolve_github_token()
                .ok_or_else(|| NexoraError::Other("No GitHub authentication token available".into()))?;
            cmd.arg("-H").arg(format!("Authorization: Bearer {}", token));
        }

        let output = cmd
            .arg(url)
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|e| NexoraError::Other(format!("Failed to execute curl.exe: {}", e)))?;

        if !output.status.success() {
            return Err(NexoraError::Other(format!(
                "curl.exe exited with status code: {:?}",
                output.status.code()
            )));
        }

        String::from_utf8(output.stdout)
            .map_err(|e| NexoraError::Other(format!("curl.exe returned invalid UTF-8: {}", e)))
    }

    fn fetch_with_wininet(url: &str) -> Result<String> {
        use windows::core::PCWSTR;
        use windows::Win32::Networking::WinInet::{
            InternetCloseHandle, InternetOpenUrlW, InternetOpenW, InternetReadFile,
            INTERNET_FLAG_NO_CACHE_WRITE, INTERNET_FLAG_RELOAD, INTERNET_FLAG_SECURE,
            INTERNET_OPEN_TYPE_PRECONFIG,
        };

        unsafe {
            let wide_agent: Vec<u16> = "Nexora-Browser".encode_utf16().chain(std::iter::once(0)).collect();
            let h_internet = InternetOpenW(
                PCWSTR(wide_agent.as_ptr()),
                INTERNET_OPEN_TYPE_PRECONFIG.0,
                PCWSTR::null(),
                PCWSTR::null(),
                0,
            );
            if h_internet.is_null() {
                return Err(NexoraError::Other("InternetOpenW failed".into()));
            }

            let wide_url: Vec<u16> = url.encode_utf16().chain(std::iter::once(0)).collect();
            let flags = INTERNET_FLAG_RELOAD | INTERNET_FLAG_NO_CACHE_WRITE | INTERNET_FLAG_SECURE;

            let h_file = InternetOpenUrlW(
                h_internet,
                PCWSTR(wide_url.as_ptr()),
                None,
                flags,
                0,
            );

            if h_file.is_null() {
                let _ = InternetCloseHandle(h_internet);
                return Err(NexoraError::Other(format!("InternetOpenUrlW failed for {}", url)));
            }

            let mut buffer = Vec::new();
            let mut chunk = [0u8; 8192];
            let mut bytes_read: u32 = 0;

            loop {
                let ok = InternetReadFile(
                    h_file,
                    chunk.as_mut_ptr() as *mut _,
                    chunk.len() as u32,
                    &mut bytes_read,
                );
                if ok.is_err() || bytes_read == 0 {
                    break;
                }
                buffer.extend_from_slice(&chunk[..bytes_read as usize]);
            }

            let _ = InternetCloseHandle(h_file);
            let _ = InternetCloseHandle(h_internet);

            String::from_utf8(buffer)
                .map_err(|e| NexoraError::Other(format!("WinInet returned non-UTF8 response: {}", e)))
        }
    }

    /// Parses a GitHub Release JSON object or array of release objects into the highest-version non-draft `ReleaseInfo`.
    pub fn parse_release_json(json_str: &str) -> Result<Option<ReleaseInfo>> {
        let val: serde_json::Value = serde_json::from_str(json_str)
            .map_err(|e| NexoraError::Other(format!("JSON parse error: {}", e)))?;

        // Check for GitHub API error object (e.g. rate limit, bad credentials, not found)
        if let Some(msg) = val.get("message").and_then(|v| v.as_str()) {
            return Err(NexoraError::Other(format!("GitHub API error: {}", msg)));
        }

        let candidates: Vec<serde_json::Value> = if let Some(arr) = val.as_array() {
            arr.clone()
        } else if val.is_object() {
            vec![val]
        } else {
            return Ok(None);
        };

        let mut best_release: Option<ReleaseInfo> = None;

        for obj in candidates {
            // Skip unpublished drafts
            if obj.get("draft").and_then(|d| d.as_bool()).unwrap_or(false) {
                continue;
            }

            let tag_name = obj
                .get("tag_name")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();

            if tag_name.is_empty() {
                continue;
            }

            let clean_version = tag_name
                .trim()
                .trim_start_matches('v')
                .trim_start_matches('V')
                .to_string();
            let name = obj
                .get("name")
                .and_then(|v| v.as_str())
                .unwrap_or(&tag_name)
                .to_string();
            let body = obj
                .get("body")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let html_url = obj
                .get("html_url")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();

            let mut download_url = None;
            let mut asset_name = None;
            let mut asset_size = None;

            if let Some(assets) = obj.get("assets").and_then(|a| a.as_array()) {
                // Priority: exact Nexora.exe -> any non-setup .exe -> any .exe
                let mut fallback_exe: Option<(String, Option<String>, Option<u64>)> = None;
                for asset in assets {
                    let a_name = asset.get("name").and_then(|n| n.as_str()).unwrap_or("");
                    if a_name.to_ascii_lowercase().ends_with(".exe") {
                        let a_url = asset
                            .get("browser_download_url")
                            .and_then(|u| u.as_str())
                            .map(String::from);
                        let a_size = asset.get("size").and_then(|s| s.as_u64());
                        if a_name.eq_ignore_ascii_case("Nexora.exe") {
                            asset_name = Some(a_name.to_string());
                            download_url = a_url;
                            asset_size = a_size;
                            break;
                        } else if !a_name.to_ascii_lowercase().contains("setup") || fallback_exe.is_none() {
                            fallback_exe = Some((a_name.to_string(), a_url, a_size));
                        }
                    }
                }
                if download_url.is_none() {
                    if let Some((n, u, s)) = fallback_exe {
                        asset_name = Some(n);
                        download_url = u;
                        asset_size = s;
                    }
                }
            }

            let info = ReleaseInfo {
                tag_name,
                version: clean_version,
                name,
                body,
                html_url,
                download_url,
                asset_name,
                asset_size,
            };

            let replace = match &best_release {
                None => true,
                Some(current_best) => Self::is_newer_version(&current_best.version, &info.version),
            };
            if replace {
                best_release = Some(info);
            }
        }

        Ok(best_release)
    }

    /// Compares two semantic version strings (e.g. "0.1.0" and "0.2.0" or "v0.1.0" and "v0.1.1").
    /// Returns `true` if `candidate` is strictly greater than `current`.
    pub fn is_newer_version(current: &str, candidate: &str) -> bool {
        let cur = Self::parse_semver(current);
        let cand = Self::parse_semver(candidate);

        match (cur, cand) {
            (Some((c_maj, c_min, c_pat)), Some((n_maj, n_min, n_pat))) => {
                if n_maj > c_maj {
                    true
                } else if n_maj == c_maj && n_min > c_min {
                    true
                } else if n_maj == c_maj && n_min == c_min && n_pat > c_pat {
                    true
                } else {
                    false
                }
            }
            _ => false,
        }
    }

    /// Parses version components into (major, minor, patch).
    pub fn parse_semver(v: &str) -> Option<(u32, u32, u32)> {
        let clean = v.trim().trim_start_matches(|c: char| !c.is_ascii_digit());
        let parts: Vec<&str> = clean.split('.').collect();
        if parts.is_empty() {
            return None;
        }

        let maj: u32 = parts[0].parse().ok()?;
        let min: u32 = if parts.len() > 1 {
            parts[1].split('-').next().unwrap_or("0").parse().unwrap_or(0)
        } else {
            0
        };
        let pat: u32 = if parts.len() > 2 {
            parts[2].split('-').next().unwrap_or("0").parse().unwrap_or(0)
        } else {
            0
        };

        Some((maj, min, pat))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_semver_parsing() {
        assert_eq!(UpdateDetector::parse_semver("0.1.0"), Some((0, 1, 0)));
        assert_eq!(UpdateDetector::parse_semver("v1.2.3"), Some((1, 2, 3)));
        assert_eq!(UpdateDetector::parse_semver("V2.0.0-beta"), Some((2, 0, 0)));
        assert_eq!(UpdateDetector::parse_semver("0.1"), Some((0, 1, 0)));
    }

    #[test]
    fn test_is_newer_version() {
        assert!(UpdateDetector::is_newer_version("0.1.0", "0.2.0"));
        assert!(UpdateDetector::is_newer_version("0.1.0", "0.1.1"));
        assert!(UpdateDetector::is_newer_version("v0.1.0", "v1.0.0"));
        assert!(!UpdateDetector::is_newer_version("0.2.0", "0.1.0"));
        assert!(!UpdateDetector::is_newer_version("0.1.0", "0.1.0"));
        assert!(!UpdateDetector::is_newer_version("1.0.0", "0.9.9"));
    }

    #[test]
    fn test_parse_release_json() {
        let json = r#"{
            "tag_name": "v0.2.0",
            "name": "Nexora v0.2.0 - High Performance Release",
            "body": "Fixes and performance enhancements.",
            "html_url": "https://github.com/aksh120/Nexora/releases/tag/v0.2.0",
            "assets": [
                {
                    "name": "Nexora.exe",
                    "browser_download_url": "https://github.com/aksh120/Nexora/releases/download/v0.2.0/Nexora.exe",
                    "size": 1646080
                }
            ]
        }"#;

        let info = UpdateDetector::parse_release_json(json).unwrap().unwrap();
        assert_eq!(info.tag_name, "v0.2.0");
        assert_eq!(info.version, "0.2.0");
        assert_eq!(info.name, "Nexora v0.2.0 - High Performance Release");
        assert_eq!(info.asset_name.as_deref(), Some("Nexora.exe"));
        assert_eq!(info.asset_size, Some(1646080));
        assert!(info.download_url.unwrap().contains("Nexora.exe"));
    }

    #[test]
    fn test_parse_release_array_picks_highest_non_draft() {
        let json = r#"[
            {
                "tag_name": "v0.9.9",
                "draft": true,
                "assets": []
            },
            {
                "tag_name": "v0.1.1",
                "draft": false,
                "prerelease": false,
                "assets": []
            },
            {
                "tag_name": "v0.2.0",
                "draft": false,
                "prerelease": true,
                "assets": [
                    { "name": "Nexora.exe", "browser_download_url": "https://example.com/Nexora.exe", "size": 1000000 }
                ]
            }
        ]"#;
        let info = UpdateDetector::parse_release_json(json).unwrap().unwrap();
        assert_eq!(info.version, "0.2.0");
        assert!(UpdateDetector::is_newer_version("0.1.1", &info.version));
    }

    #[test]
    fn test_parse_release_error_object_returns_err() {
        let json = r#"{"message": "Bad credentials", "documentation_url": "https://docs.github.com"}"#;
        assert!(UpdateDetector::parse_release_json(json).is_err());
    }
}
