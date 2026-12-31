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
    #[serde(default)]
    pub digest: Option<String>,
}

pub struct UpdateDetector;
impl UpdateDetector {
    pub fn latest() -> Result<ReleaseInfo> {
        Self::channel(false)
    }
    pub fn channel(beta:bool)->Result<ReleaseInfo>{
        for endpoint in ["latest", "?per_page=25"] {
            if beta&&endpoint=="latest"{continue}
            let url = if endpoint == "latest" {
                "https://api.github.com/repos/aksh120/Nexora/releases/latest"
            } else {
                "https://api.github.com/repos/aksh120/Nexora/releases?per_page=25"
            };
            let out = super::installer::curl()
                .args([
                    "--max-time",
                    "12",
                    "--max-filesize",
                    "4194304",
                    "-H",
                    "Cache-Control: no-cache",
                    url,
                ])
                .output();
            #[cfg(test)]
            eprintln!(
                "Metadata response {:?}",
                out.as_ref().map(|o| (
                    o.status,
                    o.stdout.len(),
                    String::from_utf8_lossy(&o.stderr)
                ))
            );
            if let Ok(out) = out {
                if out.status.success() {
                    if let Ok(Some(r)) =
                        Self::parse_channel(&String::from_utf8_lossy(&out.stdout),beta)
                    {
                        return Ok(r);
                    }
                }
            }
        }
        Err(NexoraError::Other(
            "No stable release metadata available".into(),
        ))
    }
    pub fn parse_release_json(json_str: &str) -> Result<Option<ReleaseInfo>> {
        Self::parse_channel(json_str,false)
    }
    fn parse_channel(json_str:&str,beta:bool)->Result<Option<ReleaseInfo>>{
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
            if obj["draft"].as_bool() == Some(true) || (!beta && obj["prerelease"].as_bool() == Some(true)) {
                continue;
            }

            let tag_name = obj
                .get("tag_name")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();

            if !tag_name.strip_prefix('v').is_some_and(|v| {
                v.split('.').count() == 3
                    && v.split('.')
                        .all(|n| n.parse::<u32>().is_ok_and(|x| x.to_string() == n))
            }) {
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
            let mut digest = None;

            if let Some(assets) = obj.get("assets").and_then(|a| a.as_array()) {
                let setup = format!("Nexora-Setup-v{clean_version}.exe");
                if let Some(asset) = assets.iter().find(|a| a["name"].as_str() == Some(&setup)) {
                    asset_name = Some(setup);
                    download_url = asset["browser_download_url"].as_str().map(String::from);
                    asset_size = asset["size"].as_u64();
                    digest = asset["digest"].as_str().map(String::from);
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
                digest,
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
            parts[1]
                .split('-')
                .next()
                .unwrap_or("0")
                .parse()
                .unwrap_or(0)
        } else {
            0
        };
        let pat: u32 = if parts.len() > 2 {
            parts[2]
                .split('-')
                .next()
                .unwrap_or("0")
                .parse()
                .unwrap_or(0)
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
                    "name": "Nexora-Setup-v0.2.0.exe",
                    "browser_download_url": "https://github.com/aksh120/Nexora/releases/download/v0.2.0/Nexora-Setup-v0.2.0.exe",
                    "size": 1646080
                }
            ]
        }"#;

        let info = UpdateDetector::parse_release_json(json).unwrap().unwrap();
        assert_eq!(info.tag_name, "v0.2.0");
        assert_eq!(info.version, "0.2.0");
        assert_eq!(info.name, "Nexora v0.2.0 - High Performance Release");
        assert_eq!(info.asset_name.as_deref(), Some("Nexora-Setup-v0.2.0.exe"));
        assert_eq!(info.asset_size, Some(1646080));
        assert!(info
            .download_url
            .unwrap()
            .contains("Nexora-Setup-v0.2.0.exe"));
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
        assert_eq!(info.version, "0.1.1");
        assert!(!UpdateDetector::is_newer_version("1.6.0", &info.version));
    }

    #[test]
    fn test_parse_release_error_object_returns_err() {
        let json =
            r#"{"message": "Bad credentials", "documentation_url": "https://docs.github.com"}"#;
        assert!(UpdateDetector::parse_release_json(json).is_err());
    }
}
