//! Update Notification Banner Component
//!
//! Generates the interactive, native-styled update notification banner
//! injected into the browser viewport when a newer release is detected.

use crate::updater::detector::ReleaseInfo;

pub struct UpdateBanner;

impl UpdateBanner {
    /// Generates self-contained JavaScript to inject the update notification banner into the active page.
    pub fn script_show(release: &ReleaseInfo) -> String {
        let version_escaped = js_escape(&release.version);
        let _tag_escaped = js_escape(&release.tag_name);
        let _name_escaped = js_escape(&release.name);
        let notes_raw: String = release.body.lines().take(3).collect::<Vec<&str>>().join(" ");
        let notes_escaped = js_escape(&notes_raw);
        let download_url = release.download_url.as_deref().unwrap_or("");
        let download_url_escaped = js_escape(download_url);
        let html_url_escaped = js_escape(&release.html_url);
        let has_binary = release.download_url.as_deref().map(|u| !u.is_empty()).unwrap_or(false);
        let action_label = if has_binary { "Update & Restart" } else { "View Release" };

        format!(
            r###"(function() {{
    const existing = document.getElementById('nexora-update-banner');
    if (existing) existing.remove();
    const existingStyle = document.getElementById('nexora-update-banner-styles');
    if (existingStyle) existingStyle.remove();

    const banner = document.createElement('div');
    banner.id = 'nexora-update-banner';
    banner.innerHTML = `
        <div class="nexora-banner-wrap">
            <div class="nexora-banner-left">
                <span class="nexora-badge">Update available</span>
                <span class="nexora-banner-title">Nexora <strong>v{version}</strong> is ready to install</span>
                <span class="nexora-banner-notes">{notes}</span>
            </div>
            <div class="nexora-banner-actions">
                <button id="nexora-update-action-btn" class="nexora-btn-primary" onclick="window.__nexora_start_update()">
                    {action_label}
                </button>
                <button class="nexora-btn-dismiss" onclick="window.__nexora_dismiss_update()" title="Dismiss update notification">
                    <svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M18 6 6 18"/><path d="m6 6 12 12"/></svg>
                </button>
            </div>
        </div>
        <div id="nexora-update-progress-container" class="nexora-progress-container" style="display: none;">
            <div class="nexora-progress-bar">
                <div id="nexora-update-progress-fill" class="nexora-progress-fill" style="width: 0%;"></div>
            </div>
            <div id="nexora-update-status" class="nexora-status-text">Preparing download</div>
        </div>
    `;

    const style = document.createElement('style');
    style.id = 'nexora-update-banner-styles';
    style.textContent = `
        #nexora-update-banner {{
            position: fixed !important;
            top: 0 !important;
            left: 0 !important;
            right: 0 !important;
            z-index: 2147483646 !important;
            background: #19191B !important;
            border-bottom: 1px solid rgba(237, 237, 237, 0.12) !important;
            font-family: "Segoe UI Variable Text", "Segoe UI", "Inter", -apple-system, BlinkMacSystemFont, sans-serif !important;
            color: #EDEDED !important;
            padding: 8px 16px !important;
            box-sizing: border-box !important;
            animation: nexoraBannerSlideDown 200ms cubic-bezier(0.22, 1, 0.36, 1) !important;
        }}

        @keyframes nexoraBannerSlideDown {{
            from {{ transform: translateY(-8px); opacity: 0; }}
            to {{ transform: translateY(0); opacity: 1; }}
        }}

        .nexora-banner-wrap {{
            display: flex !important;
            align-items: center !important;
            justify-content: space-between !important;
            gap: 16px !important;
        }}

        .nexora-banner-left {{
            display: flex !important;
            align-items: center !important;
            gap: 12px !important;
            overflow: hidden !important;
        }}

        .nexora-badge {{
            background: #19191B !important;
            border: 1px solid rgba(237, 237, 237, 0.08) !important;
            color: #A1A1A6 !important;
            padding: 4px 8px !important;
            border-radius: 4px !important;
            font-size: 12px !important;
            font-weight: 500 !important;
            flex-shrink: 0 !important;
        }}

        .nexora-banner-title {{
            font-size: 13px !important;
            color: #EDEDED !important;
            flex-shrink: 0 !important;
        }}

        .nexora-banner-title strong {{
            color: #EDEDED !important;
            font-weight: 500 !important;
            font-variant-numeric: tabular-nums !important;
        }}

        .nexora-banner-notes {{
            font-size: 12px !important;
            color: #85858B !important;
            white-space: nowrap !important;
            overflow: hidden !important;
            text-overflow: ellipsis !important;
            max-width: 480px !important;
        }}

        .nexora-banner-actions {{
            display: flex !important;
            align-items: center !important;
            gap: 8px !important;
            flex-shrink: 0 !important;
        }}

        .nexora-btn-primary {{
            background: #E11D48 !important;
            color: #FFFFFF !important;
            border: 1px solid #E11D48 !important;
            box-shadow: inset 0 1px 0 rgba(255, 255, 255, 0.12) !important;
            height: 32px !important;
            padding: 0 12px !important;
            border-radius: 6px !important;
            font-size: 12px !important;
            font-weight: 500 !important;
            cursor: pointer !important;
            transition: background-color 150ms cubic-bezier(0.22, 1, 0.36, 1), transform 150ms cubic-bezier(0.22, 1, 0.36, 1) !important;
        }}

        .nexora-btn-primary:hover {{
            background: #BE123C !important;
            border-color: #BE123C !important;
        }}

        .nexora-btn-primary:active {{
            transform: scale(0.98) !important;
        }}

        .nexora-btn-dismiss {{
            background: transparent !important;
            color: #85858B !important;
            border: none !important;
            width: 32px !important;
            height: 32px !important;
            display: inline-flex !important;
            align-items: center !important;
            justify-content: center !important;
            cursor: pointer !important;
            border-radius: 6px !important;
            transition: color 150ms cubic-bezier(0.22, 1, 0.36, 1), background-color 150ms cubic-bezier(0.22, 1, 0.36, 1) !important;
        }}

        .nexora-btn-dismiss:hover {{
            color: #EDEDED !important;
            background: rgba(237, 237, 237, 0.06) !important;
        }}

        .nexora-progress-container {{
            margin-top: 8px !important;
            display: flex !important;
            flex-direction: column !important;
            gap: 4px !important;
        }}

        .nexora-progress-bar {{
            height: 4px !important;
            background: #232325 !important;
            border-radius: 2px !important;
            overflow: hidden !important;
            width: 100% !important;
        }}

        .nexora-progress-fill {{
            height: 100% !important;
            background: #E11D48 !important;
            border-radius: 2px !important;
            transition: width 150ms cubic-bezier(0.22, 1, 0.36, 1) !important;
        }}

        .nexora-status-text {{
            font-size: 12px !important;
            font-variant-numeric: tabular-nums !important;
            color: #A1A1A6 !important;
        }}
    `;

    document.head.appendChild(style);
    document.body.appendChild(banner);

    window.__nexora_start_update = function() {{
        const downloadUrl = "{download_url}";
        const releaseUrl = "{html_url}";
        if (!downloadUrl) {{
            if (window.chrome && window.chrome.webview && releaseUrl) {{
                window.chrome.webview.postMessage(JSON.stringify({{
                    action: "navigate",
                    url: releaseUrl
                }}));
            }}
            return;
        }}
        const btn = document.getElementById('nexora-update-action-btn');
        if (btn) {{
            btn.disabled = true;
            btn.textContent = "Downloading";
            btn.style.opacity = "0.7";
        }}
        const prog = document.getElementById('nexora-update-progress-container');
        if (prog) prog.style.display = 'flex';

        if (window.chrome && window.chrome.webview) {{
            window.chrome.webview.postMessage(JSON.stringify({{
                action: "trigger_update",
                download_url: downloadUrl,
                version: "{version}"
            }}));
        }}
    }};

    window.__nexora_dismiss_update = function() {{
        const el = document.getElementById('nexora-update-banner');
        if (el) el.remove();
        const st = document.getElementById('nexora-update-banner-styles');
        if (st) st.remove();

        if (window.chrome && window.chrome.webview) {{
            window.chrome.webview.postMessage(JSON.stringify({{
                action: "dismiss_update"
            }}));
        }}
    }};

    window.__nexora_on_update_progress = function(percent, statusText) {{
        const fill = document.getElementById('nexora-update-progress-fill');
        if (fill) fill.style.width = percent + '%';
        const status = document.getElementById('nexora-update-status');
        if (status) status.textContent = statusText;
    }};
}})();
"###,
            version = version_escaped,
            notes = notes_escaped,
            action_label = action_label,
            download_url = download_url_escaped,
            html_url = html_url_escaped,
        )
    }

    /// Script to update the progress bar in the injected banner.
    pub fn script_update_progress(percent: f64, status_text: &str) -> String {
        format!(
            "if (window.__nexora_on_update_progress) {{ window.__nexora_on_update_progress({:.1}, '{}'); }}",
            percent,
            js_escape(status_text)
        )
    }
}

fn js_escape(input: &str) -> String {
    input
        .replace('\\', "\\\\")
        .replace('\'', "\\'")
        .replace('"', "\\\"")
        .replace('\n', " ")
        .replace('\r', "")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_script_show_generation() {
        let rel = ReleaseInfo {
            tag_name: "v0.2.0".into(),
            version: "0.2.0".into(),
            name: "Release 0.2.0".into(),
            body: "Major speed enhancements".into(),
            html_url: "https://github.com/aksh120/Nexora/releases/v0.2.0".into(),
            download_url: Some("https://github.com/aksh120/Nexora/releases/download/v0.2.0/Nexora.exe".into()),
            asset_name: Some("Nexora.exe".into()),
            asset_size: Some(1646080),
        };

        let script = UpdateBanner::script_show(&rel);
        assert!(script.contains("nexora-update-banner"));
        assert!(script.contains("v0.2.0"));
        assert!(script.contains("Update & Restart"));
        assert!(script.contains("trigger_update"));
    }
}
