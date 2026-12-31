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
                let state=item.state.as_str();
                let bytes=item.total_bytes.max(item.received_bytes).max(0);
                let source=url::Url::parse(&item.url).ok().and_then(|u|u.host_str().map(html_escape)).unwrap_or_default();
                let eta=if item.state==DownloadState::InProgress && item.speed_mb_s>0. && item.total_bytes>item.received_bytes {
                    let seconds=((item.total_bytes-item.received_bytes) as f64/1048576./item.speed_mb_s).ceil() as u64;
                    format!(" · ~{}m {}s left",seconds/60,seconds%60)
                }else{String::new()};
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
                let category=match item.file_name.rsplit('.').next().unwrap_or("").to_ascii_lowercase().as_str(){
 "png"|"jpeg"|"jpg"|"gif"|"webp"|"svg"=>"Images","mkv"|"mp3"|"mp4"|"wav"|"webm"|"m4a"=>"Media","pdf"|"docx"|"txt"|"csv"|"xlsx"=>"Documents","7z"|"zip"|"rar"|"gz"=>"Archives","exe"|"msi"|"msix"=>"Apps",_=>"Other"};
 let duplicate=if bytes>0 && downloads.iter().any(|b|b.id<item.id&&b.state==DownloadState::Completed&&b.received_bytes==bytes&&b.file_name.eq_ignore_ascii_case(&item.file_name)){" · Possible duplicate"}else{""};
 let escaped_name = html_escape(&item.file_name);
                let escaped_path = html_escape(&item.file_path.to_string_lossy());

                rows.push_str(&format!(
                    r###"<div class="download-card" data-category="{category}" data-id="{id}" data-state="{state}" data-bytes="{bytes}">
                        <div class="card-icon">{download_icon}</div>
                        <div class="card-info">
                            <div class="file-name" title="{escaped_path}">{escaped_name}</div>
                            <div class="file-meta num">
                                <span>{}</span>
                                <span>{status_text}{eta}</span><span>{source}</span><span>{category}{duplicate}</span>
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
        .tools {{ display:flex; gap:10px; flex-wrap:wrap; align-items:center; margin:14px 0 }}
        .tools select {{ padding:8px; color:inherit; background:Canvas; border:1px solid #888; border-radius:6px; color-scheme:light dark }}
        .file-meta {{ flex-wrap:wrap }}
        .download-card {{ flex-wrap:wrap }}
        :focus-visible {{ outline:2px solid currentColor; outline-offset:3px }}
    </style>
</head>
<body>
    <div class="header">
        <div class="title">{download_icon} Downloads</div>
        {controls}
    </div>
    <div style="padding:12px 24px">
        <input type="search" aria-label="Search downloads" placeholder="Search downloads" oninput="filterTransfers()" style="padding:10px;width:100%;background:transparent;color:inherit;border:1px solid #777;border-radius:8px">
        <div class="tools">
          <select aria-label="Category" id="category" onchange="filterTransfers()"><option value="">All files</option><option>Documents</option><option>Images</option><option>Media</option><option>Archives</option><option>Apps</option><option>Other</option></select>
          <select aria-label="Concurrent downloads" id="slots" onchange="transfer(0,'slots'+this.value)"><option value="0">Parallel · Unlimited</option><option value="1">One at a time</option><option value="2">2 at a time</option><option value="4">4 at a time</option></select>
          <select aria-label="Speed per download" id="rate" onchange="transfer(0,'rate'+this.value)"><option value="0">Speed · Unlimited</option><option value="1">1 MiB/s</option><option value="5">5 MiB/s</option><option value="10">10 MiB/s</option></select>
          <select aria-label="Transfer status" id="state" onchange="filterTransfers()"><option value="">All transfers</option><option>In Progress</option><option>Paused</option><option>Completed</option><option>Failed</option><option>Cancelled</option></select>
          <select aria-label="Sort transfers" id="order" onchange="filterTransfers()"><option>Newest</option><option>Largest</option><option>Name</option></select>
          <button class="btn btn-sm" id="pause" onclick="bulk('pause')">Pause visible</button>
          <button class="btn btn-sm" id="resume" onclick="bulk('resume')">Resume visible</button>
          <output aria-live="polite" id="summary"></output>
        </div>
        <p>{support}</p>
    </div>
    <div class="download-list">
        {rows}
    </div>
    <script>
        const byId=id=>document.getElementById(id);
        const cards=()=>Array.from(document.querySelectorAll('.download-card'));
        function targets(cmd){{
            return cards().filter(c=>!c.hidden && c.querySelector('button[onclick*="'+cmd+'"]') &&
                (cmd!=='resume'||c.dataset.state==='Paused'));
        }}
        function bulk(cmd){{
            for(const card of targets(cmd))transfer(Number(card.dataset.id),cmd);
        }}
        function filterTransfers(){{
            const query=document.querySelector('input').value.trim().toLowerCase(),state=byId('state').value;
            const rows=cards(), order=byId('order').value;
            rows.sort((a,b)=>order==='Name'?a.querySelector('.file-name').textContent.localeCompare(b.querySelector('.file-name').textContent):
              order==='Largest'?b.dataset.bytes-a.dataset.bytes:b.dataset.id-a.dataset.id);
            let shown=0,bytes=0;
            for(const c of rows){{
                c.hidden=!!((byId("category").value&&byId("category").value!==c.dataset.category)||(state && c.dataset.state!==state)||!c.textContent.toLowerCase().includes(query));
                c.style.display=c.hidden?'none':'';
                if(!c.hidden){{shown++;bytes+=Number(c.dataset.bytes)}}
                c.parentNode.appendChild(c);
            }}
            const summary=shown+' of '+rows.length+' · '+(bytes/1048576).toFixed(1)+' MB known';
            if(byId('summary').textContent!==summary)byId('summary').textContent=summary;
            for(const cmd of ['pause','resume']){{
                byId(cmd).hidden=!{live};
                byId(cmd).disabled=!targets(cmd).length;
            }}
        }}
        filterTransfers();
        function transfer(id,command) {{
            window.chrome?.webview?.postMessage(JSON.stringify({{ action: "download_action",id,command }}));
        }}
        function clearCompleted() {{ transfer(0,'clear'); }}
        for(const id of ['slots','rate'])byId(id).hidden=!{live};
        window.updateTransfers = (html,slots,rate) => {{
            byId('slots').value=String(slots);byId('rate').value=String(rate);
            const list = document.querySelector('.download-list');
            if (list.innerHTML !== html) {{ list.innerHTML = html; filterTransfers(); }}
        }};
        if ({live}) setInterval(() => {{
            if (!document.hidden && !document.querySelector('.card-actions:hover,.card-actions:focus-within')) transfer(0,'refresh');
        }},1000);
    </script>
</body>
</html>"###, support=if live {"Standard · Ctrl+Shift+J opens the download flyout. Resume depends on server support. Speed targets use pause and resume. Short downloads may exceed them."}else{"History only · Live controls require Standard. Private transfers are excluded."}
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
