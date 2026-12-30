use crate::app::config::NexoraConfig;
use crate::storage::bookmarks::BookmarkEntry;
use crate::ui::design_system::DesignTokens;
use crate::ui::icons::LucideIcon;

pub struct HomeUi;

impl HomeUi {
    /// Renders the start page for `nexora://home` and `nexora://newtab`.
    pub fn render_html(config: &NexoraConfig, bookmarks: &[BookmarkEntry]) -> String {
        let version = env!("CARGO_PKG_VERSION");
        let default_engine = &config.default_search_engine;
        let is_dark = DesignTokens::is_dark_for_theme(config.theme);
        // Servo needs an explicit stroke to paint these icons in dark mode.
        let icon_ink = if is_dark { "#B7B7BD" } else { "#565961" };

        let search_icon_svg = LucideIcon::Search.to_svg(16, 1.5, "#53575C");
        let plus_icon_svg = LucideIcon::Plus.to_svg(16, 1.5, icon_ink);
        let bookmark_icon_svg = LucideIcon::Bookmark.to_svg(16, 1.5, icon_ink);
        let settings_icon_svg = LucideIcon::Settings.to_svg(16, 1.5, "#FFFFFF");
        let history_icon_svg = LucideIcon::History.to_svg(16, 1.5, "#FFFFFF");
        let diagnostics_icon_svg = LucideIcon::Cpu.to_svg(16, 1.5, icon_ink);
        let arrow_right_svg = LucideIcon::ArrowRight.to_svg(16, 1.5, "#FFFFFF");
        let close_icon_svg = LucideIcon::X.to_svg(16, 1.5, icon_ink);
        let logo_svg = crate::ui::branding::BrandIdentity::monogram_svg(32);
        let shared_css = DesignTokens::shared_css(is_dark);
        let color_scheme = if is_dark { "dark" } else { "light" };
        let widgets=include_str!("widgets.html");
        let prefs=config.home_layout.to_string().replace('<',"\\u003c").replace('>',"\\u003e");
        let home_css = include_str!("home.css");
        let shortcut_css = include_str!("shortcut_icons.css");
        // Cropped display of NASA, ESA, CSA and STScI's NIRCam image of NGC 3324.
        let wallpaper = include_str!("../../assets/branding/carina_b64.txt");

        let engine_short = match config.streaming_engine_mode {
            crate::app::config::StreamingEngineMode::Standard => "Standard (WebView2)",
            crate::app::config::StreamingEngineMode::Ultralight => "Ultralight (WebKit)",
            crate::app::config::StreamingEngineMode::Servo => "Servo (Rust)",
        };
        let shield_status = if config.ad_block_enabled && config.tracker_protection_enabled {
            "Shield: AdBlock + Tracker"
        } else if config.ad_block_enabled {
            "Shield: AdBlock"
        } else if config.tracker_protection_enabled {
            "Shield: Tracker"
        } else {
            "Shield: Off"
        };
        let suspend_status = if config.smart_suspension {
            format!("Suspend: {}m", config.suspension_timeout_minutes)
        } else {
            "Suspend: Off".to_string()
        };

        let autofocus=if config.setup_pending{""}else{"autofocus"};
        let welcome=if config.setup_pending{include_str!("welcome.html").replace("__LOGO__",&logo_svg)}else{String::new()};
        // Pre-render up to 8 user bookmarks
        let mut bookmarks_html = String::new();
        if bookmarks.is_empty() {
            bookmarks_html.push_str(&format!(
                r#"
                <div class="empty-state">
                    <div class="empty-icon">{bookmark_icon_svg}</div>
                    <div><div class="empty-text">No bookmarks yet</div>
                    <div class="empty-subtext">Press Ctrl+D on a page to save it here.</div></div>
                </div>
            "#
            ));
        } else {
            bookmarks_html.push_str("<div class=\"bookmarks-grid\">");
            for bm in bookmarks.iter().filter(|b|!b.is_folder).take(8) {
                let esc_title = html_escape(&bm.title);
                let esc_url = html_escape(&bm.url);
                let domain = extract_domain(&bm.url);
                let esc_domain = html_escape(&domain);
                let initial = domain.chars().next().unwrap_or('B').to_ascii_uppercase();

                bookmarks_html.push_str(&format!(
                    r###"
                    <button class="bookmark-card" data-url="{esc_url}" onclick="openUrl(this.dataset.url)" title="{esc_title}">
                        <div class="site-avatar">{initial}</div>
                        <div class="site-details">
                            <div class="site-title">{esc_title}</div>
                            <div class="site-domain">{esc_domain}</div>
                        </div>
                    </button>
                    "###,
                    esc_url = esc_url,
                    esc_title = esc_title,
                    esc_domain = esc_domain,
                    initial = html_escape(&initial.to_string()),
                ));
            }
            bookmarks_html.push_str("</div>");
        }

        format!(
            r###"<!DOCTYPE html>
<html lang="en" style="color-scheme: {color_scheme}">
<head>
    <meta charset="UTF-8">
    <meta name="viewport" content="width=device-width, initial-scale=1.0">
    <title>Nexora Home</title>
    <style>
        {shared_css}

        {home_css}
        {shortcut_css}

        /* Modal Dialog */
        .modal-overlay {{
            position: fixed;
            top: 0;
            left: 0;
            right: 0;
            bottom: 0;
            background: rgba(0, 0, 0, 0.65);
            display: none;
            align-items: center;
            justify-content: center;
            z-index: 100;
        }}

        .modal-box {{
            width: 100%;
            max-width: 400px;
            background: var(--bg-surface);
            border: 1px solid var(--border-strong);
            border-radius: var(--radius-panel);
            padding: 24px;
            display: flex;
            flex-direction: column;
            gap: 16px;
        }}

        .modal-header {{
            display: flex;
            align-items: center;
            justify-content: space-between;
        }}

        .modal-title {{
            font-size: 16px;
            font-weight: 500;
            color: var(--text-primary);
        }}

        .modal-footer {{
            display: flex;
            justify-content: flex-end;
            gap: 8px;
            margin-top: 8px;
        }}
    </style>
</head>
<body>
    {welcome}
    <header class="sky">
        <img class="sky-photo" src="data:image/jpeg;base64,{wallpaper}" alt="" />
        <div class="sky-shade"></div>
        <div class="shell">
            <div class="masthead">
                <h1 class="wordmark">{logo_svg} Nexora</h1>
                <nav class="mast-nav" aria-label="Browser tools">
                    <button onclick="openUrl('nexora://history')" title="History">{history_icon_svg} History</button>
                    <button onclick="openUrl('nexora://settings')" title="Settings">{settings_icon_svg} Settings</button>
                </nav>
            </div>
            <div class="start">
                <div class="clock" id="home-clock"></div>
                <div class="home-date" id="home-date"></div>
                <button class="btn btn-ghost" type="button" onclick="window.chrome.webview.postMessage(JSON.stringify({{action:'local_search'}}))">Search tabs, bookmarks and history</button>
                <form class="search-box" onsubmit="event.preventDefault(); performSearch()" role="search">
                    {search_icon_svg}
                    <input id="search-input" class="search-input" aria-label="Search the web or type a URL"
                        placeholder="Search the web or type a URL" autocomplete="off" {autofocus} />
                    <select id="engine-select" class="engine-select" aria-label="Search engine">
                        <option value="Google" {google_sel}>Google</option>
                        <option value="DuckDuckGo" {ddg_sel}>DuckDuckGo</option>
                        <option value="Bing" {bing_sel}>Bing</option>
                        <option value="Brave" {brave_sel}>Brave</option>
                    </select>
                    <button class="search-submit-btn" type="submit" aria-label="Search">{arrow_right_svg}</button>
                </form>
            </div>
            <button class="credit" title="Carina Nebula photograph by NASA, ESA, CSA and STScI"
                onclick="openUrl('https://science.nasa.gov/asset/webb/cosmic-cliffs-in-the-carina-nebula-nircam-image/')">Carina Nebula · Webb</button>
        </div>
    </header>
    <main class="shell library">
        <label id="aim" hidden>Daily focus<input id="goal" maxlength="140" placeholder="What matters today?"></label>
        <div id="quick">
            <div class="section-header">
                <h2 class="section-heading">Quick Access</h2><select aria-label="Shortcut folder" id="folders" onchange="renderShortcuts()"></select>
                <button id="add-shortcut" class="section-action" onclick="showAddShortcutModal()">
                    {plus_icon_svg} Add shortcut
                </button>
            </div>
            <div class="shortcuts-grid" id="shortcuts-grid"></div>
        </div>

        <!-- Saved Bookmarks -->
        <section class="bookmark-section">
            <div class="section-header">
                <h2 class="section-heading">Bookmarks</h2>
                <button class="section-action" onclick="openUrl('nexora://bookmarks')">
                    Manage
                </button>
            </div>
            {bookmarks_html}
        </section>
        <footer class="home-footer">
            <div class="runtime-strip" aria-label="Browser configuration">
                <button class="runtime-item" onclick="openUrl('nexora://settings')">{engine_short}</button>
                <button class="runtime-item" onclick="openUrl('nexora://settings')">{shield_status}</button>
                <button class="runtime-item" onclick="openUrl('nexora://diagnostics')">{diagnostics_icon_svg} {suspend_status}</button>
            </div>
            <span class="version">v{version}</span>
        </footer>
    </main>

    <!-- Add Shortcut Modal -->
    <div class="modal-overlay" id="shortcut-modal">
        <div class="modal-box" role="dialog" aria-modal="true" aria-labelledby="shortcut-heading">
            <div class="modal-header">
                <div class="modal-title" id="shortcut-heading">Add shortcut</div>
                <button class="btn-icon" onclick="hideAddShortcutModal()" title="Close">{close_icon_svg}</button>
            </div>
            <div style="display:flex; flex-direction:column; gap:12px;">
                <div>
                    <label for="modal-name" style="font-size:12px; color:var(--text-secondary); display:block; margin-bottom:4px;">Name</label>
                    <input type="text" id="modal-name" class="input-text" placeholder="YouTube" />
                </div>
                <div>
                    <label for="modal-url" style="font-size:12px; color:var(--text-secondary); display:block; margin-bottom:4px;">Address</label>
                    <input type="text" id="modal-url" class="input-text" placeholder="https://www.youtube.com" />
                </div>
            </div>
            <div class="modal-footer">
                <button class="btn btn-ghost" onclick="hideAddShortcutModal()">Cancel</button>
                <button class="btn btn-primary" onclick="saveNewShortcut()">Add</button>
            </div>
        </div>
    </div>

    <script>
        function openUrl(url) {{
            if (window.chrome && window.chrome.webview) {{
                window.chrome.webview.postMessage(JSON.stringify({{
                    action: "navigate",
                    url: url
                }}));
            }} else {{
                window.location.href = url;
            }}
        }}

        let prefs={prefs} || {{}};
        function savePrefs() {{
            window.chrome?.webview?.postMessage(JSON.stringify({{action:'home_layout',value:prefs}}));
        }}
        function updateDate() {{
            const now = new Date();
            const options = {{ weekday: 'long', month: 'long', day: 'numeric' }};
            document.getElementById('home-date').textContent = now.toLocaleDateString(undefined, options);
        }}
        function updateClock() {{
            const now = new Date();
            document.getElementById('home-clock').textContent = now.toLocaleTimeString([], {{ hour: '2-digit', minute: '2-digit', hour12: prefs.timeStyle===1 }});
            updateDate();
            setTimeout(updateClock, (60 - now.getSeconds()) * 1000);
        }}
        updateClock();

        function performSearch() {{
            const input = document.getElementById('search-input');
            const query = input.value.trim();
            if (!query) return;

            if (query.startsWith('http://') || query.startsWith('https://') || query.startsWith('nexora://')) {{
                openUrl(query);
                return;
            }}
            if (query.includes('.') && !query.includes(' ') && query.length >= 4) {{
                openUrl('https://' + query);
                return;
            }}
            if (query === 'localhost' || query.startsWith('localhost:')) {{
                openUrl('http://' + query);
                return;
            }}

            const engine = document.getElementById('engine-select').value;
            let searchUrl = '';
            if (engine === 'DuckDuckGo') {{
                searchUrl = 'https://duckduckgo.com/?q=' + encodeURIComponent(query);
            }} else if (engine === 'Bing') {{
                searchUrl = 'https://www.bing.com/search?q=' + encodeURIComponent(query);
            }} else if (engine === 'Brave') {{
                searchUrl = 'https://search.brave.com/search?q=' + encodeURIComponent(query);
            }} else {{
                searchUrl = 'https://www.google.com/search?q=' + encodeURIComponent(query);
            }}
            openUrl(searchUrl);
        }}

        const DEFAULT_SHORTCUTS = [
            {{ name: "YouTube", url: "https://www.youtube.com", initial: "YT" }},
            {{ name: "Twitch", url: "https://www.twitch.tv", initial: "TW" }},
            {{ name: "GitHub", url: "https://github.com", initial: "GH" }},
            {{ name: "Reddit", url: "https://www.reddit.com", initial: "RD" }},
            {{ name: "Wikipedia", url: "https://www.wikipedia.org", initial: "W" }},
            {{ name: "X", url: "https://x.com", initial: "X" }},
        ];

        function getShortcuts() {{
            if (Array.isArray(prefs.links)) return prefs.links;
            try {{
                const saved = localStorage.getItem('nexora_shortcuts');
                return saved ? JSON.parse(saved) : DEFAULT_SHORTCUTS;
            }} catch (e) {{
                return DEFAULT_SHORTCUTS;
            }}
        }}

        function renderShortcuts() {{
            const grid = document.getElementById('shortcuts-grid');
            grid.innerHTML = '';
            const list = getShortcuts();
            const folders=document.getElementById('folders'),filter=folders.value;
            folders.textContent='';
            for(const f of new Set(['',...list.map(s=>s.folder||'')])){{
                const opt=document.createElement('option');opt.value=f;opt.textContent=f||'All shortcuts';folders.appendChild(opt);
            }}
            folders.value=filter;
            list.forEach((s, idx) => {{
                if(folders.value && s.folder!==folders.value)return;
                const tile = document.createElement('div');
                tile.className = 'shortcut-tile';
                tile.title = s.name + ' (' + s.url + ')';
                const open = document.createElement('button');
                open.className = 'shortcut-open';
                open.onclick = () => openUrl(s.url);

                const icon = document.createElement('span');
                icon.className = 'shortcut-icon-box';
                icon.setAttribute('aria-hidden', 'true');
                try {{
                    const host = new URL(s.url).hostname.toLowerCase().replace(/^www\./, '');
                    const brands = {{ 'youtube.com':'youtube', 'twitch.tv':'twitch', 'github.com':'github', 'reddit.com':'reddit', 'wikipedia.org':'wikipedia', 'x.com':'x' }};
                    if (Object.prototype.hasOwnProperty.call(brands, host)) icon.dataset.brand = brands[host];
                }} catch (_) {{}}
                if (!icon.dataset.brand) icon.textContent = s.initial || s.name.slice(0, 2).toUpperCase();
                const name = document.createElement('span');
                name.className = 'shortcut-name';
                name.textContent = s.name;
                open.appendChild(icon);
                open.appendChild(name);
                const remove = document.createElement('button');
                remove.className = 'shortcut-delete-btn';
                remove.title = 'Remove ' + s.name;
                remove.setAttribute('aria-label', remove.title);
                remove.textContent = '×';
                remove.onclick = () => removeShortcut(idx);
                tile.appendChild(open);
                tile.appendChild(remove);
                const folder=document.createElement('button');
                folder.className='shortcut-delete-btn';folder.style.left='3px';folder.style.right='auto';folder.title='Move to folder';folder.textContent='…';
                folder.onclick=()=>{{
                    const name=prompt('Folder name (leave empty to ungroup)',s.folder||'');
                    if(name===null)return;
                    s.folder=name.trim().slice(0,30);prefs.links=list;savePrefs();renderShortcuts();
                }};
                tile.appendChild(folder);tile.draggable=true;
                tile.ondragstart=e=>{{e.dataTransfer.setData('text/plain',String(idx));tile.classList.add('dragging')}};
                tile.ondragend=()=>tile.classList.remove('dragging');
                tile.ondragover=e=>e.preventDefault();
                tile.ondrop=e=>{{
                    e.preventDefault();const from=Number(e.dataTransfer.getData('text/plain'));
                    if(!grid.querySelector('.dragging')||!list[from])return;
                    list.splice(idx,0,list.splice(from,1)[0]);prefs.links=list;savePrefs();renderShortcuts();
                }};
                grid.appendChild(tile);
            }});
        }}

        function removeShortcut(idx) {{
            const list = getShortcuts();
            list.splice(idx, 1);
            prefs.links=list;savePrefs();
            renderShortcuts();
        }}

        function showAddShortcutModal() {{
            document.getElementById('shortcut-modal').style.display = 'flex';
            document.getElementById('modal-name').focus();
        }}

        function hideAddShortcutModal() {{
            document.getElementById('shortcut-modal').style.display = 'none';
            document.getElementById('modal-name').value = '';
            document.getElementById('modal-url').value = '';
            document.getElementById('add-shortcut').focus();
        }}

        function saveNewShortcut() {{
            const name = document.getElementById('modal-name').value.trim();
            let url = document.getElementById('modal-url').value.trim();
            if (!name || !url) return;
            if (!url.startsWith('http://') && !url.startsWith('https://')) {{
                url = 'https://' + url;
            }}
            const initial = name.slice(0, 2).toUpperCase();
            const list = getShortcuts();
            list.push({{ name, url, initial }});
            prefs.links=list;savePrefs();
            hideAddShortcutModal();
            renderShortcuts();
        }}

        document.addEventListener('keydown', e => {{
            const modal = document.getElementById('shortcut-modal');
            if (modal.style.display !== 'flex') return;
            if (e.key === 'Escape') hideAddShortcutModal();
            if (e.key === 'Tab') {{
                const fields = modal.querySelectorAll('button:not(:disabled),input:not(:disabled)');
                const first = fields[0], last = fields[fields.length - 1];
                if (document.activeElement === (e.shiftKey ? first : last)) {{
                    e.preventDefault();
                    (e.shiftKey ? last : first).focus();
                }}
            }}
        }});
        renderShortcuts();
    </script>
    {widgets}
</body>
</html>
            "###,
            shared_css = shared_css,
            version = version,
            search_icon_svg = search_icon_svg,
            plus_icon_svg = plus_icon_svg,
            settings_icon_svg = settings_icon_svg,
            history_icon_svg = history_icon_svg,
            diagnostics_icon_svg = diagnostics_icon_svg,
            arrow_right_svg = arrow_right_svg,
            close_icon_svg = close_icon_svg,
            google_sel = if default_engine == "Google" { "selected" } else { "" },
            ddg_sel = if default_engine == "DuckDuckGo" { "selected" } else { "" },
            bing_sel = if default_engine == "Bing" { "selected" } else { "" },
            brave_sel = if default_engine == "Brave" { "selected" } else { "" },
            engine_short = engine_short,
            shield_status = shield_status,
            suspend_status = suspend_status,
            logo_svg = logo_svg,
            bookmarks_html = bookmarks_html,
        )
    }
}

fn html_escape(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn extract_domain(url: &str) -> String {
    let clean = url.trim();
    if let Some(idx) = clean.find("://") {
        let after_scheme = &clean[idx + 3..];
        let host = after_scheme.split('/').next().unwrap_or(after_scheme);
        host.trim_start_matches("www.").to_string()
    } else {
        clean.split('/').next().unwrap_or(clean).to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_render_home_html() {
        let config = NexoraConfig::default();
        let bookmarks = Vec::new();
        let html = HomeUi::render_html(&config, &bookmarks);
        assert!(html.contains("<!DOCTYPE html>"));
        assert!(html.contains("Nexora Home"));
        assert!(html.contains("Search the web or type a URL"));
        assert!(html.contains("Quick Access"));
        assert!(!html.contains("Commander"), "AI clichés like 'Commander' must be removed");
        assert!(!html.contains("D3D11 NVDEC Status"), "Fake status badges must be removed");
    }
}
