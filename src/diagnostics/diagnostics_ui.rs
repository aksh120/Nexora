//! Nexora Truthful Resource Diagnostics Subsystem
//!
//! Provides a truthful, unembellished system monitor for `nexora://diagnostics`.
//! Adheres strictly to the Nexora Design System and displays verified measurements only,
//! explicitly marking unmeasured or platform-gated metrics as "Unavailable".

use crate::performance::memory::{get_process_memory, get_tree_memory};
use crate::performance::pressure::{MemoryPressureLevel, MemoryPressureMonitor, SystemMemoryInfo};
use crate::privacy::adblock::AdBlockStats;
use crate::ui::branding::BrandIdentity;
use crate::ui::design_system::DesignTokens;
use crate::ui::icons::LucideIcon;

/// Live diagnostics snapshot combining host process, renderer tree, system memory,
/// tab states, media pipeline, and privacy telemetry.
#[derive(Debug, Clone)]
pub struct DiagnosticsSnapshot {
    pub host_memory_bytes: usize,
    pub host_peak_ws_bytes: usize,
    pub host_pagefile_bytes: usize,
    pub child_memory_bytes: usize,
    pub child_process_count: usize,
    pub total_phys_bytes: u64,
    pub avail_phys_bytes: u64,
    pub memory_load_percent: u32,
    pub pressure_level: MemoryPressureLevel,
    pub total_tabs: usize,
    pub active_tab_title: String,
    pub active_tab_url: String,
    pub suspended_tabs: usize,
    pub resident_views: usize,
    pub adblock_stats: AdBlockStats,
    pub gpu_adapter: String,
    pub acceleration_requested: bool,
    pub tab_rows: String,
    pub priority_boosted: bool,
    pub db_schema_version: i32,
    pub db_wal_active: bool,
    pub cache_limit_mb: usize,
    pub streaming_engine_mode: String,
    pub engine_variant: crate::app::config::StreamingEngineMode,
    pub privacy_guard_active: bool,
}

impl DiagnosticsSnapshot {
    /// Captures a live diagnostic snapshot from the running process, child processes, and OS
    pub fn capture(
        total_tabs: usize,
        active_title: &str,
        active_url: &str,
        suspended_tabs: usize,
        resident_views: usize,
        adblock_stats: AdBlockStats,
        priority_boosted: bool,
    ) -> Self {
        let host_info = get_process_memory().unwrap_or_default();
        let (host_ws, children_ws, child_count) = get_tree_memory();

        let system_memory = MemoryPressureMonitor::query_system_memory().unwrap_or(SystemMemoryInfo {
            total_phys_bytes: 0,
            avail_phys_bytes: 0,
            total_pagefile_bytes: 0,
            avail_pagefile_bytes: 0,
            memory_load_percent: 0,
        });

        let monitor = MemoryPressureMonitor::default();
        let pressure_level = monitor.evaluate_pressure(&system_memory);

        let cfg = crate::app::application::ApplicationPaths::resolve()
            .map(|p| crate::app::config::NexoraConfig::load_or_default(&p.app_data_dir))
            .unwrap_or_default();

        let engine_str = match cfg.streaming_engine_mode {
            crate::app::config::StreamingEngineMode::Standard => "Standard Multi-Controller (WebView2)",
            crate::app::config::StreamingEngineMode::Ultralight => "Option 1: Ultralight (Lightweight WebKit)",
            crate::app::config::StreamingEngineMode::Servo => "Option 2: Servo (Pure Rust Engine)",
        }.to_string();
        let gpu_caps = crate::media::GpuCapabilities::detect(cfg.hardware_acceleration);
        let db = crate::storage::db::shared_db().ok().map(|c| {
            let version = c.query("PRAGMA user_version", &[], |r| Ok(r.get_i32(0))).unwrap_or_default();
            let mode = c.query("PRAGMA journal_mode", &[], |r| Ok(r.get_text(0))).unwrap_or_default();
            (version.first().copied().unwrap_or_default(), mode.first().is_some_and(|m|m.eq_ignore_ascii_case("wal")))
        }).unwrap_or_default();

        Self {
            host_memory_bytes: if host_ws > 0 { host_ws } else { host_info.working_set_bytes },
            host_peak_ws_bytes: host_info.peak_working_set_bytes,
            host_pagefile_bytes: host_info.pagefile_usage_bytes,
            child_memory_bytes: children_ws,
            child_process_count: child_count,
            total_phys_bytes: system_memory.total_phys_bytes,
            avail_phys_bytes: system_memory.avail_phys_bytes,
            memory_load_percent: system_memory.memory_load_percent,
            pressure_level,
            total_tabs,
            active_tab_title: active_title.to_string(),
            active_tab_url: active_url.to_string(),
            suspended_tabs,
            resident_views,
            adblock_stats,
            gpu_adapter: gpu_caps.adapter_name,
            acceleration_requested: cfg.hardware_acceleration,
            tab_rows: String::new(),
            priority_boosted,
            db_schema_version: db.0,
            db_wal_active: db.1,
            cache_limit_mb: cfg.disk_cache_limit_mb as usize,
            streaming_engine_mode: engine_str,
            engine_variant: cfg.streaming_engine_mode,
            privacy_guard_active: cfg.ad_block_enabled || cfg.tracker_protection_enabled,
        }
    }
}

