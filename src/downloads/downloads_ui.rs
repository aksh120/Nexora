//! Download Manager Interface
//!
//! Renders the native `nexora://downloads` dashboard.

use crate::downloads::manager::{DownloadItem, DownloadState};
use crate::ui::design_system::DesignTokens;
use crate::ui::icons::LucideIcon;

pub struct DownloadsUi;

impl DownloadsUi {
    pub fn render_html(downloads: &[DownloadItem]) -> String {
        Self::page(&Self::rows(downloads),true)
    }

    pub fn history(downloads: &[DownloadItem]) -> String {
        Self::page(&Self::render_rows(downloads,false),false)
    }

    pub fn rows(downloads: &[DownloadItem]) -> String {
        Self::render_rows(downloads,true)
    }

    fn render_rows(downloads: &[DownloadItem], live: bool) -> String {

        let download_icon = LucideIcon::Download.to_svg(16, 1.5, "currentColor");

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
                    DownloadState::Failed => html_escape(item.error.as_deref().unwrap_or("Failed")),
                };

                let hash_badge = if let Some(ref h) = item.sha256_hash {
                    let h = html_escape(h);
                    let short_hash = h.chars().take(16).collect::<String>();
                    format!(
                        r#"<span class="badge badge-success num" title="SHA-256: {}">{} SHA-256 {}</span>"#,
                        h, hash_icon, short_hash
                    )
                } else {
                    String::new()
                };

                let id = item.id;
                let button = |cmd:&str,label:&str| format!(r#"<button class="btn btn-sm" onclick="transfer({id},'{cmd}')">{label}</button>"#);
                let actions = if !live { String::new() } else if item.state == DownloadState::InProgress {
                    button("pause","Pause") + &button("cancel","Cancel")
                } else if item.resumable {
                    button("resume", if item.state == DownloadState::Paused { "Resume" } else { "Retry" }) + &button("cancel","Cancel")
                } else if item.state==DownloadState::Completed { button("folder","Open folder") }
                else { String::new() };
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
                            {actions}
                        </div>
                    </div>"###,
                    item.formatted_size(),
                    percent
                ));
            }
        }

        rows
    }

    fn page(rows:&str, live:bool) -> String {
        let controls = if live { r#"<button class="btn btn-sm" onclick="clearCompleted()">Clear Finished</button>"# } else { "Standard mode download history (read only)" };
        let shared_css = DesignTokens::shared_css(DesignTokens::current_is_dark());
        let download_icon = LucideIcon::Download.to_svg(16,1.5,"currentColor");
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
        {controls}
    </div>
    <div style="padding:12px 24px">
        <input type="search" aria-label="Search downloads" placeholder="Search downloads" oninput="filterTransfers()" style="padding:10px;width:100%;background:transparent;color:inherit;border:1px solid #777;border-radius:8px">
        <p>{support}</p>
    </div>
    <div class="download-list">
        {rows}
    </div>
    <script>
        function filterTransfers() {{
            const query=document.querySelector('input').value.toLowerCase();
            document.querySelectorAll('.download-card').forEach(card=>{{
                card.style.display=card.textContent.toLowerCase().includes(query)?'':'none';
            }});
        }}
        function transfer(id,command) {{
            window.chrome?.webview?.postMessage(JSON.stringify({{ action: "download_action",id,command }}));
        }}
        function clearCompleted() {{ transfer(0,'clear'); }}
        window.updateTransfers = html => {{
            const list = document.querySelector('.download-list');
            if (list.innerHTML !== html) {{ list.innerHTML = html; filterTransfers(); }}
        }};
        if ({live}) setInterval(() => {{
            if (!document.hidden && !document.querySelector('.card-actions:hover')) transfer(0,'refresh');
        }},1000);
    </script>
</body>
</html>"###, support=if live {"Standard · Ctrl+Shift+J opens the download flyout. Resume depends on server support. The runtime manages transfer speed and connections."}else{"History only · Live controls require Standard. Private transfers are excluded."}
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

#[test]
fn download_capabilities(){
 let page=DownloadsUi::history(&[]);
 assert!(page.contains("History only")&&page.contains("filterTransfers()"));
 assert!(DownloadsUi::render_html(&[]).contains("Ctrl+Shift+J"));
}
