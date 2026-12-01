//! Download Manager Interface
//!
//! Renders the native `nexora://downloads` dashboard.

use crate::downloads::manager::{DownloadItem, DownloadState};
use crate::ui::design_system::DesignTokens;
use crate::ui::icons::LucideIcon;

pub struct DownloadsUi;

impl DownloadsUi {
    pub fn render_html(downloads: &[DownloadItem]) -> String {
        let shared_css = DesignTokens::shared_css(DesignTokens::current_is_dark());
        let download_icon = LucideIcon::Download.to_svg(16, 1.5, "currentColor");
        let folder_icon = LucideIcon::ExternalLink.to_svg(16, 1.5, "currentColor");
        let hash_icon = LucideIcon::ShieldCheck.to_svg(16, 1.5, "currentColor");

        let mut rows = String::new();
        if downloads.is_empty() {
            rows.push_str(&format!(
                r#"<div class="empty-state">
                    <div class="empty-icon">{download_icon}</div>
                    <p class="empty-title">No downloads yet</p>
                    <p class="empty-sub">Files you download will appear here</p>
                </div>"#
            ));
        } else {
            for item in downloads {
                let percent = item.progress_percent();
                let status_text = match item.state {
                    DownloadState::InProgress => format!("{:.1}%  {:.1} MB/s", percent, item.speed_mb_s),
                    DownloadState::Completed => "Completed".to_string(),
                    DownloadState::Paused => "Paused".to_string(),
                    DownloadState::Cancelled => "Cancelled".to_string(),
                    DownloadState::Failed => "Failed".to_string(),
                };

                let hash_badge = if let Some(ref h) = item.sha256_hash {
                    let short_hash = if h.len() > 16 { &h[..16] } else { h.as_str() };
                    format!(
                        r#"<span class="badge badge-success num" title="SHA-256: {}">{} SHA-256 {}</span>"#,
                        h, hash_icon, short_hash
                    )
                } else {
                    String::new()
                };

                let escaped_name = html_escape(&item.file_name);
                let escaped_path = html_escape(&item.file_path.to_string_lossy());

                rows.push_str(&format!(
                    r###"<div class="download-card">
                        <div class="card-icon">{download_icon}</div>
                        <div class="card-info">
                            <div class="file-name" title="{escaped_path}">{escaped_name}</div>
                            <div class="file-meta num">
                                <span>{}</span>
                                <span>{status_text}</span>
                                {hash_badge}
                            </div>
                            <div class="progress-bar-bg">
                                <div class="progress-bar-fill" style="width: {:.1}%"></div>
                            </div>
                        </div>
                        <div class="card-actions">
                            <button class="btn btn-sm" onclick="openFile('{escaped_path}')" title="Open file">{folder_icon} Open</button>
                        </div>
                    </div>"###,
                    item.formatted_size(),
                    percent
                ));
            }
        }

        format!(
            r###"<!DOCTYPE html>
<html lang="en">
<head>
    <meta charset="UTF-8">
    <meta name="viewport" content="width=device-width, initial-scale=1.0">
    <title>Downloads - Nexora</title>
    <style>
        {shared_css}

        body {{
            padding: 32px 32px 64px 32px;
            max-width: 900px;
            margin: 0 auto;
        }}

        .header {{
            display: flex;
            align-items: center;
            justify-content: space-between;
            margin-bottom: 24px;
            padding-bottom: 20px;
            border-bottom: 1px solid var(--border);
        }}

        .title {{
            font-size: 24px;
            font-weight: 500;
            color: var(--text-primary);
            display: flex;
            align-items: center;
            gap: 12px;
            line-height: 1.15;
        }}

        .title svg {{
            color: var(--text-muted);
        }}

        .download-card {{
            display: flex;
            align-items: center;
            gap: 16px;
            background: var(--bg-surface);
            border: 1px solid var(--border);
            border-radius: var(--radius-lg);
            padding: 16px 20px;
            margin-bottom: 12px;
        }}

        .card-icon {{
            width: 36px;
            height: 36px;
            border-radius: var(--radius-md);
            background: var(--bg-base);
            border: 1px solid var(--border);
            display: flex;
            align-items: center;
            justify-content: center;
            color: var(--text-secondary);
            flex-shrink: 0;
        }}

        .card-info {{
            flex: 1;
            min-width: 0;
        }}

        .file-name {{
            font-size: 14px;
            font-weight: 500;
            color: var(--text-primary);
            white-space: nowrap;
            overflow: hidden;
            text-overflow: ellipsis;
            margin-bottom: 4px;
        }}

        .file-meta {{
            font-size: 12px;
            color: var(--text-secondary);
            display: flex;
            align-items: center;
            gap: 8px;
            margin-bottom: 8px;
            flex-wrap: wrap;
        }}

        .progress-bar-bg {{
            height: 4px;
            background: var(--bg-card-hover);
            border-radius: 2px;
            overflow: hidden;
        }}

        .progress-bar-fill {{
            height: 100%;
            background: var(--accent);
            border-radius: 2px;
            transition: width 200ms var(--ease-out);
        }}

        .empty-state {{
            display: flex;
            flex-direction: column;
            align-items: center;
            text-align: center;
            padding: 48px 24px;
            background: var(--bg-surface);
            border: 1px solid var(--border);
            border-radius: var(--radius-lg);
            gap: 8px;
        }}

        .empty-icon {{
            color: var(--text-muted);
            display: flex;
            align-items: center;
            justify-content: center;
        }}

        .empty-title {{
            font-size: 14px;
            font-weight: 500;
            color: var(--text-primary);
        }}

        .empty-sub {{
            font-size: 13px;
            color: var(--text-muted);
        }}
    </style>
</head>
<body>
    <div class="header">
        <div class="title">{download_icon} Downloads</div>
        <button class="btn btn-sm" onclick="clearCompleted()">Clear Finished</button>
    </div>
    <div class="download-list">
        {rows}
    </div>
    <script>
        function openFile(path) {{
            if (window.chrome && window.chrome.webview) {{
                window.chrome.webview.postMessage(JSON.stringify({{ action: "open_download_file", path: path }}));
            }}
        }}
        function clearCompleted() {{
            if (window.chrome && window.chrome.webview) {{
                window.chrome.webview.postMessage(JSON.stringify({{ action: "clear_downloads" }}));
                window.location.reload();
            }}
        }}
    </script>
</body>
</html>"###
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
