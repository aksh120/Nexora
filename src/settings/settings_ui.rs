use crate::app::config::{NexoraConfig, ThemeMode};
use crate::ui::branding::BrandIdentity;
use crate::ui::design_system::DesignTokens;
use crate::ui::icons::LucideIcon;

pub struct SettingsUi;

impl SettingsUi {
    /// Generates the two-column settings workbench for `nexora://settings`.
    pub fn render_html(config: &NexoraConfig) -> String {
        let homepage_escaped = html_escape(&config.homepage);
        let default_engine = &config.default_search_engine;
        let theme_str = match config.theme {
            ThemeMode::System => "system",
            ThemeMode::Dark => "dark",
            ThemeMode::Light => "light",
        };
        let is_dark = DesignTokens::is_dark_for_theme(config.theme);
        // Servo needs an explicit stroke to paint these icons in dark mode.
        let icon_ink = if is_dark { "#B7B7BD" } else { "#565961" };

        let hw_accel_checked = if config.hardware_acceleration { "checked" } else { "" };
        let smart_susp_checked = if config.smart_suspension { "checked" } else { "" };
        let stats_checked=if config.local_statistics{"checked"}else{""};
        let adblock_checked = if config.ad_block_enabled { "checked" } else { "" };
        let tracker_checked = if config.tracker_protection_enabled { "checked" } else { "" };
        let vertical_tabs_checked = if config.vertical_tabs { "checked" } else { "" };
        let mem_gov_checked = if config.memory_governor.enabled { "checked" } else { "" };
        let trim_ws_checked = if config.memory_governor.auto_trim_working_set { "checked" } else { "" };
        let pressure_thresh = config.memory_governor.pressure_threshold_percent;
        let susp_timeout = config.suspension_timeout_minutes;
        let adaptive=if config.adaptive_cache{"checked"}else{""};
        let disk_cache = config.disk_cache_limit_mb;
        let media_cache = config.media_cache_limit_mb;
        let version = BrandIdentity::version();

        let custom_rules_content = crate::app::application::ApplicationPaths::resolve()
            .ok()
            .and_then(|p| std::fs::read_to_string(p.app_data_dir.join("custom_rules.txt")).ok())
            .unwrap_or_default();
        let custom_rules_escaped = html_escape(&custom_rules_content);

        let general_icon_svg = LucideIcon::Sliders.to_svg(16, 1.5, icon_ink);
        let perf_icon_svg = LucideIcon::Cpu.to_svg(16, 1.5, icon_ink);
        let privacy_icon_svg = LucideIcon::ShieldCheck.to_svg(16, 1.5, icon_ink);
        let streaming_icon_svg = LucideIcon::Layers.to_svg(16, 1.5, icon_ink);
        let video_icon_svg = LucideIcon::Volume2.to_svg(16, 1.5, icon_ink);
        let storage_icon_svg = LucideIcon::HardDrive.to_svg(16, 1.5, icon_ink);
        let about_icon_svg = LucideIcon::Info.to_svg(16, 1.5, icon_ink);
        let search_icon_svg = LucideIcon::Search.to_svg(16, 1.5, icon_ink);
        let refresh_icon_svg = LucideIcon::RefreshCw.to_svg(16, 1.5, icon_ink);
        let mail_icon_svg = LucideIcon::Mail.to_svg(16, 1.5, icon_ink);
        let close_icon_svg = LucideIcon::X.to_svg(16, 1.5, icon_ink);
        let logo_svg = BrandIdentity::monogram_svg(24);
        let shared_css = DesignTokens::shared_css(is_dark);
        let color_scheme = if is_dark { "dark" } else { "light" };
        let settings_css = include_str!("settings.css");

        let streaming_mode = config.streaming_engine_mode;
        let std_selected = streaming_mode == crate::app::config::StreamingEngineMode::Standard;
        let ultra_selected = streaming_mode == crate::app::config::StreamingEngineMode::Ultralight;
        let servo_selected = streaming_mode == crate::app::config::StreamingEngineMode::Servo;

        let std_card_cls = if std_selected { "selected" } else { "" };
        let std_radio_cls = if std_selected { "selected" } else { "" };
        let ultra_card_cls = if ultra_selected { "selected" } else { "" };
        let ultra_radio_cls = if ultra_selected { "selected" } else { "" };
        let servo_card_cls = if servo_selected { "selected" } else { "" };
        let servo_radio_cls = if servo_selected { "selected" } else { "" };
        let ultralight_ready_badge = if crate::media::ultralight_engine::UltralightEngine::resolve_runtime_paths().is_some() {
            r#"<span class="badge badge-success">Runtime Installed</span>"#
        } else {
            r#"<span class="badge badge-warning">Runtime Not Found</span>"#
        };
        let servo_ready_badge = if crate::media::servo_engine::ServoEngine::resolve_executable().is_some() {
            r#"<span class="badge badge-success">Runtime Installed</span>"#
        } else {
            r#"<span class="badge badge-warning">Runtime Not Found</span>"#
        };

        format!(
            r###"<!DOCTYPE html>
<html lang="en" style="color-scheme: {color_scheme}">
<head>
    <meta charset="UTF-8">
    <meta name="viewport" content="width=device-width, initial-scale=1.0">
    <title>Settings - Nexora</title>
    <style>
        {shared_css}

        {settings_css}
#privacy .card{{background:var(--bg-surface);border:1px solid var(--border);border-radius:12px;padding:0 18px}}
#privacy .setting-row:last-child{{border-bottom:0}}
#privacy .setting-info{{min-width:0}}
#privacy .toggle{{flex-shrink:0}}
#privacy .privacy-actions{{display:flex;gap:8px;align-items:center;flex-wrap:wrap}}
#privacy .privacy-actions .btn,#privacy .setting-row>.btn{{width:auto;flex:0 0 auto;white-space:nowrap}}
#privacy .btn-ghost{{border:1px solid var(--border);border-radius:7px}}
#privacy .setting-info .privacy-actions{{margin-top:8px}}
#privacy .filter-editor{{align-items:stretch;flex-direction:column;gap:12px}}
#privacy .filter-editor textarea{{width:100%;box-sizing:border-box;min-height:105px;padding:12px;resize:vertical;font:13px/1.55 Consolas,monospace}}
#privacy .btn-primary{{margin-left:auto}}
#privacy #counts:empty,#privacy [hidden]{{display:none!important}}
#privacy #counts{{overflow-wrap:anywhere}}
@media(max-width:710px){{#privacy .card{{padding:0 12px}}#privacy .setting-row{{gap:10px;flex-wrap:wrap}}#privacy .setting-info{{flex:1 1 175px}}}}

        #updates {{border:1px solid var(--border);border-radius:14px;padding:0 22px;margin-bottom:22px}}
#updates [hidden],#update-dot[hidden]{{display:none!important}}
.update-head,.update-body,.update-foot{{display:flex;align-items:center;gap:12px;flex-wrap:wrap}}
.update-head{{padding:20px 0;border-bottom:1px solid var(--border)}}
.update-head strong{{font-size:19px;font-weight:600}}
.update-logo{{display:flex;align-items:center;justify-content:center;width:46px;height:46px;border-radius:12px;background:var(--accent-dim)}}
.update-logo svg{{height:32px;width:32px}}
.update-head .badge{{margin-left:auto}}
.update-body{{padding:20px 0 14px}}
.update-copy{{flex:1 1 230px}}
.update-foot{{justify-content:space-between;font-size:12px;padding:8px 0 18px;color:var(--text-muted)}}
.update-foot a{{color:var(--text-secondary);text-decoration:underline;text-underline-offset:3px}}
#update-meter{{display:block;width:100%;height:6px;accent-color:var(--accent)}}
#update-title:before,#update-dot{{content:"";display:inline-block;width:8px;height:8px;border-radius:50%;background:var(--text-muted);margin-right:8px}}
#update-dot{{background:var(--accent);margin-left:auto}}
#updates[data-phase="current"] #update-title:before,#updates[data-phase="ready"] #update-title:before{{background:#38af79}}
#updates[data-phase="available"] #update-title:before{{background:var(--accent)}}
#updates[data-phase="failed"] #update-title:before,#updates[data-phase="error"] #update-title:before{{background:#ec9540}}
        .support-links {{
            display: flex;
            flex-wrap: wrap;
            gap: 8px;
            width: 100%;
        }}

        .contact-chip {{
            display: inline-flex;
            align-items: center;
            gap: 8px;
            height: 32px;
            padding: 0 12px;
            border-radius: var(--radius-sm);
            background: var(--bg-base);
            border: 1px solid var(--border);
            color: var(--text-primary);
            font-family: var(--font-mono);
            font-size: 12px;
            text-decoration: none;
            transition: background-color 150ms var(--ease-out), border-color 150ms var(--ease-out);
        }}

        .contact-chip svg {{
            color: var(--text-muted);
            flex-shrink: 0;
        }}

        .contact-chip:hover {{
            background: var(--bg-card-hover);
            border-color: var(--border-strong);
        }}

        /* Restart Modal Popup */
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
            z-index: 2000;
        }}

        .modal-overlay.active {{
            display: flex;
        }}

        .modal-card {{
            background: var(--bg-surface);
            border: 1px solid var(--border-strong);
            box-shadow: 0 16px 40px rgba(0, 0, 0, 0.5);
            border-radius: var(--radius-panel);
            width: 90%;
            max-width: 480px;
            padding: 24px;
            color: var(--text-primary);
        }}

        .modal-header {{
            display: flex;
            align-items: center;
            gap: 12px;
            margin-bottom: 16px;
        }}

        .modal-icon-wrap {{
            width: 36px;
            height: 36px;
            border-radius: var(--radius-md);
            background: var(--accent-dim);
            border: 1px solid var(--border);
            color: var(--accent);
            display: flex;
            align-items: center;
            justify-content: center;
            flex-shrink: 0;
        }}

        .modal-title-wrap {{
            flex: 1;
        }}

        .modal-title {{
            font-size: 16px;
            font-weight: 500;
            color: var(--text-primary);
        }}

        .modal-subtitle {{
            font-size: 12px;
            color: var(--text-secondary);
            margin-top: 2px;
        }}

        .modal-body {{
            font-size: 13px;
            line-height: 1.55;
            color: var(--text-secondary);
            margin-bottom: 20px;
        }}

        .modal-body strong {{
            color: var(--text-primary);
            font-weight: 500;
        }}

        .modal-info-box {{
            margin-top: 12px;
            background: var(--bg-base);
            border: 1px solid var(--border);
            border-radius: var(--radius-md);
            padding: 12px 16px;
            font-size: 12px;
            color: var(--text-muted);
        }}

        .modal-footer {{
            display: flex;
            justify-content: flex-end;
            gap: 8px;
        }}
    </style>
</head>
<body>
    <aside class="sidebar">
        <div class="sidebar-brand">{logo_svg} Nexora</div>
        <h1>Settings</h1>
        <label class="search-bar-wrap">
            {search_icon_svg}
            <input type="search" aria-label="Search all settings" id="settings-filter" placeholder="Search settings" oninput="filterSettings(this.value)" />
        </label>
        <nav class="category-nav" aria-label="Settings categories">
        <button class="nav-item active" aria-current="page" onclick="switchCategory('general', this)">
            {general_icon_svg} General
        </button>
        <button class="nav-item" onclick="switchCategory('performance', this)">
            {perf_icon_svg} Performance
        </button>
        <button class="nav-item" onclick="switchCategory('privacy', this)">
            {privacy_icon_svg} Privacy & Security
        </button>
        <button class="nav-item" onclick="switchCategory('browser_engine', this)">
            {streaming_icon_svg} Browser Engine
        </button>
        <button class="nav-item" onclick="switchCategory('video', this)">
            {video_icon_svg} Video & Media
        </button>
        <button class="nav-item" onclick="switchCategory('storage', this)">
            {storage_icon_svg} Storage & Cache
        </button>
        <button class="nav-item" onclick="switchCategory('about', this)">
            {about_icon_svg} About Nexora <span id="update-dot" hidden aria-label="Update available"></span>
        </button>
        </nav>
        <div class="rail-footer">Nexora {version}</div>
    </aside>
    <main class="main-content">
        <div class="content-scroll">
            <div class="settings-container">
                <p id="search-feedback" class="search-feedback" role="status" hidden></p>
                <!-- 1. GENERAL -->
                <div id="general" class="category-pane active">
                    <h2 class="category-title">General</h2>
                    <p class="category-desc">Choose how Nexora opens, looks and searches.</p>

                    <h3 class="group-title">Startup and search</h3>
                    <div class="card">
                        <div class="setting-row">
                            <div class="setting-info">
                                <div class="setting-title">Homepage</div>
                                <div class="setting-desc">Address loaded on startup and new tabs</div>
                            </div>
                            <div class="homepage-controls">
                                <input type="text" id="homepage-input" aria-label="Homepage address" class="input-text" value="{homepage_escaped}" onchange="saveSetting('homepage', this.value)" />
                                <button class="btn btn-primary btn-sm" onclick="saveSetting('homepage', document.getElementById('homepage-input').value)">Save</button>
                                <button class="btn btn-ghost btn-sm" onclick="document.getElementById('homepage-input').value = 'nexora://home'; saveSetting('homepage', 'nexora://home');">Use default</button>
                            </div>
                        </div>

                        <div class="setting-row">
                            <div class="setting-info">
                                <div class="setting-title">Search engine</div>
                                <div class="setting-desc">Provider used for queries entered in the address bar</div>
                            </div>
                            <select class="select-input" onchange="saveSetting('default_search_engine', this.value)">
                                <option value="Google" {google_sel}>Google</option>
                                <option value="DuckDuckGo" {ddg_sel}>DuckDuckGo</option>
                                <option value="Bing" {bing_sel}>Microsoft Bing</option>
                                <option value="Brave" {brave_sel}>Brave Search</option>
                            </select>
                        </div>

                    </div>
                    <h3 class="group-title">Appearance</h3>
                    <div class="card">
                        <div class="setting-row">
                            <div class="setting-info">
                                <div class="setting-title">Theme</div>
                                <div class="setting-desc">Color scheme for browser chrome and internal pages</div>
                            </div>
                            <fieldset class="theme-options" aria-label="Browser theme">
                                <label class="theme-choice"><input type="radio" name="theme" value="light" {theme_light_sel} onchange="saveSetting('theme', this.value)" /><span class="theme-chip"><span aria-hidden="true" class="swatch light"></span>Light</span></label>
                                <label class="theme-choice"><input type="radio" name="theme" value="dark" {theme_dark_sel} onchange="saveSetting('theme', this.value)" /><span class="theme-chip"><span aria-hidden="true" class="swatch dark"></span>Dark</span></label>
                                <label class="theme-choice"><input type="radio" name="theme" value="system" {theme_sys_sel} onchange="saveSetting('theme', this.value)" /><span class="theme-chip"><span aria-hidden="true" class="swatch system"></span>System</span></label>
                            </fieldset>
                        </div>

                        <div class="setting-row">
                            <div class="setting-info">
                                <div class="setting-title">Vertical tabs</div>
                                <div class="setting-desc">Move tabs from the top bar into a collapsible left sidebar</div>
                            </div>
                            <label class="toggle">
                                <input type="checkbox" {vertical_tabs_checked} onchange="saveSetting('vertical_tabs', this.checked)" />
                                <span class="toggle-slider"></span>
                            </label>
                        </div>

                    </div>
                    <h3 class="group-title">Your library</h3>
                    <div class="card">
                        <div class="setting-row">
                            <div class="setting-info">
                                <div class="setting-title">Bookmarks</div>
                                <div class="setting-desc">Organize and edit saved bookmarks</div>
                            </div>
                            <button class="btn btn-ghost btn-sm" onclick="navigate('nexora://bookmarks')">Open Bookmarks</button>
                        </div>

                        <div class="setting-row">
                            <div class="setting-info">
                                <div class="setting-title">History</div>
                                <div class="setting-desc">Search and manage chronological browsing records</div>
                            </div>
                            <button class="btn btn-ghost btn-sm" onclick="navigate('nexora://history')">Open History</button>
                        </div>
                    </div>
                </div>

                <!-- 2. PERFORMANCE -->
                <div id="performance" class="category-pane">
                    <h2 class="category-title">Performance Settings</h2>
                    <p class="category-desc">Configure hardware acceleration, memory limits, and tab suspension</p>

                    <div class="card">
                        <div class="setting-row">
                            <div class="setting-info">
                                <div class="setting-title">Smart Tab Suspension</div>
                                <div class="setting-desc">Suspend idle background tabs to reclaim memory</div>
                            </div>
                            <label class="toggle">
                                <input type="checkbox" {smart_susp_checked} onchange="saveSetting('smart_suspension', this.checked)" />
                                <span class="toggle-slider"></span>
                            </label>
                        </div>

                        <div class="setting-row">
                            <div class="setting-info">
                                <div class="setting-title">Inactivity Timeout</div>
                                <div class="setting-desc">Balanced uses this timeout. Other profiles set their own limit. Memory pressure can shorten it.</div><div id="effective-timeout" class="setting-desc" aria-live="polite"></div>
                            </div>
                            <select class="select-input" onchange="saveSetting('suspension_timeout_minutes', parseInt(this.value))">
                                <option value="5" {t5_sel}>5 Minutes</option>
                                <option value="10" {t10_sel}>10 Minutes (Recommended)</option>
                                <option value="15" {t15_sel}>15 Minutes</option>
                                <option value="30" {t30_sel}>30 Minutes</option>
                                <option value="60" {t60_sel}>60 Minutes</option>
                            </select>
                        </div>

                        <div class="setting-row">
                            <div class="setting-info">
                                <div class="setting-title">Direct3D 11 &amp; NVDEC Acceleration</div>
                                <div class="setting-desc">Offload high-resolution video decoding to the GPU</div>
                            </div>
                            <label class="toggle">
                                <input type="checkbox" {hw_accel_checked} onchange="saveSetting('hardware_acceleration', this.checked, 'Hardware Acceleration');" />
                                <span class="toggle-slider"></span>
                            </label>
                        </div>

                        <div class="setting-row">
                            <div class="setting-info">
                                <div class="setting-title">Automated Memory Governor</div>
                                <div class="setting-desc">Hibernate idle tabs when free system RAM falls below the threshold</div>
                            </div>
                            <label class="toggle">
                                <input type="checkbox" {mem_gov_checked} onchange="saveSetting('memory_governor_enabled', this.checked)" />
                                <span class="toggle-slider"></span>
                            </label>
                        </div>

                        <div class="setting-row">
                            <div class="setting-info">
                                <div class="setting-title">Free RAM Headroom Threshold</div>
                                <div class="setting-desc">Minimum free system memory percentage before hibernation triggers</div>
                            </div>
                            <select class="select-input" onchange="saveSetting('pressure_threshold_percent', parseInt(this.value))">
                                <option value="10" {pt10_sel}>10% Free RAM</option>
                                <option value="15" {pt15_sel}>15% Free RAM (Recommended)</option>
                                <option value="20" {pt20_sel}>20% Free RAM</option>
                                <option value="25" {pt25_sel}>25% Free RAM</option>
                            </select>
                        </div>

                        <div class="setting-row">
                            <div class="setting-info">
                                <div class="setting-title">Auto Working-Set Trim</div>
                                <div class="setting-desc">Return unused physical RAM pages to Windows after tab hibernation</div>
                            </div>
                            <label class="toggle">
                                <input type="checkbox" {trim_ws_checked} onchange="saveSetting('auto_trim_working_set', this.checked)" />
                                <span class="toggle-slider"></span>
                            </label>
                        </div>

                        <div class="setting-row">
                            <div class="setting-info">
                                <div class="setting-title">ANGLE Graphics Backend</div>
                                <div class="setting-desc">DirectX or Vulkan translation layer for GPU rasterization</div>
                            </div>
                            <select class="select-input" onchange="saveSetting('angle_backend', this.value, 'ANGLE Backend: ' + this.value);">
                                <option value="default" {ang_def_sel}>Default (Auto-Detect)</option>
                                <option value="d3d11" {ang_d3d11_sel}>Direct3D 11 (Recommended)</option>
                                <option value="d3d11on12" {ang_d3d12_sel}>Direct3D 11on12</option>
                                <option value="d3d9" {ang_d3d9_sel}>Direct3D 9 (Legacy)</option>
                                <option value="vulkan" {ang_vulkan_sel}>Vulkan</option>
                                <option value="warp" {ang_warp_sel}>WARP (Software Fallback)</option>
                            </select>
                        </div>

                        <div class="setting-row">
                            <div class="setting-info">
                                <div class="setting-title">Rasterization Threads</div>
                                <div class="setting-desc">Worker threads allocated for tile rasterization</div>
                            </div>
                            <select class="select-input" onchange="saveSetting('raster_threads', parseInt(this.value), 'Raster Threads: ' + this.value);">
                                <option value="0" {rt0_sel}>Auto (Default)</option>
                                <option value="1" {rt1_sel}>1 Thread (Low Overhead)</option>
                                <option value="2" {rt2_sel}>2 Threads</option>
                                <option value="4" {rt4_sel}>4 Threads</option>
                                <option value="8" {rt8_sel}>8 Threads (High Throughput)</option>
                            </select>
                        </div>

                        <div class="setting-row">
                            <div class="setting-info">
                                <div class="setting-title">System Diagnostics</div>
                                <div class="setting-desc">Inspect live memory, GPU decode status, and process counts</div>
                            </div>
                            <button class="btn btn-ghost btn-sm" onclick="navigate('nexora://diagnostics')">Open Diagnostics</button>
                        </div>
                    </div>
                </div>

                <!-- 3. PRIVACY & SECURITY -->
                <div id="privacy" class="category-pane">
                    <h2 class="category-title">Privacy & Security</h2>
                    <p class="category-desc">Manage ad blocking, tracker protection, and local browsing data</p>

                    <h3 class="group-title">Web protection</h3>
                    <h3 class="group-title">Web protection</h3>
                    <div class="card">
                        <div class="setting-row">
                            <div class="setting-info">
                                <div class="setting-title">Ad blocker</div>
                                <div class="setting-desc">Block ad requests in Standard mode.</div>
                            </div>
                            <label class="toggle"><input aria-label="Ad blocker" type="checkbox" {adblock_checked} onchange="saveSetting('ad_block_enabled', this.checked)" /><span class="toggle-slider"></span></label>
                        </div>
                        <div class="setting-row">
                            <div class="setting-info">
                                <div class="setting-title">Tracker protection</div>
                                <div class="setting-desc">Limit cross-site tracking and analytics in Standard mode.</div>
                            </div>
                            <label class="toggle"><input aria-label="Tracker protection" type="checkbox" {tracker_checked} onchange="saveSetting('tracker_protection_enabled', this.checked)" /><span class="toggle-slider"></span></label>
                        </div>
                        <div class="setting-row">
                            <div class="setting-info">
                                <div class="setting-title">Background reporting</div>
                                <div class="setting-desc">Nexora limits background reporting by default.</div>
                            </div>
                            <span class="badge">Built in</span>
                        </div>
                    </div>
                    <h3 class="group-title">Browsing data</h3>
                    <div class="card">
                        <div class="setting-row">
                            <div class="setting-info">
                                <div class="setting-title">Local session statistics</div>
                                <div class="setting-desc">Count activity in regular tabs until you turn this off or exit Nexora.</div>
                                <div class="privacy-actions">
                                    <button type="button" class="btn btn-ghost btn-sm" onclick="stats('refresh')">Show counts</button>
                                    <button type="button" class="btn btn-ghost btn-sm" onclick="stats('clear')">Reset counts</button>
                                </div>
                                <div id="counts" class="setting-desc" role="status"></div>
                            </div>
                            <label class="toggle"><input aria-label="Enable session statistics" type="checkbox" {stats_checked} onchange="saveSetting('local_statistics', this.checked)" /><span class="toggle-slider"></span></label>
                        </div>
                        <div class="setting-row">
                            <div class="setting-info">
                                <div class="setting-title">Browsing history</div>
                                <div class="setting-desc">Remove saved visits and search queries from this profile.</div>
                            </div>
                            <button class="btn btn-ghost btn-sm" id="btn-clear-history" onclick="clearHistory()">Clear history</button>
                        </div>
                    </div>
                    <h3 class="group-title">Custom filters</h3>
                    <div class="card">
                        <div class="setting-row filter-editor">
                            <div class="setting-info">
                                <label for="custom-adblock-rules" class="setting-title">Ad blocker rules</label>
                                <div class="setting-desc">Enter one rule per line or import text files in Standard mode. Review your changes before applying.</div>
                            </div>
                            <textarea id="custom-adblock-rules" class="input-text" spellcheck="false" placeholder="||ads.example.com^&#10;@@||safe-site.com^&#10;/tracking/pixel/*">{custom_rules_escaped}</textarea>
                            <div class="privacy-actions">
                                <input type="file" id="filter-files" hidden multiple accept=".txt" onchange="appendFilters(this)">
                                <button class="btn btn-ghost btn-sm" onclick="document.getElementById('filter-files').click()">Import lists…</button>
                                <span class="setting-desc">1 MiB total</span>
                                <button class="btn btn-primary btn-sm" onclick="saveCustomAdblockRules()">Apply rules</button>
                            </div>
                        </div>
                    </div>
                </div>

                <!-- 4. BROWSER ENGINE ARCHITECTURE -->
                <div id="browser_engine" class="category-pane">
                    <h2 class="category-title">Browser Engine Architecture</h2>
                    <p class="category-desc">Choose the engine for the next launch.</p><p class="category-desc" id="engine-state" aria-live="polite"></p>

                    <!-- Option 0: Standard Multi-Controller (Default) -->
                    <div id="card-engine-standard" class="engine-card {std_card_cls}" role="button" tabindex="0" onkeydown="if (event.key === 'Enter' || event.key === ' ') {{ event.preventDefault(); this.click(); }}" onclick="selectEngine('standard')">
                        <div class="engine-header">
                            <div class="engine-title-wrap">
                                <div class="radio-circle {std_radio_cls}"></div>
                                <div>
                                    <div class="engine-name">Standard Multi-Controller Engine <span class="badge">Default</span></div>
                                    <div class="engine-sub">Direct3D 11 and NVDEC GPU decode offload via WebView2 Evergreen</div>
                                </div>
                            </div>
                            <div class="engine-stat">~120–220 MB RAM</div>
                        </div>
                        <p class="engine-desc">
                            Integrates the full Chromium runtime with hardware Direct3D 11 video decoding, NVDEC surfaces, and Widevine DRM. Delivers full website compatibility including comments, live chat, and account sign-in.
                        </p>
                    </div>

                    <!-- Option 1: Ultralight (Lightweight WebKit) -->
                    <div id="card-engine-ultralight" class="engine-card {ultra_card_cls}" role="button" tabindex="0" onkeydown="if (event.key === 'Enter' || event.key === ' ') {{ event.preventDefault(); this.click(); }}" onclick="selectEngine('ultralight')">
                        <div class="engine-header">
                            <div class="engine-title-wrap">
                                <div class="radio-circle {ultra_radio_cls}"></div>
                                <div>
                                    <div class="engine-name">Option 1: Ultralight (Lightweight WebKit) {ultralight_ready_badge}</div>
                                    <div class="engine-sub">In-process WebKit C SDK for lightweight document browsing and UI rendering</div>
                                </div>
                            </div>
                            <div class="engine-stat">~15–35 MB RAM</div>
                        </div>
                        <p class="engine-desc">
                            Ultralight renders browsing pages in-process with zero WebView2 children. Video links and media players hand off inside the same tab to Servo and GStreamer when present; DRM-protected streams are unsupported.
                        </p>
                    </div>

                    <!-- Option 2: Servo (servoshell) -->
                    <div id="card-engine-servo" class="engine-card {servo_card_cls}" role="button" tabindex="0" onkeydown="if (event.key === 'Enter' || event.key === ' ') {{ event.preventDefault(); this.click(); }}" onclick="selectEngine('servo')">
                        <div class="engine-header">
                            <div class="engine-title-wrap">
                                <div class="radio-circle {servo_radio_cls}"></div>
                                <div>
                                    <div class="engine-name">Option 2: Servo (servoshell) {servo_ready_badge}</div>
                                    <div class="engine-sub">WebRender · Native embedding is experimental</div>
                                </div>
                            </div>
                            <div class="engine-stat">One process per live tab</div>
                        </div>
                        <p class="engine-desc">
                            Uses separate servoshell processes. Open Task manager to check individual memory use. Diagnostics shows which checks still block native embedding.
                        </p>
                    </div>
                </div>

                <!-- 5. VIDEO & MEDIA -->
                <div id="video" class="category-pane">
                    <h2 class="category-title">Video & Media Engine</h2>
                    <p class="category-desc">Manage DRM pipelines, media priority, and picture-in-picture</p>

                    <div class="card">
                        <div class="setting-row">
                            <div class="setting-info">
                                <div class="setting-title">DRM Pipelines</div>
                                <div class="setting-desc">Widevine CDM and PlayReady EME supported in Standard engine</div>
                            </div>
                            <span class="status-meta">Widevine / PlayReady</span>
                        </div>

                        <div class="setting-row">
                            <div class="setting-info">
                                <div class="setting-title">Active Media Priority Boost</div>
                                <div class="setting-desc">Raise process priority during audio/video playback to avoid frame drops</div>
                            </div>
                            <span class="status-meta">Enabled</span>
                        </div>

                        <div class="setting-row">
                            <div class="setting-info">
                                <div class="setting-title">Picture-in-Picture (PiP)</div>
                                <div class="setting-desc">Floating video window with 16:9 aspect ratio and always-on-top placement</div>
                            </div>
                            <span class="kbd">Ctrl+P</span>
                        </div>
                    </div>
                </div>

                <!-- 6. STORAGE & CACHE -->
                <div id="storage" class="category-pane">
                    <h2 class="category-title">Storage & Cache Limits</h2>
                    <p class="category-desc">Manage disk cache allocations and SQLite database integrity</p>

                    <div class="card">
                        <div class="setting-row">
                            <div class="setting-info">
                                <div class="setting-title">Disk Cache Limit</div>
                                <div class="setting-desc">Maximum disk space allocated for web resource caching</div>
                            </div>
                            <label>Auto size on restart <input type="checkbox" {adaptive} onchange="saveSetting('adaptive_cache',this.checked)"></label>
                            <select class="select-input" onchange="saveSetting('disk_cache_limit_mb', parseInt(this.value))">
                                <option value="64" {dc64_sel}>64 MB</option>
                                <option value="128" {dc128_sel}>128 MB</option>
                                <option value="256" {dc256_sel}>256 MB (Default)</option>
                                <option value="512" {dc512_sel}>512 MB</option>
                            </select>
                        </div>

                        <div class="setting-row">
                            <div class="setting-info">
                                <div class="setting-title">Media Cache Limit</div>
                                <div class="setting-desc">Maximum disk space allocated for video buffer chunks</div>
                            </div>
                            <select class="select-input" onchange="saveSetting('media_cache_limit_mb', parseInt(this.value), 'Media Cache Limit: ' + this.value + ' MB');">
                                <option value="32" {mc32_sel}>32 MB</option>
                                <option value="64" {mc64_sel}>64 MB (Default)</option>
                                <option value="128" {mc128_sel}>128 MB</option>
                                <option value="256" {mc256_sel}>256 MB</option>
                            </select>
                        </div>

                        <div class="setting-row">
                            <div class="setting-info">
                                <div class="setting-title">Compact SQLite Database WAL</div>
                                <div class="setting-desc">Flush write-ahead logs and truncate database file to reclaim disk space</div>
                            </div>
                            <button class="btn btn-ghost btn-sm" id="btn-compact-wal" onclick="compactWal()">Compact Database</button>
                        </div>

                        <div class="setting-row">
                            <div class="setting-info">
                                <div class="setting-title">Clear Engine Cache</div>
                                <div class="setting-desc">Remove cached HTTP resources and keep cookies and site storage. Available in Standard mode.</div>
                            </div>
                            <button class="btn btn-ghost btn-sm" id="btn-clear-cache" onclick="clearCache()">Clear Cache</button>
                        </div>
                    </div>
                </div>

                <!-- 7. ABOUT NEXORA -->
                <div id="about" class="category-pane">
                    <h2 class="category-title">About Nexora</h2>
                    <p class="category-desc">Desktop browser engineered in Rust for Windows</p>

                    <section id="updates" class="card" aria-label="Software updates">
    <div class="update-head">
        <div class="update-logo">{logo_svg}</div>
        <div><strong>Nexora</strong><div class="setting-desc num">Version {version} · Windows x64</div></div>
        <span class="badge">Stable</span>
    </div>
    <div class="update-body setting-row">
        <div class="update-copy">
            <div id="update-title" class="setting-title" role="status">Software updates</div>
            <div id="update-detail" class="setting-desc">Check for a newer stable version.</div>
        </div>
        <button id="update-download" hidden class="btn btn-primary btn-sm">Download setup</button>
        <button id="update-check" class="btn btn-sm">Check for updates</button>
    </div>
    <progress aria-label="Setup download" id="update-meter" hidden max="100"></progress>
    <div class="update-foot">
        <span id="update-time"></span>
        <a id="update-notes" href="https://github.com/aksh120/Nexora/releases/latest" target="_blank" rel="noopener">Release notes ↗</a>
    </div>
</section>
<div class="card">
<div class="setting-row">
                            <div class="setting-info">
                                <div class="setting-title">Official GitHub Repository</div>
                                <div class="setting-desc">Source code, release notes, issue tracker, and roadmap</div>
                            </div>
                            <a href="https://github.com/aksh120/Nexora" target="_blank" class="contact-chip">
                                <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="{icon_ink}" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M9 19c-5 1.5-5-2.5-7-3m14 6v-3.87a3.37 3.37 0 0 0-.94-2.61c3.14-.35 6.44-1.54 6.44-7A5.44 5.44 0 0 0 20 4.77 5.07 5.07 0 0 0 19.91 1S18.73.65 16 2.48a13.38 13.38 0 0 0-7 0C6.27.65 5.09 1 5.09 1A5.07 5.07 0 0 0 5 4.77a5.44 5.44 0 0 0-1.5 3.78c0 5.42 3.3 6.61 6.44 7A3.37 3.37 0 0 0 9 18.13V22"></path></svg>
                                github.com/aksh120/Nexora
                            </a>
                        </div>

                        <div class="setting-row">
                            <div class="setting-info">
                                <div class="setting-title">Created &amp; Maintained By</div>
                                <div class="setting-desc">Akshat Apoorv — Systems and Browser Architecture</div>
                            </div>
                            <a href="https://github.com/aksh120" target="_blank" class="contact-chip">
                                github.com/aksh120
                            </a>
                        </div>

                        <div class="setting-row" style="flex-direction: column; align-items: flex-start; gap: 12px;">
                            <div class="setting-info">
                                <div class="setting-title">Support &amp; Assistance Inquiries</div>
                                <div class="setting-desc">For technical assistance, issue reports, or inquiries, contact directly</div>
                            </div>
                            <div class="support-links">
                                <a href="mailto:hello@akshatcodes.xyz" class="contact-chip">
                                    {mail_icon_svg} hello@akshatcodes.xyz
                                </a>
                                <a href="mailto:hello@akibolabs.com" class="contact-chip">
                                    {mail_icon_svg} hello@akibolabs.com
                                </a>
                                <a href="mailto:main.akimbo@gmail.com" class="contact-chip">
                                    {mail_icon_svg} main.akimbo@gmail.com
                                </a>
                            </div>
                        </div>

                        <div class="setting-row">
                            <div class="setting-info">
                                <div class="setting-title">Reset to Defaults</div>
                                <div class="setting-desc">Restore all preferences to initial configuration</div>
                            </div>
                            <button class="btn btn-danger btn-sm" onclick="resetDefaults()">Reset All Settings</button>
                        </div>
                    </div>
                </div>
            </div>
        </div>
    </main>

    <!-- Restart Required Modal Popup -->
    <div id="restart-modal" class="modal-overlay">
        <div class="modal-card">
            <div class="modal-header">
                <div class="modal-icon-wrap">
                    {refresh_icon_svg}
                </div>
                <div class="modal-title-wrap">
                    <div class="modal-title">Restart Required</div>
                    <div class="modal-subtitle">Configuration change</div>
                </div>
                <button class="btn-icon" onclick="closeRestartModal()" title="Close">{close_icon_svg}</button>
            </div>
            <div class="modal-body">
                <p id="restart-modal-msg">Configuration updated.</p>
                <div class="modal-info-box">
                    Restart Nexora for graphics backends, thread pools, engine selection, or layout changes to take effect.
                </div>
            </div>
            <div class="modal-footer">
                <button class="btn btn-ghost btn-sm" onclick="closeRestartModal()">Restart Later</button>
                <button class="btn btn-primary btn-sm" onclick="restartBrowser()">Restart Now</button>
            </div>
        </div>
    </div>

    <!-- Notification Toast -->
    <div class="toast" id="toast"></div>

    <script>
        function showToast(message) {{
            const toast = document.getElementById('toast');
            toast.textContent = message;
            toast.style.display = 'block';
            setTimeout(() => {{
                toast.style.display = 'none';
            }}, 2000);
        }}

        function navigate(url) {{
            if (window.chrome && window.chrome.webview) {{
                window.chrome.webview.postMessage(JSON.stringify({{
                    action: "navigate",
                    url: url
                }}));
            }} else {{
                window.location.href = url;
            }}
        }}

        function switchCategory(catId, clickedItem) {{
            if(catId==="about") window.refreshUpdate?.();
            document.getElementById('settings-filter').value = '';
            filterSettings('');
            document.querySelectorAll('.nav-item').forEach(el => {{
                el.classList.remove('active');
                el.removeAttribute('aria-current');
            }});
            document.querySelectorAll('.category-pane').forEach(el => el.classList.remove('active'));
            const target = document.getElementById(catId);
            if (target) {{
                target.classList.add('active');
            }}
            if (clickedItem) {{
                clickedItem.classList.add('active');
                clickedItem.setAttribute('aria-current', 'page');
                document.querySelector('.main-content').scrollTop = 0;
            }}
        }}

        const pending = new Map();
        function saveSetting(key, value, restartLabel) {{
            const bridge = window.chrome?.webview;
            if (!bridge) {{ showToast("Settings unavailable. Reload to retry."); return; }}
            clearTimeout(pending.get(key)?.timer);
            const timer = setTimeout(() => {{
                if (pending.has(key)) {{
                    showToast("Save unconfirmed. Reload settings to check.");
                    pending.delete(key);
                }}
            }}, 10000);
            pending.set(key, {{value, restartLabel, timer}});
            bridge.postMessage(JSON.stringify({{action:"save_setting", key, value}}));
        }}
        window.settingResult = state => {{
            const engine = document.getElementById('engine-state');
            engine.textContent = "Running " + state.running + (state.restart ? " · After restart " + state.configured : "");
            document.getElementById('effective-timeout').textContent = state.enabled
                ? state.profile + " · " + state.minutes + " min · " + state.pressure + " pressure"
                : "Automatic suspension is off";
            if (!state.key) return;
            const request = pending.get(state.key);
            clearTimeout(request?.timer);
            if (!state.saved) {{
                if (confirm("Could not save this change. Retry?")) {{
                    if (request) saveSetting(state.key,request.value,request.restartLabel);
                    else if (state.key==='reset_defaults') window.chrome.webview.postMessage(JSON.stringify({{action:"reset_defaults"}}));
                }} else location.reload();
                return;
            }}
            pending.delete(state.key);
            if (state.key==='reset_defaults') {{ location.reload(); return; }}
            if (state.key==='streaming_engine_mode' && request) {{
                markEngine(request.value);
                if(state.restart) {{ openRestartModal(state.configured); return; }}
            }}
            if (request?.restartLabel) openRestartModal(request.restartLabel);
            else showToast("Setting saved");
        }};
        function refreshStatus() {{
            window.chrome?.webview?.postMessage(JSON.stringify({{action:"settings_status"}}));
        }}
        addEventListener('load',()=>{{
            refreshStatus();
            // The Servo control session can become available after the document loads.
            for (const delay of [1500,4000,8000]) setTimeout(()=>{{
                if (!document.getElementById('engine-state').textContent) refreshStatus();
            }},delay);
        }});
        addEventListener('focus',refreshStatus);
        document.addEventListener('visibilitychange',()=>{{if (!document.hidden) refreshStatus();}});

        function openRestartModal(label) {{
            const modal = document.getElementById('restart-modal');
            const msg = document.getElementById('restart-modal-msg');
            if (msg) {{
                msg.innerHTML = "Setting updated: <strong>" + label + "</strong>";
            }}
            if (modal) {{
                modal.classList.add('active');
            }}
        }}

        (() => {{
    const byId = id => document.getElementById('update-' + id);
    const check = byId('check'), download = byId('download'), meter = byId('meter');
    const size = n => (n / 1048576).toFixed(1) + ' MB';
    let timer, version;
    function request(action) {{
        clearTimeout(timer);
        check.disabled = download.disabled = true;
        timer = setTimeout(() => window.updateResult({{phase:'error',message:'No response. Try again in a regular Settings tab.'}}), 6000);
        window.chrome?.webview?.postMessage(JSON.stringify({{action,version}}));
    }}
    window.updateResult = s => {{
        clearTimeout(timer);
        version = s.version;
        const phase = s.phase;
        const busy = ['checking','downloading','verifying','installing'].includes(phase);
        const offer = phase === 'available' || phase === 'failed';
        const percent = s.total ? Math.floor(s.received * 100 / s.total) : 0;
        const titles = {{
            checking:'Checking for updates…',current:'Nexora is up to date',
            available:'Nexora '+version+' is available',error:'Couldn’t check for updates',
            failed:'Download failed',downloading:'Downloading setup · '+percent+'%',
            verifying:'Verifying setup…',ready:'Update ready · v'+version,installing:'Relaunching Nexora…'
        }};
        const details = {{
            checking:'Looking for a stable release on GitHub.',
            current:'You’re running the latest stable version.',
            available:s.downloadable ? 'Windows setup · '+size(s.total)+' · Includes all three engine modes.' : 'Verified download unavailable. See the release notes for installation options.',
            downloading:size(s.received)+' of '+size(s.total)+' · Keep Nexora open.',
            verifying:'Checking the file size and SHA-256 checksum.',
            ready:'Save your work. Relaunch closes all Nexora windows and installs the verified update.',installing:'Please wait while Nexora closes and reopens.'
        }};
        document.getElementById('updates').dataset.phase = phase;
        byId('title').textContent = titles[phase] || 'Software updates';
        byId('detail').textContent = s.message || details[phase] || '';
        byId('time').textContent = s.checked ? 'Last checked '+new Date(s.checked*1000).toLocaleString() : '';
        byId('notes').href = 'https://github.com/aksh120/Nexora/releases/' + (version ? 'tag/v'+version : 'latest');
        byId('dot').hidden = !offer && phase !== 'ready';
        meter.hidden = phase !== 'downloading';
        meter.value = percent;
        check.disabled = busy;
        check.textContent = phase === 'error' ? 'Try again' : 'Check for updates';
        download.disabled = busy;
        download.hidden = phase !== 'ready' && (!offer || !s.downloadable);
        download.textContent = phase === 'ready' ? 'Relaunch to update' : phase === 'failed' ? 'Retry download' : 'Download setup';
        if (busy) timer = setTimeout(()=>request('update_status'),650);
    }};
    check.onclick = ()=>request('check_for_updates');
    download.onclick = ()=>request(document.getElementById('updates').dataset.phase === 'ready' ? 'relaunch_update' : 'download_update');
    window.refreshUpdate = ()=>request('update_status');
    addEventListener('load',()=>{{
        window.refreshUpdate();
        for (const delay of [1500,4000,8000]) setTimeout(()=>{{
            if (!document.getElementById('updates').dataset.phase) window.refreshUpdate();
        }},delay);
    }});
}})();
        function closeRestartModal() {{
            const modal = document.getElementById('restart-modal');
            if (modal) {{
                modal.classList.remove('active');
            }}
        }}

        function restartBrowser() {{
            if (window.chrome && window.chrome.webview) {{
                window.chrome.webview.postMessage(JSON.stringify({{
                    action: "restart_browser"
                }}));
            }} else {{
                window.location.reload();
            }}
        }}

        function selectEngine(mode) {{
            saveSetting('streaming_engine_mode', mode);
        }}
        function markEngine(mode) {{
            document.querySelectorAll('.engine-card').forEach(el => el.classList.remove('selected'));
            document.querySelectorAll('.radio-circle').forEach(el => el.classList.remove('selected'));
            const target = document.getElementById('card-engine-' + mode);
            if (target) {{
                target.classList.add('selected');
                const radio = target.querySelector('.radio-circle');
                if (radio) radio.classList.add('selected');
            }}

        }}

        function clearHistory() {{
            if (confirm("Clear complete local browsing history?")) {{
                if (window.chrome && window.chrome.webview) {{
                    window.chrome.webview.postMessage(JSON.stringify({{
                        action: "clear_history"
                    }}));
                }}

            }}
        }}

        function compactWal() {{
            const btn = document.getElementById('btn-compact-wal');
            btn.textContent = "Compacting";
            btn.disabled = true;
            if (window.chrome && window.chrome.webview) {{
                window.chrome.webview.postMessage(JSON.stringify({{
                    action: "compact_wal"
                }}));
            }}
            setTimeout(() => {{
                btn.textContent = "Compacted";
                btn.disabled = false;
                showToast("SQLite database compacted");
            }}, 350);
        }}

        function clearCache() {{
            const btn = document.getElementById('btn-clear-cache');
            btn.disabled = true;
            btn.textContent = "Clearing";
            const timeout = setTimeout(() => window.cacheResult(false), 8000);
            window.cacheResult = ok => {{
                clearTimeout(timeout);
                btn.disabled = false;
                btn.textContent = "Clear cache";
                showToast(ok ? "HTTP cache cleared" : "Cache clearing unavailable or failed");
            }};
            if (window.chrome?.webview) window.chrome.webview.postMessage(JSON.stringify({{action:"clear_cache"}}));
            else window.cacheResult(false);
        }}

        function resetDefaults() {{
            if (confirm("Reset all browser settings back to factory defaults?")) {{
                if (window.chrome && window.chrome.webview) {{
                    window.chrome.webview.postMessage(JSON.stringify({{
                        action: "reset_defaults"
                    }}));
                }}

            }}
        }}

        async function appendFilters(input) {{
            try {{
                const files=Array.from(input.files);
                if(files.reduce((n,f)=>n+f.size,0)>1048576) throw Error();
                const extra=await Promise.all(files.map(f=>f.text()));
                const editor=document.getElementById('custom-adblock-rules');
                const combined=[editor.value,...extra].filter(Boolean).join('\n');
                if(new Blob([combined]).size>1048576)throw Error();
                editor.value=combined;input.value='';
                showToast('Review the new rules and apply to save.');
            }} catch(e) {{showToast('Cannot read lists. Check the 1 MiB limit.');}}
        }}
        function stats(command) {{window.chrome.webview.postMessage(JSON.stringify({{action:'session_statistics',command}}));}}
        function saveCustomAdblockRules() {{
            const text = document.getElementById('custom-adblock-rules').value;
            if (window.chrome && window.chrome.webview) {{
                window.chrome.webview.postMessage(JSON.stringify({{
                    action: "save_custom_adblock_rules",
                    value: text
                }}));
            }}

        }}

        document.querySelectorAll('.setting-row').forEach((row, index) => {{
            const title = row.querySelector('.setting-title');
            if (!title) return;
            if (!title.id) title.id = 'setting-label-' + index;
            row.querySelectorAll('select, textarea, .toggle input').forEach(input => {{
                input.setAttribute('aria-labelledby', title.id);
                const description = row.querySelector('.setting-desc');
                if (description) {{
                    if (!description.id) description.id = 'setting-description-' + index;
                    input.setAttribute('aria-describedby', description.id);
                }}
            }});
        }});

        function filterSettings(query) {{
            const q = query.toLowerCase().trim();
            const container = document.querySelector('.settings-container');
            container.classList.toggle('searching', !!q);
            let count = 0;
            container.querySelectorAll('.category-pane').forEach(pane => {{
                let matches = 0;
                const category = pane.querySelector('.category-title').textContent.toLowerCase();
                pane.querySelectorAll('.setting-row, .engine-card').forEach(row => {{
                    row.hidden = !!q && !category.includes(q) && !row.textContent.toLowerCase().includes(q);
                    if (!row.hidden) matches++;
                }});
                pane.querySelectorAll('.card').forEach(card => {{
                    card.hidden = !!q && !card.querySelector('.setting-row:not([hidden])');
                    const heading = card.previousElementSibling;
                    if (heading && heading.classList.contains('group-title')) heading.hidden = card.hidden;
                }});
                pane.style.display = q ? (matches ? 'block' : 'none') : '';
                count += matches;
            }});
            const feedback = document.getElementById('search-feedback');
            feedback.hidden = !q;
            feedback.textContent = count ? count + (count === 1 ? ' matching setting' : ' matching settings') : 'No matching settings. Try another search.';
        }}
    </script>
</body>
</html>
            "###,
            shared_css = shared_css,
            version = version,
            general_icon_svg = general_icon_svg,
            perf_icon_svg = perf_icon_svg,
            privacy_icon_svg = privacy_icon_svg,
            video_icon_svg = video_icon_svg,
            storage_icon_svg = storage_icon_svg,
            about_icon_svg = about_icon_svg,
            search_icon_svg = search_icon_svg,
            refresh_icon_svg = refresh_icon_svg,
            logo_svg = logo_svg,
            homepage_escaped = homepage_escaped,
            google_sel = if default_engine == "Google" { "selected" } else { "" },
            ddg_sel = if default_engine == "DuckDuckGo" { "selected" } else { "" },
            bing_sel = if default_engine == "Bing" { "selected" } else { "" },
            brave_sel = if default_engine == "Brave" { "selected" } else { "" },
            theme_dark_sel = if theme_str == "dark" { "checked" } else { "" },
            theme_light_sel = if theme_str == "light" { "checked" } else { "" },
            theme_sys_sel = if theme_str == "system" { "checked" } else { "" },
            smart_susp_checked = smart_susp_checked,
            hw_accel_checked = hw_accel_checked,
            adblock_checked = adblock_checked,
            tracker_checked = tracker_checked,
            vertical_tabs_checked = vertical_tabs_checked,
            mem_gov_checked = mem_gov_checked,
            trim_ws_checked = trim_ws_checked,
            pt10_sel = if pressure_thresh == 10 { "selected" } else { "" },
            pt15_sel = if pressure_thresh == 15 { "selected" } else { "" },
            pt20_sel = if pressure_thresh == 20 { "selected" } else { "" },
            pt25_sel = if pressure_thresh == 25 { "selected" } else { "" },
            ang_def_sel = if config.angle_backend == crate::app::config::AngleBackend::Default { "selected" } else { "" },
            ang_d3d11_sel = if config.angle_backend == crate::app::config::AngleBackend::D3D11 { "selected" } else { "" },
            ang_d3d12_sel = if config.angle_backend == crate::app::config::AngleBackend::D3D11on12 { "selected" } else { "" },
            ang_d3d9_sel = if config.angle_backend == crate::app::config::AngleBackend::D3D9 { "selected" } else { "" },
            ang_vulkan_sel = if config.angle_backend == crate::app::config::AngleBackend::Vulkan { "selected" } else { "" },
            ang_warp_sel = if config.angle_backend == crate::app::config::AngleBackend::Warp { "selected" } else { "" },
            rt0_sel = if config.raster_threads == 0 { "selected" } else { "" },
            rt1_sel = if config.raster_threads == 1 { "selected" } else { "" },
            rt2_sel = if config.raster_threads == 2 { "selected" } else { "" },
            rt4_sel = if config.raster_threads == 4 { "selected" } else { "" },
            rt8_sel = if config.raster_threads == 8 { "selected" } else { "" },
            custom_rules_escaped = custom_rules_escaped,
            t5_sel = if susp_timeout == 5 { "selected" } else { "" },
            t10_sel = if susp_timeout == 10 { "selected" } else { "" },
            t15_sel = if susp_timeout == 15 { "selected" } else { "" },
            t30_sel = if susp_timeout == 30 { "selected" } else { "" },
            t60_sel = if susp_timeout == 60 { "selected" } else { "" },
            dc64_sel = if disk_cache == 64 { "selected" } else { "" },
            dc128_sel = if disk_cache == 128 { "selected" } else { "" },
            dc256_sel = if disk_cache == 256 { "selected" } else { "" },
            dc512_sel = if disk_cache == 512 { "selected" } else { "" },
            mc32_sel = if media_cache == 32 { "selected" } else { "" },
            mc64_sel = if media_cache == 64 { "selected" } else { "" },
            mc128_sel = if media_cache == 128 { "selected" } else { "" },
            mc256_sel = if media_cache == 256 { "selected" } else { "" },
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_render_settings_html_contains_all_tabs() {
        let config = NexoraConfig::default();
        let html = SettingsUi::render_html(&config);
        assert!(html.contains("<!DOCTYPE html>"));
        assert!(html.contains("id=\"general\""));
        assert!(html.contains("Performance Settings"));
        assert!(html.contains("Privacy & Security"));
        assert!(html.contains("Video & Media Engine"));
        assert!(html.contains("Storage & Cache Limits"));
        assert!(html.contains("Browser Engine"));
        assert!(html.contains("About Nexora"));
        assert!(html.contains("Ultralight (Lightweight WebKit)"));
        assert!(html.contains("Servo (servoshell)"));
        assert!(html.contains("https://github.com/aksh120/Nexora"));
        assert!(html.contains("Akshat Apoorv"));
        assert!(html.contains("hello@akshatcodes.xyz"));
        assert!(html.contains("hello@akibolabs.com"));
        assert!(html.contains("main.akimbo@gmail.com"));
        assert!(html.contains("search-bar-wrap"));
        assert!(html.contains("restart-modal"));
    }
}
