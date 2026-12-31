use crate::storage::bookmarks::BookmarkEntry;
use crate::ui::design_system::DesignTokens;
use crate::ui::icons::LucideIcon;

pub struct BookmarksUi;

impl BookmarksUi {
    pub fn render_html(bookmarks: &[BookmarkEntry]) -> String {
        let shared_css = DesignTokens::shared_css(DesignTokens::current_is_dark());
        let logo_svg = crate::ui::branding::BrandIdentity::monogram_svg(24);
        let globe_icon = LucideIcon::Globe.to_svg(16, 1.5, "currentColor");
        let trash_icon = LucideIcon::Trash2.to_svg(16, 1.5, "currentColor");
        let search_icon = LucideIcon::Search.to_svg(16, 1.5, "currentColor");
        let empty_icon = LucideIcon::Bookmark.to_svg(16, 1.5, "currentColor");
        let mut folders=String::new();
        let mut bar=String::new();
        for b in bookmarks{
            let name=escape_html(&b.title);
            if b.is_folder{
                folders.push_str(&format!(r#"<option value="{}">{name}</option>"#,b.id));
            }else if b.parent_id.is_none(){
                bar.push_str(&format!(r#"<button class="btn btn-sm" data-url="{}" onclick="openBookmark(this.dataset.url)">{name}</button>"#,escape_html(&b.url)));
            }
        }
        let mut bookmark_cards = String::new();
        let total_count = bookmarks.len();

        if bookmarks.is_empty() {
            bookmark_cards.push_str(&format!(
                r###"
                <div class="empty-state">
                    <div class="empty-icon">{empty_icon}</div>
                    <h3>No bookmarks saved</h3>
                    <p>Select Add Bookmark above or press Ctrl+D to save sites</p>
                </div>
            "###
            ));
        } else {
            for bm in bookmarks.iter().filter(|b|!b.is_folder) {
                let escaped_title = escape_html(&bm.title);
                let escaped_url = escape_html(&bm.url);
                let domain = extract_domain(&bm.url);
                let escaped_domain = escape_html(&domain);

                bookmark_cards.push_str(&format!(
                    r###"
                    <div class="bookmark-row" data-parent="{parent}" data-id="{id}" data-search="{search_term}">
                        <input type="checkbox" aria-label="Select {escaped_title}" class="mark"><div class="icon-col">{globe_icon}</div>
                        <div class="info-col">
                            <div class="title-text" data-url="{escaped_url}" onclick="openBookmark(this.dataset.url)" title="{escaped_title}">{escaped_title}</div>
                            <div class="url-text">{escaped_domain}</div>
                        </div>
                        <div class="actions-col">
                            <button class="btn btn-sm" data-url="{escaped_url}" onclick="openBookmark(this.dataset.url)" title="Open in active tab">
                                Open
                            </button>
                            <button class="btn btn-sm" onclick="editBookmark({id})">Edit</button>
                            <button class="btn-icon btn-del" onclick="deleteBookmark({id})" title="Delete bookmark">
                                {trash_icon}
                            </button>
                        </div>
                    </div>
                    "###,
                    parent=bm.parent_id.unwrap_or(0),id = bm.id,
                    escaped_title = escaped_title,
                    escaped_url = escaped_url,
                    escaped_domain = escaped_domain,
                    globe_icon = globe_icon,
                    trash_icon = trash_icon,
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
    <title>Bookmarks - Nexora</title>
    <style>
        {shared_css}

        body {{
            min-height: 100vh;
            display: flex;
            flex-direction: column;
        }}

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

        .content-container {{
            flex: 1;
            padding: 24px 32px 64px 32px;
            max-width: 900px;
            width: 100%;
            margin: 0 auto;
        }}

        /* Inline Add Card */
        .add-card {{
            background: var(--bg-surface);
            border: 1px solid var(--border);
            border-radius: var(--radius-lg);
            padding: 20px 24px;
            margin-bottom: 20px;
            display: none;
        }}

        .add-card.active {{
            display: block;
        }}

        .add-card h3 {{
            font-size: 14px;
            font-weight: 500;
            margin-bottom: 12px;
            color: var(--text-primary);
        }}

        .form-row {{
            display: flex;
            gap: 12px;
            margin-bottom: 16px;
        }}

        .bookmarks-list {{
            background: var(--bg-surface);
            border: 1px solid var(--border);
            border-radius: var(--radius-lg);
            overflow: hidden;
        }}

        .bookmark-row {{
            display: flex;
            align-items: center;
            padding: 12px 20px;
            border-bottom: 1px solid var(--border-subtle);
            transition: background-color 150ms var(--ease-out);
            gap: 12px;
        }}

        .bookmark-row:last-child {{
            border-bottom: none;
        }}

        .bookmark-row:hover {{
            background: var(--bg-card-hover);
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

        .url-text {{
            font-size: 12px;
            color: var(--text-muted);
            margin-top: 2px;
            white-space: nowrap;
            overflow: hidden;
            text-overflow: ellipsis;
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
            <h1>Bookmarks</h1>
            <span class="badge num">{total_count} saved</span>
        </div>

        <div class="search-box">
            {search_icon}
            <input type="text" id="bm-search" class="input-text" placeholder="Search bookmarks" oninput="filterBookmarks(this.value)" />
        </div>

        <div class="header-actions">
            <button class="btn btn-primary btn-sm" onclick="toggleAddForm()">Add Bookmark</button>
        </div>
    </div>

    <div class="content-container">
        <nav aria-label="Bookmarks bar" style="display:flex;overflow:auto;gap:6px;margin-bottom:16px">{bar}</nav>
        <select class="input-text" id="folder" onchange="filterBookmarks(document.getElementById('bm-search').value)"><option value="">All folders</option><option value="0">Top level</option>{folders}</select>
        <input id="folder-name" maxlength="100" class="input-text" placeholder="New folder">
        <button class="btn" onclick="createFolder()">Create folder</button>
        <button class="btn" onclick="folderAction('rename_folder')">Rename selected folder</button>
        <button class="btn" onclick="folderAction('empty_folder')">Delete empty folder</button>
        <div style="display:flex;align-items:center;gap:8px;margin:16px 0;flex-wrap:wrap">
         <select class="input-text" style="width:auto" aria-label="Order" onchange="sortLinks(this.value)"><option value="saved">Saved order</option><option value="name">Name</option><option value="recent">Newest</option></select>
         <label><input type="checkbox" id="repeated" onchange="filterBookmarks(document.getElementById('bm-search').value)"> Duplicate URLs</label>
         <select id="destination" class="input-text" style="width:auto" aria-label="Move destination"><option value="0">Top level</option>{folders}</select>
         <button class="btn" onclick="moveLinks()">Move selected</button>
        </div>
        <p>New bookmarks go into the selected folder. Ctrl+Shift+B opens bookmark shortcuts and profile transfer.</p>
        <!-- Add Bookmark Form -->
        <div class="add-card" id="add-form">
            <h3>Add bookmark</h3>
            <div class="form-row">
                <input type="text" id="new-title" class="input-text" placeholder="Name" />
                <input type="text" id="new-url" class="input-text" placeholder="https://example.com" />
            </div>
            <div style="display: flex; gap: 8px; justify-content: flex-end;">
                <button class="btn btn-ghost btn-sm" onclick="toggleAddForm()">Cancel</button>
                <button class="btn btn-primary btn-sm" onclick="submitBookmark()">Save</button>
            </div>
        </div>

        <div class="bookmarks-list" id="bookmarks-container">
            {bookmark_cards}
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

        function openBookmark(url) {{
            if (window.chrome && window.chrome.webview) {{
                window.chrome.webview.postMessage(JSON.stringify({{
                    action: "navigate",
                    url: url
                }}));
            }} else {{
                window.location.href = url;
            }}
        }}

        function deleteBookmark(id) {{
            if (window.chrome && window.chrome.webview) {{
                window.chrome.webview.postMessage(JSON.stringify({{
                    action: "delete_bookmark",
                    id: id
                }}));
            }}
        }}

        let editId=0;
        function editBookmark(id) {{
            const row=document.querySelector('.bookmark-row[data-id="'+id+'"]');
            const title=row.querySelector('.title-text');
            editId=id;
            document.getElementById('new-title').value=title.textContent;
            document.getElementById('new-url').value=title.dataset.url;
            document.getElementById('folder').value=row.dataset.parent;
            document.getElementById('add-form').classList.add('active');
            document.getElementById('new-title').focus();
        }}
        function toggleAddForm() {{
            editId=0;
            document.getElementById('new-title').value='';
            document.getElementById('new-url').value='';
            const form = document.getElementById('add-form');
            form.classList.toggle('active');
            if (form.classList.contains('active')) {{
                document.getElementById('new-title').focus();
            }}
        }}

        function createFolder() {{
            const name=document.getElementById('folder-name').value.trim();
            if(name) window.chrome.webview.postMessage(JSON.stringify({{action:"create_folder",title:name}}));
        }}
        function submitBookmark() {{
            const title = document.getElementById('new-title').value.trim();
            let url = document.getElementById('new-url').value.trim();

            if (!title || !url) {{
                alert("Please provide both a title and a valid URL.");
                return;
            }}

            if (!url.startsWith('http://') && !url.startsWith('https://') && !url.startsWith('nexora://')) {{
                url = 'https://' + url;
            }}

            if (window.chrome && window.chrome.webview) {{
                window.chrome.webview.postMessage(JSON.stringify({{
                    action: editId?"edit_bookmark":"add_bookmark", value:editId,id:Number(document.getElementById("folder").value),
                    title: title,
                    url: url
                }}));
            }}



        }}

        const allLinks=Array.from(document.querySelectorAll('.bookmark-row'));
        const frequencies=new Map();
        for(const link of allLinks){{
          const address=link.querySelector('.title-text').dataset.url;
          frequencies.set(address,(frequencies.get(address)||0)+1);
        }}
        function sortLinks(key){{
          const ordered=allLinks.slice();
          if(key==='name')ordered.sort((a,b)=>a.querySelector('.title-text').textContent.localeCompare(b.querySelector('.title-text').textContent));
          if(key==='recent')ordered.sort((a,b)=>b.dataset.id-a.dataset.id);
          for(const link of ordered)document.getElementById('bookmarks-container').appendChild(link);
        }}
        function folderAction(action){{
          const id=Number(document.getElementById('folder').value);
          const title=document.getElementById('folder-name').value.trim();
          if(!id)return showToast('Choose a folder first');
          if(action==='rename_folder'&&!title)return showToast('Enter a new name in the folder field');
          if(action==='empty_folder'&&!confirm('Delete this empty folder?'))return;
          window.chrome.webview.postMessage(JSON.stringify({{action,id,title}}));
        }}
        function moveLinks(){{
          const value=allLinks.filter(r=>r.style.display!=='none'&&r.querySelector('.mark').checked).map(r=>Number(r.dataset.id));
          if(!value.length||value.length>500)return showToast('Select 1 to 500 visible bookmarks');
          window.chrome.webview.postMessage(JSON.stringify({{action:'move_links',id:Number(document.getElementById('destination').value),value}}));
        }}
        function filterBookmarks(query) {{
            const q = query.toLowerCase().trim();
            const rows = document.querySelectorAll('.bookmark-row');
            rows.forEach(r => {{
                const text = r.getAttribute('data-search') || '';
                const folder=document.getElementById("folder").value; if ((!document.getElementById("repeated").checked||frequencies.get(r.querySelector(".title-text").dataset.url)>1)&&(!folder||r.dataset.parent===folder)&&(!q||text.includes(q))) {{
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
            bookmark_cards = bookmark_cards,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_render_bookmarks_html() {
        let items = vec![
            BookmarkEntry {
                id: 1,
                parent_id: None,
                title: "YouTube".to_string(),
                url: "https://www.youtube.com".to_string(),
                is_folder: false,
                position: 0,
                created_at: 1700000000,
            },
            BookmarkEntry {
                id: 2,
                parent_id: None,
                title: "GitHub".to_string(),
                url: "https://github.com".to_string(),
                is_folder: false,
                position: 1,
                created_at: 1700000001,
            },
        ];

        let html = BookmarksUi::render_html(&items);
        assert!(html.contains("YouTube"));
        assert!(html.contains("GitHub"));
        assert!(html.contains("2 saved"));
        assert!(html.contains("openBookmark"));
        assert!(html.contains("deleteBookmark"));
    }
}
