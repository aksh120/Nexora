use std::time::{Duration, Instant};

/// Action to take upon a renderer process failure
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CrashRecoveryAction {
    /// Seamless automatic reload of the preserved URL
    SilentReload(String),
    /// Loop throttle exceeded; display informative crash recovery card HTML
    ShowCrashCard(String),
}

/// Renderer Process Crash & Recovery Controller
///
/// Handles WebView2 `ProcessFailed` events with rapid auto-recovery
/// while throttling infinite crash loops.
#[derive(Debug)]
pub struct CrashRecoveryController {
    crash_timestamps: Vec<Instant>,
    max_crashes: usize,
    window_duration: Duration,
}

impl Default for CrashRecoveryController {
    fn default() -> Self {
        Self {
            crash_timestamps: Vec::new(),
            max_crashes: 3,
            window_duration: Duration::from_secs(10),
        }
    }
}

impl CrashRecoveryController {
    pub fn new(max_crashes: usize, window_secs: u64) -> Self {
        Self {
            crash_timestamps: Vec::new(),
            max_crashes,
            window_duration: Duration::from_secs(window_secs),
        }
    }

    /// Evaluates a process failure and determines whether to silently reload
    /// or present the interactive crash fallback card.
    pub fn handle_failure(&mut self, url: &str, reason: &str) -> CrashRecoveryAction {
        let now = Instant::now();

        // Prune timestamps older than the evaluation window
        self.crash_timestamps.retain(|&t| now.saturating_duration_since(t) < self.window_duration);
        self.crash_timestamps.push(now);

        let count = self.crash_timestamps.len();
        log::warn!(
            "CrashRecoveryController: Process failure ({}) on '{}' (count in window: {}/{})",
            reason,
            url,
            count,
            self.max_crashes
        );

        if count >= self.max_crashes {
            log::error!(
                "Crash threshold exceeded for '{}' ({} crashes in {:?}). Showing recovery card.",
                url,
                count,
                self.window_duration
            );
            CrashRecoveryAction::ShowCrashCard(Self::generate_crash_card_html(url, reason))
        } else {
            log::info!("Initiating silent reload recovery for '{}'...", url);
            CrashRecoveryAction::SilentReload(url.to_string())
        }
    }

    pub fn reset(&mut self) {
        self.crash_timestamps.clear();
    }

    /// Generates standalone HTML markup for a crashed tab card
    pub fn generate_crash_card_html(url: &str, reason: &str) -> String {
        let url_escaped = html_escape(url);
        let reason_escaped = html_escape(reason);
        let shared_css = crate::ui::design_system::DesignTokens::shared_css(
            crate::ui::design_system::DesignTokens::current_is_dark(),
        );
        let alert_icon = crate::ui::icons::LucideIcon::AlertTriangle.to_svg(16, 1.5, "currentColor");

        format!(
            r#"<!DOCTYPE html>
<html lang="en">
<head>
    <meta charset="UTF-8">
    <meta name="viewport" content="width=device-width, initial-scale=1.0">
    <title>Tab Recovered - Nexora</title>
    <style>
        {shared_css}
        body {{
            min-height: 100vh;
            display: flex;
            align-items: center;
            justify-content: center;
            padding: 24px;
        }}
        .card {{
            max-width: 480px;
            width: 100%;
            padding: 32px;
            text-align: center;
            display: flex;
            flex-direction: column;
            align-items: center;
            gap: 16px;
        }}
        .icon-wrap {{
            width: 40px;
            height: 40px;
            border-radius: var(--radius-md);
            background: var(--error-dim);
            border: 1px solid var(--border);
            display: flex;
            align-items: center;
            justify-content: center;
            color: var(--error);
        }}
        h2 {{
            font-size: 18px;
            font-weight: 500;
            color: var(--text-primary);
        }}
        .meta {{
            color: var(--text-muted);
            font-family: var(--font-mono);
            font-size: 12px;
            word-break: break-all;
            background: var(--bg-base);
            border: 1px solid var(--border);
            border-radius: var(--radius-sm);
            padding: 8px 12px;
            width: 100%;
        }}
        .hint {{
            color: var(--text-muted);
            font-size: 12px;
        }}
    </style>
</head>
<body>
    <div class="card">
        <div class="icon-wrap">{alert_icon}</div>
        <h2>Tab Crashed Repeatedly</h2>
        <div class="badge badge-danger num">Reason: {reason_escaped}</div>
        <div class="meta">{url_escaped}</div>
        <button class="btn btn-primary" onclick="window.location.href='{url_escaped}'">Reload Page</button>
        <div class="hint">Auto-reloading paused to maintain stability</div>
    </div>
</body>
</html>"#
        )
    }
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_crash_controller_silent_reload_and_throttling() {
        let mut controller = CrashRecoveryController::new(3, 10);
        let url = "https://complex-site.com";

        // 1st crash -> Silent reload
        let action1 = controller.handle_failure(url, "RendererExit");
        assert_eq!(action1, CrashRecoveryAction::SilentReload(url.to_string()));

        // 2nd crash -> Silent reload
        let action2 = controller.handle_failure(url, "RendererExit");
        assert_eq!(action2, CrashRecoveryAction::SilentReload(url.to_string()));

        // 3rd crash -> Threshold reached, show fallback card
        let action3 = controller.handle_failure(url, "RendererExit");
        assert!(matches!(action3, CrashRecoveryAction::ShowCrashCard(_)));

        // Reset
        controller.reset();
        let action_after_reset = controller.handle_failure(url, "RendererExit");
        assert_eq!(action_after_reset, CrashRecoveryAction::SilentReload(url.to_string()));
    }

    #[test]
    fn test_generate_crash_card_html() {
        let html = CrashRecoveryController::generate_crash_card_html(
            "https://example.com/test?a=1&b=2",
            "Out of Memory",
        );
        assert!(html.contains("Tab Crashed Repeatedly"));
        assert!(html.contains("https://example.com/test?a=1&amp;b=2"));
        assert!(html.contains("Out of Memory"));
        assert!(html.contains("Reload Page"));
    }
}

