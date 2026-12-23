//! Servo runtime capabilities
//!
//! Provides specifications, memory profiles, capabilities, and runtime bridge
//! for the Servo parallel browser engine written in pure Rust with WebRender.

use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServoCapabilities {
    pub engine_family: &'static str,
    pub core_version: &'static str,
    pub ram_footprint_mb: &'static str,
    pub binary_overhead_mb: &'static str,
    pub compatibility_percent: Option<u32>,
    pub webrender_active: bool,
    pub supports_widevine_drm: bool,
    pub memory_safe_rust_core: bool,
    pub primary_use_case: &'static str,
}

impl Default for ServoCapabilities {
    fn default() -> Self {
        Self {
            engine_family: "Servo (servoshell)",
            core_version: "Runtime dependent",
            ram_footprint_mb: "See Task manager",
            binary_overhead_mb: "Runtime dependent",
            compatibility_percent: None,
            webrender_active: true,
            supports_widevine_drm: false,
            memory_safe_rust_core: true,
            primary_use_case: "Memory-safe parallel layout, experimental web rendering, and research",
        }
    }
}

pub struct ServoEngine;

impl ServoEngine {
    /// Returns static capabilities and performance specifications of the Servo backend.
    pub fn capabilities() -> ServoCapabilities {
        ServoCapabilities::default()
    }

    /// Searches standard locations for `servoshell.exe` / `servo.exe` and returns its full path.
    pub fn resolve_executable() -> Option<PathBuf> {
        let mut dirs: Vec<PathBuf> = Vec::new();
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                dirs.push(dir.to_path_buf());
                dirs.push(dir.join("runtimes").join("servo").join("servo"));
                dirs.push(dir.join("runtimes").join("servo"));
                if let Some(target_dir) = dir.parent() {
                    if let Some(repo_dir) = target_dir.parent() {
                        dirs.push(repo_dir.join("runtimes").join("servo").join("servo"));
                    }
                }
            }
        }
        if let Ok(cwd) = std::env::current_dir() {
            dirs.push(cwd.join("runtimes").join("servo").join("servo"));
            dirs.push(cwd);
        }
        if let Ok(paths) = crate::app::application::ApplicationPaths::resolve() {
            dirs.push(paths.app_data_dir.join("runtimes").join("servo").join("servo"));
        }

        for dir in dirs {
            for name in ["servoshell.exe", "servo.exe"] {
                let candidate = dir.join(name);
                if candidate.exists() {
                    return Some(candidate);
                }
            }
        }
        None
    }

    /// Verifies whether the native Servo standalone binary or library is present in the application directory.
    pub fn is_runtime_installed(app_dir: &Path) -> bool {
        let servoshell_exe = app_dir.join("servoshell.exe");
        let servo_exe = app_dir.join("servo.exe");
        let servo_dll = app_dir.join("libservo.dll");
        servoshell_exe.exists() || servo_exe.exists() || servo_dll.exists()
    }

    /// Generates informational diagnostic status for settings and diagnostics UI.
    pub fn status_summary(app_dir: &Path) -> &'static str {
        if Self::is_runtime_installed(app_dir) || Self::resolve_executable().is_some() {
            "Installed (Servo WebRender Child Engine Ready)"
        } else {
            "Runtime Missing (Install servoshell.exe to runtimes/servo)"
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_servo_capabilities() {
        let caps = ServoEngine::capabilities();
        assert_eq!(caps.engine_family, "Servo (servoshell)");
        assert_eq!(caps.compatibility_percent, None);
        assert!(!caps.supports_widevine_drm);
        assert!(caps.memory_safe_rust_core);
        assert!(caps.webrender_active);
    }

    #[test]
    fn test_servo_runtime_detection() {
        let temp = std::env::temp_dir();
        assert!(!ServoEngine::is_runtime_installed(&temp));
        let summary = ServoEngine::status_summary(&temp);
        assert!(summary.contains("Servo"));
    }
}
