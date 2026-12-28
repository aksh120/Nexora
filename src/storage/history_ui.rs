use crate::storage::history::HistoryEntry;
use crate::ui::design_system::DesignTokens;
use crate::ui::icons::LucideIcon;

pub struct HistoryUi;

impl HistoryUi {
    pub fn render_html(history_entries: &[HistoryEntry]) -> String {
        let shared_css = DesignTokens::shared_css(DesignTokens::current_is_dark());
        let logo_svg = crate::ui::branding::BrandIdentity::monogram_svg(24);
        let globe_icon = LucideIcon::Globe.to_svg(16, 1.5, "currentColor");
        let close_icon = LucideIcon::X.to_svg(16, 1.5, "currentColor");
        let search_icon = LucideIcon::Search.to_svg(16, 1.5, "currentColor");
        let empty_icon = LucideIcon::History.to_svg(16, 1.5, "currentColor");
        let mut entry_cards = String::new();
        let total_count = history_entries.len();

        if history_entries.is_empty() {
            entry_cards.push_str(&format!(
                r###"
                <div class="empty-state">
                    <div class="empty-icon">{empty_icon}</div>
                    <h3>No browsing history</h3>
                    <p>Visited pages appear here chronologically for quick search</p>
                </div>
            "###
            ));
        } else {
            for entry in history_entries {
                let escaped_title = escape_html(&entry.title);
                let escaped_url = escape_html(&entry.url);
                let domain = extract_domain(&entry.url);
                let escaped_domain = escape_html(&domain);
                let time_str = format_timestamp(entry.visit_time);
                let plural = if entry.visit_count == 1 { "" } else { "s" };

                entry_cards.push_str(&format!(
                    r###"
                    <div class="history-row" data-id="{id}" data-search="{search_term}">
                        <div class="time-col num">{time_str}</div>
                        <div class="icon-col">{globe_icon}</div>
                        <div class="info-col">
                            <div class="title-text" data-url="{escaped_url}" onclick="openHistoryUrl(this.dataset.url)" title="{escaped_title}">{escaped_title}</div>
                            <div class="meta-row">
                                <span class="domain-text">{escaped_domain}</span>
                                <span class="visit-count num">{visits} visit{plural}</span>
                            </div>
                        </div>
                        <div class="actions-col">
                            <button class="btn btn-sm" data-url="{escaped_url}" onclick="openHistoryUrl(this.dataset.url)" title="Open page">
                                Open
                            </button>
                            <button class="btn-icon btn-del" onclick="deleteHistoryEntry({id})" title="Delete entry">
                                {close_icon}
                            </button>
                        </div>
                    </div>
                    "###,
                    id = entry.id,
                    escaped_title = escaped_title,
                    escaped_url = escaped_url,
                    escaped_domain = escaped_domain,
                    time_str = time_str,
                    visits = entry.visit_count,
                    plural = plural,
                    globe_icon = globe_icon,
                    close_icon = close_icon,
                    search_term = format!("{} {}", escaped_title.to_lowercase(), escaped_url.to_lowercase()),
                ));
            }
        }

        format!(
            r###"<!DOCTYPE html>
<html lang="en">
<head>
    <meta charset="UTF-8">
    <meta name="viewport" content="width=device-width, initial-scale=1.0">
    <title>Browsing History - Nexora</title>
    <style>
        {shared_css}

        body {{
            min-height: 100vh;
            display: flex;
            flex-direction: column;
        }}

        /* Header Bar */
        .top-bar {{
            background: var(--bg-deep);
            border-bottom: 1px solid var(--border);
            height: 60px;
            padding: 0 32px;
            display: flex;
            align-items: center;
            justify-content: space-between;
            position: sticky;
            top: 0;
            z-index: 100;
            gap: 16px;
        }}

        .brand-section {{
            display: flex;
            align-items: center;
            gap: 12px;
        }}

        .brand-section h1 {{
            font-size: 16px;
            font-weight: 500;
            color: var(--text-primary);
        }}

        .search-box {{
            position: relative;
            width: 360px;
        }}

        .search-box input {{
            padding-left: 36px;
        }}

        .search-box svg {{
            position: absolute;
            left: 12px;
            top: 50%;
            transform: translateY(-50%);
            color: var(--text-muted);
            pointer-events: none;
        }}

        .header-actions {{
            display: flex;
            align-items: center;
            gap: 8px;
        }}

        /* Content List */
        .content-container {{
            flex: 1;
            padding: 24px 32px 64px 32px;
            max-width: 900px;
            width: 100%;
            margin: 0 auto;
        }}

        .history-list {{
            background: var(--bg-surface);
            border: 1px solid var(--border);
            border-radius: var(--radius-lg);
            overflow: hidden;
        }}

        .history-row {{
            display: flex;
            align-items: center;
            padding: 12px 20px;
            border-bottom: 1px solid var(--border-subtle);
            transition: background-color 150ms var(--ease-out);
            gap: 12px;
        }}

        .history-row:last-child {{
            border-bottom: none;
        }}

        .history-row:hover {{
            background: var(--bg-card-hover);
        }}

        .time-col {{
            font-family: var(--font-mono);
            font-size: 12px;
            color: var(--text-muted);
            width: 84px;
            flex-shrink: 0;
            white-space: nowrap;
        }}

        .icon-col {{
            width: 16px;
            flex-shrink: 0;
            display: flex;
            align-items: center;
            justify-content: center;
            color: var(--text-muted);
        }}

        .info-col {{
            flex: 1;
            min-width: 0;
        }}

        .title-text {{
            font-size: 14px;
            font-weight: 500;
            color: var(--text-primary);
            cursor: pointer;
            white-space: nowrap;
            overflow: hidden;
            text-overflow: ellipsis;
            transition: color 150ms var(--ease-out);
        }}

        .title-text:hover {{
            color: var(--accent);
        }}

        .meta-row {{
            display: flex;
            align-items: center;
            gap: 8px;
            margin-top: 2px;
        }}

        .domain-text {{
            font-size: 12px;
            color: var(--text-muted);
        }}

        .visit-count {{
            font-size: 12px;
            font-family: var(--font-mono);
            color: var(--text-secondary);
            background: var(--bg-base);
            border: 1px solid var(--border);
            padding: 2px 6px;
            border-radius: var(--radius-xs);
        }}

        .actions-col {{
            display: flex;
            align-items: center;
            gap: 8px;
            flex-shrink: 0;
        }}

        .btn-del:hover {{
            color: var(--error);
            background: var(--error-dim);
        }}

        .empty-state {{
            padding: 48px 24px;
            text-align: center;
            display: flex;
            flex-direction: column;
            align-items: center;
            gap: 8px;
        }}

        .empty-icon {{
            color: var(--text-muted);
            display: flex;
            align-items: center;
            justify-content: center;
        }}

        .empty-state h3 {{
            font-size: 14px;
            font-weight: 500;
            color: var(--text-primary);
        }}

        .empty-state p {{
            font-size: 13px;
            color: var(--text-muted);
        }}
    </style>
</head>
<body>
    <div class="top-bar">
        <div class="brand-section">
            {logo_svg}
            <h1>History</h1>
            <span class="badge num">{total_count} records</span>
        </div>

        <div class="search-box">
            {search_icon}
            <input type="text" id="history-search" class="input-text" placeholder="Search history" oninput="filterHistory(this.value)" />
        </div>

        <div class="header-actions">
            <button class="btn btn-danger btn-sm" onclick="clearAllHistory()">Clear All History</button>
        </div>
    </div>

    <div class="content-container">
        <div class="history-list" id="history-container">
            {entry_cards}
        </div>
    </div>

    <div id="toast" class="toast"></div>

    <script>
        function showToast(msg) {{
            const toast = document.getElementById('toast');
            toast.textContent = msg;
            toast.style.display = 'block';
            setTimeout(() => {{
                toast.style.display = 'none';
            }}, 2000);
        }}

        function openHistoryUrl(url) {{
            if (window.chrome && window.chrome.webview) {{
                window.chrome.webview.postMessage(JSON.stringify({{
                    action: "navigate",
                    url: url
                }}));
            }} else {{
                window.location.href = url;
            }}
        }}

        function deleteHistoryEntry(id) {{
            if (window.chrome && window.chrome.webview) {{
                window.chrome.webview.postMessage(JSON.stringify({{
                    action: "delete_history_entry",
                    id: id
                }}));
            }}
            const row = document.querySelector(`.history-row[data-id="${{id}}"]`);
            if (row) {{
                row.remove();
            }}
            showToast("Entry removed");
        }}

        function clearAllHistory() {{
            if (confirm("Are you sure you want to clear your complete browsing history?")) {{
                if (window.chrome && window.chrome.webview) {{
                    window.chrome.webview.postMessage(JSON.stringify({{
                        action: "clear_history"
                    }}));
                }}
                const container = document.getElementById('history-container');
                container.innerHTML = `
                    <div class="empty-state">
                        <h3>Browsing history cleared</h3>
                        <p>Visited webpages will appear here as you browse</p>
                    </div>
                `;
                showToast("History cleared");
            }}
        }}

        function filterHistory(query) {{
            const q = query.toLowerCase().trim();
            const rows = document.querySelectorAll('.history-row');
            rows.forEach(r => {{
                const text = r.getAttribute('data-search') || '';
                if (!q || text.includes(q)) {{
                    r.style.display = 'flex';
                }} else {{
                    r.style.display = 'none';
                }}
            }});
        }}
    </script>
</body>
</html>"###,
            shared_css = shared_css,
            total_count = total_count,
            logo_svg = logo_svg,
            search_icon = search_icon,
            entry_cards = entry_cards,
        )
    }
}

fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn extract_domain(url: &str) -> String {
    if let Some(pos) = url.find("://") {
        let rest = &url[pos + 3..];
        let domain = match rest.find('/') {
            Some(end) => &rest[..end],
            None => rest,
        };
        domain.to_string()
    } else {
        url.to_string()
    }
}

fn format_timestamp(ts: i64) -> String {
    if ts == 0 {
        return "Unknown".to_string();
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64;
    let diff = now - ts;
    if diff < 60 {
        "Just now".to_string()
    } else if diff < 3600 {
        format!("{}m ago", diff / 60)
    } else if diff < 86400 {
        format!("{}h ago", diff / 3600)
    } else {
        format!("{}d ago", diff / 86400)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_render_history_html() {
        let entries = vec![
            HistoryEntry {
                id: 1,
                url: "https://www.youtube.com".to_string(),
                title: "YouTube".to_string(),
                visit_time: 1700000000,
                visit_count: 5,
                typed_count: 2,
            },
        ];

        let html = HistoryUi::render_html(&entries);
        assert!(html.contains("YouTube"));
        assert!(html.contains("5 visits"));
        assert!(html.contains("openHistoryUrl"));
        assert!(html.contains("deleteHistoryEntry"));
        assert!(html.contains("clearAllHistory"));
    }
}