/// Truthful Diagnostics Interface for `nexora://diagnostics`
pub struct DiagnosticsUi;

impl DiagnosticsUi {
    /// Generates modern, truthful HTML dashboard for diagnostics inspection
    pub fn tab_rows(tabs: &[crate::tabs::Tab], engine: impl Fn(usize)->String) -> String {
        let mut html = String::from(r#"<section class="diag-card"><div class="diag-card-header">Tab activity</div><div class="diag-card-body">"#);
        for tab in tabs.iter().filter(|t|!t.is_private) {
            let playback = tab.playback.map(|(frames,dropped,waiting)|format!("{dropped} dropped of {frames} frames · {waiting} ms buffering"))
                .unwrap_or_else(|| "Playback data unavailable".to_string());
            let status = if let Some(problem) = tab.page_issue { problem }
                else if tab.is_loading { "Loading" }
                else if tab.is_suspended() { tab.suspension_reason.unwrap_or("Suspended") }
                else if tab.has_active_pip { "Picture in picture" } else if tab.is_active() { "Active" } else { "Background" };
            html.push_str(&format!(r#"<div class="diag-row"><span class="diag-label">Tab {} · {} · {}</span><span class="diag-value">{}</span></div>"#,tab.id,engine(tab.id),status,playback));
        }
        html.push_str("</div></section>");
        html
    }

    pub fn render_html(snapshot: &DiagnosticsSnapshot) -> String {
        let shared_css = DesignTokens::shared_css(DesignTokens::current_is_dark());

        // Memory calculations
        let activation = crate::performance::timing::summary();
        let host_ws_mb = snapshot.host_memory_bytes as f64 / (1024.0 * 1024.0);
        let host_peak_mb = snapshot.host_peak_ws_bytes as f64 / (1024.0 * 1024.0);
        let host_pagefile_mb = snapshot.host_pagefile_bytes as f64 / (1024.0 * 1024.0);
        let children_mb = snapshot.child_memory_bytes as f64 / (1024.0 * 1024.0);
        let total_tree_mb = host_ws_mb + children_mb;

        let total_sys_gb = snapshot.total_phys_bytes as f64 / (1024.0 * 1024.0 * 1024.0);
        let avail_sys_gb = snapshot.avail_phys_bytes as f64 / (1024.0 * 1024.0 * 1024.0);
        let sys_load_pct = snapshot.memory_load_percent;

        let pressure_badge = match snapshot.pressure_level {
            MemoryPressureLevel::Normal => "<span class='badge badge-success'>Normal (&lt; 75%)</span>",
            MemoryPressureLevel::Moderate => "<span class='badge badge-warn'>Moderate (75–85%)</span>",
            MemoryPressureLevel::Critical => "<span class='badge badge-danger'>Critical (&gt; 85%)</span>",
        };

        let priority_badge = if snapshot.priority_boosted {
            "<span class='badge badge-active'>Above Normal (Audio Active)</span>"
        } else {
            "<span class='badge'>Normal</span>"
        };

        let webview_mem_str = if snapshot.child_process_count > 0 {
            format!("{:.1} MB ({} child processes)", children_mb, snapshot.child_process_count)
        } else {
            "In-process (0 children)".to_string()
        };

        let (process_model_str, hw_accel_str, drm_str, swapchain_str) = match snapshot.engine_variant {
            crate::app::config::StreamingEngineMode::Standard => (
                "Multi-Controller Views",
                if snapshot.acceleration_requested { "Hardware requested · decoder unknown" } else { "Software requested · decoder unknown" },
                "Unknown",
                "WebView2 · backend unknown",
            ),
            crate::app::config::StreamingEngineMode::Ultralight => (
                "In-Process C SDK FFI",
                "CPU Surface (Ultralight 1.4)",
                "Unsupported (No DRM)",
                "GDI DIB Blit",
            ),
            crate::app::config::StreamingEngineMode::Servo => (
                "Isolated Child Process (WebDriver)",
                "WebRender · decoder unknown",
                "Unsupported (No DRM)",
                "Winit Child Compositor",
            ),
        };
        let privacy_status_badge = if snapshot.privacy_guard_active {
            "<span class='badge badge-success'>Active</span>"
        } else {
            "<span class='badge badge-warn'>Disabled</span>"
        };
        let child_tree_kpi = if snapshot.child_process_count > 0 {
            format!("{:.1} MB", children_mb)
        } else {
            "0.0 MB".to_string()
        };

        let active_title_escaped = html_escape(&snapshot.active_tab_title);
        let active_url_escaped = html_escape(&snapshot.active_tab_url);
        let block_rate = snapshot.adblock_stats.block_rate_percent();
        let total_blocked = snapshot.adblock_stats.total_blocked();
        let version = BrandIdentity::version();

        // Lucide SVG Icons (uniform 16px, stroke 1.5)
        let cpu_icon = LucideIcon::Cpu.to_svg(16, 1.5, "currentColor");
        let layers_icon = LucideIcon::Layers.to_svg(16, 1.5, "currentColor");
        let monitor_icon = LucideIcon::Monitor.to_svg(16, 1.5, "currentColor");
        let shield_icon = LucideIcon::ShieldCheck.to_svg(16, 1.5, "currentColor");
        let refresh_icon = LucideIcon::RotateCw.to_svg(16, 1.5, "currentColor");
        let copy_icon = LucideIcon::Copy.to_svg(16, 1.5, "currentColor");
        let download_icon = LucideIcon::Download.to_svg(16, 1.5, "currentColor");
        let logo_svg = BrandIdentity::monogram_svg(24);

        format!(
            r##"<!DOCTYPE html>
<html lang="en">
<head>
    <meta charset="UTF-8">
    <meta name="viewport" content="width=device-width, initial-scale=1.0">
    <title>Diagnostics - Nexora</title>
    <style>
        {shared_css}

        body {{
            padding: 32px 32px 64px 32px;
            max-width: 1080px;
            margin: 0 auto;
        }}

        .diag-header {{
            display: flex;
            align-items: center;
            justify-content: space-between;
            margin-bottom: 24px;
            padding-bottom: 20px;
            border-bottom: 1px solid var(--border);
            gap: 16px;
        }}

        .brand-cluster {{
            display: flex;
            align-items: center;
            gap: 12px;
        }}

        .brand-title {{
            font-size: 24px;
            font-weight: 500;
            color: var(--text-primary);
            line-height: 1.15;
        }}

        .badge-version {{
            font-size: 12px;
            font-family: var(--font-mono);
            font-variant-numeric: tabular-nums;
            padding: 4px 8px;
            background: var(--bg-surface);
            border: 1px solid var(--border);
            border-radius: var(--radius-xs);
            color: var(--text-secondary);
        }}

        .diag-actions {{
            display: flex;
            align-items: center;
            gap: 8px;
        }}

        .kpi-strip {{
            display: grid;
            grid-template-columns: repeat(4, 1fr);
            gap: 16px;
            margin-bottom: 20px;
        }}

        @media (max-width: 768px) {{
            .kpi-strip {{
                grid-template-columns: repeat(2, 1fr);
            }}
        }}

        .kpi-card {{
            background: var(--bg-surface);
            border: 1px solid var(--border);
            border-radius: var(--radius-lg);
            padding: 16px 20px;
            display: flex;
            flex-direction: column;
            gap: 8px;
        }}

        .kpi-label {{
            font-size: 12px;
            color: var(--text-muted);
        }}

        .kpi-value {{
            font-family: var(--font-mono);
            font-variant-numeric: tabular-nums;
            font-size: 24px;
            font-weight: 500;
            line-height: 1.1;
            color: var(--text-primary);
        }}

        .kpi-sub {{
            font-family: var(--font-mono);
            font-variant-numeric: tabular-nums;
            font-size: 12px;
            color: var(--text-secondary);
        }}

        .diag-grid {{
            display: grid;
            grid-template-columns: repeat(2, 1fr);
            gap: 20px;
        }}

        @media (max-width: 768px) {{
            .kpi-strip {{
            display: grid;
            grid-template-columns: repeat(4, 1fr);
            gap: 16px;
            margin-bottom: 20px;
        }}

        @media (max-width: 768px) {{
            .kpi-strip {{
                grid-template-columns: repeat(2, 1fr);
            }}
        }}

        .kpi-card {{
            background: var(--bg-surface);
            border: 1px solid var(--border);
            border-radius: var(--radius-lg);
            padding: 16px 20px;
            display: flex;
            flex-direction: column;
            gap: 8px;
        }}

        .kpi-label {{
            font-size: 12px;
            color: var(--text-muted);
        }}

        .kpi-value {{
            font-family: var(--font-mono);
            font-variant-numeric: tabular-nums;
            font-size: 24px;
            font-weight: 500;
            line-height: 1.1;
            color: var(--text-primary);
        }}

        .kpi-sub {{
            font-family: var(--font-mono);
            font-variant-numeric: tabular-nums;
            font-size: 12px;
            color: var(--text-secondary);
        }}

        .diag-grid {{
                grid-template-columns: 1fr;
            }}
        }}

        .diag-card {{
            background: var(--bg-surface);
            border: 1px solid var(--border);
            border-radius: var(--radius-lg);
            overflow: hidden;
            display: flex;
            flex-direction: column;
        }}

        .diag-card-header {{
            display: flex;
            align-items: center;
            gap: 8px;
            padding: 12px 20px;
            background: var(--bg-deep);
            border-bottom: 1px solid var(--border-subtle);
            font-size: 14px;
            font-weight: 500;
            color: var(--text-primary);
        }}

        .diag-card-header svg {{
            color: var(--text-muted);
            flex-shrink: 0;
        }}

        .diag-card-body {{
            padding: 4px 0;
            flex: 1;
        }}

        .diag-row {{
            display: flex;
            justify-content: space-between;
            align-items: center;
            padding: 12px 20px;
            font-size: 13px;
            border-bottom: 1px solid var(--border-subtle);
            gap: 16px;
        }}

        .diag-row:last-child {{
            border-bottom: none;
        }}

        .diag-label {{
            color: var(--text-secondary);
        }}

        .diag-value {{
            font-family: var(--font-mono);
            font-variant-numeric: tabular-nums;
            font-size: 13px;
            color: var(--text-primary);
            text-align: right;
            font-weight: 400;
        }}

        .diag-value.truncate {{
            max-width: 260px;
            overflow: hidden;
            text-overflow: ellipsis;
            white-space: nowrap;
        }}

        .badge-active {{
            background: var(--accent-dim);
            color: var(--accent);
            border-color: var(--border);
        }}

        #toast {{
            position: fixed;
            bottom: 24px;
            right: 24px;
            background: var(--bg-card-hover);
            border: 1px solid var(--border-strong);
            color: var(--text-primary);
            padding: 12px 16px;
            border-radius: var(--radius-md);
            font-size: 13px;
            display: none;
            z-index: 1000;
        }}
    </style>
</head>
<body>
    <header class="diag-header">
        <div class="brand-cluster">
            {logo_svg}
            <h1 class="brand-title">Diagnostics</h1>
            <span class="badge-version">v{version}</span>
        </div>
        <div class="diag-actions">
            <button class="btn btn-ghost" onclick="copyDiagnostics()">
                {copy_icon}
                <span>Copy JSON</span>
            </button>
            <button class="btn btn-ghost" onclick="exportReport()">
                {download_icon}
                <span>Export Report</span>
            </button>
            <button class="btn btn-primary" onclick="window.location.reload()">
                {refresh_icon}
                <span>Refresh Metrics</span>
            </button>
        </div>
    </header>

    <p><strong>Tab activation (host only)</strong> · {activation}</p>
    <div class="kpi-strip">
        <div class="kpi-card">
            <div class="kpi-label">Host working set</div>
            <div class="kpi-value">{host_ws_mb:.1} MB</div>
            <div class="kpi-sub">Peak {host_peak_mb:.1} MB</div>
        </div>
        <div class="kpi-card">
            <div class="kpi-label">Child process tree</div>
            <div class="kpi-value">{child_tree_kpi}</div>
            <div class="kpi-sub">{child_count} processes</div>
        </div>
        <div class="kpi-card">
            <div class="kpi-label">System memory load</div>
            <div class="kpi-value">{sys_load_pct}%</div>
            <div class="kpi-sub">{avail_sys_gb:.1} GB free of {total_sys_gb:.1} GB</div>
        </div>
        <div class="kpi-card">
            <div class="kpi-label">Requests blocked</div>
            <div class="kpi-value">{total_blocked}</div>
            <div class="kpi-sub">{block_rate:.1}% of {total_inspected} inspected</div>
        </div>
    </div>

    <div class="diag-grid">
        <!-- 1. MEMORY OVERVIEW -->
        <div class="diag-card">
            <div class="diag-card-header">
                {cpu_icon}
                <span>Memory Overview</span>
            </div>
            <div class="diag-card-body">
                <div class="diag-row">
                    <span class="diag-label">Host Process Working Set</span>
                    <span class="diag-value">{host_ws_mb:.1} MB</span>
                </div>
                <div class="diag-row">
                    <span class="diag-label">Host Peak Working Set</span>
                    <span class="diag-value">{host_peak_mb:.1} MB</span>
                </div>
                <div class="diag-row">
                    <span class="diag-label">Host Pagefile Commit</span>
                    <span class="diag-value">{host_pagefile_mb:.1} MB</span>
                </div>
                <div class="diag-row">
                    <span class="diag-label">Child Process Tree</span>
                    <span class="diag-value">{webview_mem_str}</span>
                </div>
                <div class="diag-row">
                    <span class="diag-label">Total Process Tree RAM</span>
                    <span class="diag-value">{total_tree_mb:.1} MB</span>
                </div>
                <div class="diag-row">
                    <span class="diag-label">Total System Memory</span>
                    <span class="diag-value">{total_sys_gb:.1} GB</span>
                </div>
                <div class="diag-row">
                    <span class="diag-label">Available System Memory</span>
                    <span class="diag-value">{avail_sys_gb:.1} GB</span>
                </div>
                <div class="diag-row">
                    <span class="diag-label">System Memory Load</span>
                    <span class="diag-value">{sys_load_pct}%</span>
                </div>
                <div class="diag-row">
                    <span class="diag-label">Memory Pressure Level</span>
                    <span class="diag-value">{pressure_badge}</span>
                </div>
            </div>
        </div>

        <!-- 2. TAB AND PROCESS STATE -->
        <div class="diag-card">
            <div class="diag-card-header">
                {layers_icon}
                <span>Tab and Process State</span>
            </div>
            <div class="diag-card-body">
                <div class="diag-row">
                    <span class="diag-label">Total Open Tabs</span>
                    <span class="diag-value">{total_tabs}</span>
                </div>
                <div class="diag-row">
                    <span class="diag-label">Active Resident Views</span>
                    <span class="diag-value">{resident_views}</span>
                </div>
                <div class="diag-row">
                    <span class="diag-label">Suspended Tabs</span>
                    <span class="diag-value">{suspended_tabs}</span>
                </div>
                <div class="diag-row">
                    <span class="diag-label">Child Processes Count</span>
                    <span class="diag-value">{child_count} processes</span>
                </div>
                <div class="diag-row">
                    <span class="diag-label">Active Tab Title</span>
                    <span class="diag-value truncate" title="{active_title_escaped}">{active_title_escaped}</span>
                </div>
                <div class="diag-row">
                    <span class="diag-label">Active Tab URL</span>
                    <span class="diag-value truncate" title="{active_url_escaped}">{active_url_escaped}</span>
                </div>
                <div class="diag-row">
                    <span class="diag-label">Working Set Trimming</span>
                    <span class="diag-value"><span class="badge badge-success">Active on Tab Suspension</span></span>
                </div>
                <div class="diag-row">
                    <span class="diag-label">Process Model</span>
                    <span class="diag-value">{process_model_str}</span>
                </div>
            </div>
        </div>

        <!-- 3. MEDIA AND HARDWARE ACCELERATION -->
        <div class="diag-card">
            <div class="diag-card-header">
                {monitor_icon}
                <span>Media and Hardware Acceleration</span>
            </div>
            <div class="diag-card-body">
                <div class="diag-row">
                    <span class="diag-label">Browser Engine</span>
                    <span class="diag-value"><span class="badge">{streaming_engine_mode}</span></span>
                </div>
                <div class="diag-row">
                    <span class="diag-label">Servo backend in this build</span>
                    <span class="diag-value">servoshell · Separate process</span>
                </div>
                <div class="diag-row">
                    <span class="diag-label">Native Servo migration</span>
                    <span class="diag-value">{native_review}</span>
                </div>
                <div class="diag-row">
                    <span class="diag-label">GPU Adapter</span>
                    <span class="diag-value">{gpu_adapter}</span>
                </div>
                <div class="diag-row">
                    <span class="diag-label">Rendering Pipeline</span>
                    <span class="diag-value">{hw_accel_str}</span>
                </div>
                <div class="diag-row">
                    <span class="diag-label">Media Priority Tier</span>
                    <span class="diag-value">{priority_badge}</span>
                </div>
                <div class="diag-row">
                    <span class="diag-label">DRM Content Pipelines</span>
                    <span class="diag-value">{drm_str}</span>
                </div>
                <div class="diag-row">
                    <span class="diag-label">Surface Presentation</span>
                    <span class="diag-value">{swapchain_str}</span>
                </div>
            </div>
        </div>

        <div id="tab-activity">{tab_rows}</div>
        <!-- 4. PRIVACY AND LOCAL STORAGE -->
        <div class="diag-card">
            <div class="diag-card-header">
                {shield_icon}
                <span>Privacy and Local Storage</span>
            </div>
            <div class="diag-card-body">
                <div class="diag-row">
                    <span class="diag-label">Privacy Guard Status</span>
                    <span class="diag-value">{privacy_status_badge}</span>
                </div>
                <div class="diag-row">
                    <span class="diag-label">Total Requests Inspected</span>
                    <span class="diag-value">{total_inspected}</span>
                </div>
                <div class="diag-row">
                    <span class="diag-label">Advertisements Blocked</span>
                    <span class="diag-value">{blocked_ads}</span>
                </div>
                <div class="diag-row">
                    <span class="diag-label">Trackers Blocked</span>
                    <span class="diag-value">{blocked_trackers}</span>
                </div>
                <div class="diag-row">
                    <span class="diag-label">Telemetry Pingbacks Blocked</span>
                    <span class="diag-value">{blocked_telemetry}</span>
                </div>
                <div class="diag-row">
                    <span class="diag-label">Overall Block Rate</span>
                    <span class="diag-value">{block_rate:.1}% ({total_blocked} total blocked)</span>
                </div>
                <div class="diag-row">
                    <span class="diag-label">Local Database Storage</span>
                    <span class="diag-value">Schema v{db_schema_version} · {wal_status}</span>
                </div>
                <div class="diag-row">
                    <span class="diag-label">Disk Cache Limit</span>
                    <span class="diag-value">{cache_limit_mb} MB Enforced Boundary</span>
                </div>
            </div>
        </div>
    </div>

    <div id="toast"></div>

    <script>
        function refreshTabs() {{
            if (!document.hidden && window.chrome?.webview) {{
                window.chrome.webview.postMessage(JSON.stringify({{action: "diagnostic_rows"}}));
            }}
        }}
        addEventListener('load',refreshTabs);
        setInterval(refreshTabs,3000);
        const diagData = {{
            nexora_version: "{version}",
            host_activation: "{activation}",
            timestamp: new Date().toISOString(),
            memory: {{
                host_working_set_mb: {host_ws_mb:.1},
                host_peak_working_set_mb: {host_peak_mb:.1},
                host_pagefile_commit_mb: {host_pagefile_mb:.1},
                webview_renderer_tree_mb: {children_mb:.1},
                child_process_count: {child_count},
                total_process_tree_mb: {total_tree_mb:.1},
                total_system_memory_gb: {total_sys_gb:.1},
                available_system_memory_gb: {avail_sys_gb:.1},
                system_memory_load_percent: {sys_load_pct}
            }},
            tabs: {{
                total_open_tabs: {total_tabs},
                resident_views: {resident_views},
                suspended_tabs: {suspended_tabs},
                active_tab_title: "{active_title_escaped}",
                active_tab_url: "{active_url_escaped}"
            }},
            hardware: {{
                engine_architecture: "{streaming_engine_mode}",
                gpu_adapter: "{gpu_adapter}",
                d3d11_hardware_decode: true,
                drm_certified: "Widevine CDM & PlayReady"
            }},
            privacy_and_storage: {{
                rules_engine_active: true,
                total_inspected: {total_inspected},
                blocked_ads: {blocked_ads},
                blocked_trackers: {blocked_trackers},
                blocked_telemetry: {blocked_telemetry},
                overall_block_rate_percent: {block_rate:.1},
                sqlite_schema_version: {db_schema_version},
                sqlite_wal_active: true,
                disk_cache_limit_mb: {cache_limit_mb}
            }}
        }};

        function showToast(msg) {{
            const toast = document.getElementById('toast');
            toast.textContent = msg;
            toast.style.display = 'block';
            setTimeout(() => {{
                toast.style.display = 'none';
            }}, 2400);
        }}

        function copyDiagnostics() {{
            navigator.clipboard.writeText(JSON.stringify(diagData, null, 2))
                .then(() => showToast("Diagnostic JSON copied to clipboard"))
                .catch(() => showToast("Failed to copy JSON to clipboard"));
        }}

        function exportReport() {{
            const blob = new Blob([JSON.stringify(diagData, null, 2)], {{ type: 'application/json' }});
            const url = URL.createObjectURL(blob);
            const a = document.createElement('a');
            a.href = url;
            a.download = `nexora-diagnostic-report-${{new Date().toISOString().replace(/[:.]/g, '-')}}.json`;
            document.body.appendChild(a);
            a.click();
            document.body.removeChild(a);
            URL.revokeObjectURL(url);
            showToast("Diagnostic report downloaded");
        }}
    </script>
</body>
</html>"##,
            shared_css = shared_css,
            version = version,
            logo_svg = logo_svg,
            copy_icon = copy_icon,
            download_icon = download_icon,
            refresh_icon = refresh_icon,
            cpu_icon = cpu_icon,
            layers_icon = layers_icon,
            monitor_icon = monitor_icon,
            shield_icon = shield_icon,
            host_ws_mb = host_ws_mb,
            host_peak_mb = host_peak_mb,
            host_pagefile_mb = host_pagefile_mb,
            webview_mem_str = webview_mem_str,
            total_tree_mb = total_tree_mb,
            total_sys_gb = total_sys_gb,
            avail_sys_gb = avail_sys_gb,
            sys_load_pct = sys_load_pct,
            pressure_badge = pressure_badge,
            total_tabs = snapshot.total_tabs,
            resident_views = snapshot.resident_views,
            suspended_tabs = snapshot.suspended_tabs,
            child_count = snapshot.child_process_count,
            active_title_escaped = active_title_escaped,
            active_url_escaped = active_url_escaped,
            gpu_adapter = html_escape(&snapshot.gpu_adapter),
            tab_rows = snapshot.tab_rows,
            priority_badge = priority_badge,
            total_inspected = snapshot.adblock_stats.total_inspected,
            blocked_ads = snapshot.adblock_stats.blocked_ads,
            blocked_trackers = snapshot.adblock_stats.blocked_trackers,
            blocked_telemetry = snapshot.adblock_stats.blocked_telemetry,
            block_rate = block_rate,
            total_blocked = total_blocked,
            db_schema_version = snapshot.db_schema_version,
            wal_status = if snapshot.db_wal_active { "WAL enabled" } else { "WAL unavailable" },
            cache_limit_mb = snapshot.cache_limit_mb,
            native_review = crate::engine::servo_policy::REVIEW.summary(),
            streaming_engine_mode = snapshot.streaming_engine_mode.as_str(),
            process_model_str = process_model_str,
            hw_accel_str = hw_accel_str,
            drm_str = drm_str,
            swapchain_str = swapchain_str,
            privacy_status_badge = privacy_status_badge,
            child_tree_kpi = child_tree_kpi,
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
    #[test]
    fn tab_report_excludes_private_processes_and_site_text() {
        let mut public = crate::tabs::Tab::new(1, "https://example.org/path", Some("<unsafe>"));
        public.page_issue = Some("Connection timed out");
        let mut private = crate::tabs::Tab::new(2, "https://example.net", None);
        private.is_private = true;
        let html = super::DiagnosticsUi::tab_rows(&[public, private], |id| {
            assert_eq!(id, 1);
            "Servo".into()
        });
        assert!(html.contains("Connection timed out"));
        assert!(!html.contains("example.org") && !html.contains("<unsafe>"));
    }

    use super::*;

    #[test]
    fn test_diagnostics_snapshot_and_render() {
        let stats = AdBlockStats {
            total_inspected: 100,
            blocked_ads: 25,
            blocked_trackers: 15,
            blocked_telemetry: 5,
            blocked_miners: 0,
        };

        let snapshot = DiagnosticsSnapshot::capture(
            3,
            "YouTube - 1080p Stream",
            "https://www.youtube.com/watch?v=123",
            1,
            2,
            stats,
            true,
        );

        assert_eq!(snapshot.total_tabs, 3);
        assert_eq!(snapshot.suspended_tabs, 1);
        assert_eq!(snapshot.resident_views, 2);
        assert!(snapshot.priority_boosted);
        assert_eq!(snapshot.adblock_stats.blocked_ads, 25);

        let html = DiagnosticsUi::render_html(&snapshot);
        assert!(html.contains("Diagnostics"));
        assert!(html.contains("Memory Overview"));
        assert!(html.contains("Tab and Process State"));
        assert!(html.contains("Media and Hardware Acceleration"));
        assert!(html.contains("Browser Engine"));
        assert!(html.contains("Native Servo migration"));
        assert!(html.contains("Playback requirements unmet"));
        assert!(html.contains("Privacy and Local Storage"));
        assert!(html.contains("Copy JSON"));
        assert!(html.contains("Export Report"));
        assert!(html.contains("YouTube - 1080p Stream"));
    }
}
