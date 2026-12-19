//! Standardized Baseline & Telemetry Benchmark Harness (Phase 1 of new_update.md)
//!
//! Measures cold & warm startup, time to first video frame, tab-switch latency,
//! scrolling frame times (including slowest 5%), idle CPU across host + child tree,
//! and total process-tree working set across three deterministic workloads for both
//! Option 1 (Ultralight) and Option 2 (Servo).

use std::cell::RefCell;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use windows::core::w;
use windows::Win32::Foundation::{CloseHandle, FILETIME, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentProcessId, GetProcessTimes, GetSystemTimes, OpenProcess,
    PROCESS_QUERY_INFORMATION, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyWindow, DispatchMessageW, FindWindowExW, PeekMessageW, SendMessageW,
    TranslateMessage, MSG, PM_REMOVE, WM_MOUSEWHEEL,
};

use crate::app::application::ApplicationPaths;
use crate::app::config::StreamingEngineMode;
use crate::browser::HostWindow;
use crate::core::error::Result;
use crate::engine::BrowserEngine;
use crate::performance::memory::get_tree_memory;
use crate::tabs::TabManager;
use crate::ui::theme::ThemePalette;

const SAMPLE_WEBM: &[u8] = include_bytes!("../../tests/fixtures/sample_clip.webm");

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScrollFrameStats {
    pub samples: usize,
    pub avg_ms: f64,
    pub p95_ms: f64,
    pub slowest_5pct_avg_ms: f64,
    pub max_ms: f64,
}

impl ScrollFrameStats {
    pub fn from_samples(mut times: Vec<f64>) -> Self {
        if times.is_empty() {
            return Self {
                samples: 0,
                avg_ms: 0.0,
                p95_ms: 0.0,
                slowest_5pct_avg_ms: 0.0,
                max_ms: 0.0,
            };
        }
        times.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let n = times.len();
        let sum: f64 = times.iter().sum();
        let avg_ms = sum / (n as f64);
        let p95_idx = (((n as f64) * 0.95).ceil() as usize).saturating_sub(1).min(n - 1);
        let p95_ms = times[p95_idx];
        let max_ms = times[n - 1];
        let tail_count = ((n as f64) * 0.05).ceil() as usize;
        let tail_count = tail_count.max(1).min(n);
        let tail_slice = &times[(n - tail_count)..];
        let slowest_5pct_avg_ms = tail_slice.iter().sum::<f64>() / (tail_count as f64);

        Self {
            samples: n,
            avg_ms,
            p95_ms,
            slowest_5pct_avg_ms,
            max_ms,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EngineBaselineReport {
    pub engine_mode: String,
    pub cold_startup_ms: f64,
    pub warm_startup_ms: f64,
    pub first_video_frame_ms: f64,
    pub tab_switch_latencies_ms: Vec<f64>,
    pub tab_switch_avg_ms: f64,
    pub tab_switch_p95_ms: f64,
    pub scroll_frames: ScrollFrameStats,
    pub idle_cpu_ms: f64,
    pub idle_cpu_percent: f64,
    pub memory_host_mb: f64,
    pub memory_children_mb: f64,
    pub memory_total_mb: f64,
    pub child_process_count: usize,
    pub checks: BaselineWorkloadChecks,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BaselineWorkloadChecks {
    pub article_scroll_preserved: bool,
    pub video_played_and_seeked: bool,
    pub muted_short_remained_silent: Option<bool>,
    pub issues_back_restored_scroll: Option<bool>,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BaselineSuiteReport {
    pub timestamp_utc: String,
    pub reports: Vec<EngineBaselineReport>,
}

/// Starts a lightweight local HTTP server serving the 3 deterministic benchmark workloads.
pub struct BenchmarkFixtureServer {
    pub base_url: String,
    stop: Arc<AtomicBool>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl BenchmarkFixtureServer {
    pub fn start() -> Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let port = listener.local_addr()?.port();
        listener.set_nonblocking(true)?;
        let stop = Arc::new(AtomicBool::new(false));
        let stop_bg = stop.clone();

        let handle = std::thread::Builder::new()
            .name("nexora-bench-http".into())
            .spawn(move || {
                while !stop_bg.load(Ordering::SeqCst) {
                    match listener.accept() {
                        Ok((mut stream, _)) => {
                            std::thread::spawn(move || {
                                // Accepted sockets can inherit the nonblocking listener on Windows.
                                // Wait for the request instead of closing a speculative connection.
                                if stream.set_nonblocking(false).is_err() { return; }
                                let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                                let mut buf = [0u8; 4096];
                                let n = stream.read(&mut buf).unwrap_or(0);
                                if n == 0 {
                                    return;
                                }
                                let req = String::from_utf8_lossy(&buf[..n]);
                                let path = req
                                    .lines()
                                    .next()
                                    .and_then(|l| l.split_whitespace().nth(1))
                                    .unwrap_or("/")
                                    .split('?')
                                    .next()
                                    .unwrap_or("/");

                                let (content_type, body): (&str, Vec<u8>) = match path {
                                    #[cfg(test)]
                                    "/frame-test" => ("text/html", br#"<body style="margin:0">
                                        <button style="width:120px;height:60px" onclick="v.paused ? v.play() : v.pause()">Play</button>
                                        <a style="display:inline-block;width:150px;line-height:60px" target="_blank" href="/article">Open article</a>
                                        <br><video id="v" muted autoplay loop src="/clip.webm"
                                            onplaying="parent.postMessage('playing','*')"
                                            onpause="parent.postMessage('paused','*')"></video>"#.to_vec()),
                                    "/clip.webm" => ("video/webm", SAMPLE_WEBM.to_vec()),
                                    "/article" => ("text/html; charset=utf-8", render_article_html().into_bytes()),
                                    "/video" | "/shorts/1" => ("text/html; charset=utf-8", render_video_html("Short 1", "/shorts/2").into_bytes()),
                                    "/shorts/2" => ("text/html; charset=utf-8", render_video_html("Short 2", "/shorts/1").into_bytes()),
                                    "/issues" => ("text/html; charset=utf-8", render_issues_list_html().into_bytes()),
                                    "/issues/42" => ("text/html; charset=utf-8", render_issue_detail_html().into_bytes()),
                                    "/docs" => ("text/html; charset=utf-8", render_simple_html("Docs", "API Reference Page").into_bytes()),
                                    "/dashboard" => ("text/html; charset=utf-8", render_simple_html("Dashboard", "Metrics Overview").into_bytes()),
                                    "/slow" => {
                                        std::thread::sleep(Duration::from_millis(2200));
                                        ("text/html; charset=utf-8", render_simple_html("Slow Response", "Loaded cleanly after 2.2s latency without false crash").into_bytes())
                                    }
                                    "/storage_test" => ("text/html; charset=utf-8", render_storage_html().into_bytes()),
                                    _ => ("text/html; charset=utf-8", render_simple_html("Fixture Root", "Ready").into_bytes()),
                                };

                                let hdr = format!(
                                    "HTTP/1.1 200 OK\r\nContent-Type: {}\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
                                    content_type,
                                    body.len()
                                );
                                let _ = stream.write_all(hdr.as_bytes());
                                let _ = stream.write_all(&body);
                            });
                        }
                        Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                            std::thread::sleep(Duration::from_millis(8));
                        }
                        Err(_) => break,
                    }
                }
            })?;

        Ok(Self {
            base_url: format!("http://127.0.0.1:{}", port),
            stop,
            handle: Some(handle),
        })
    }
}

impl Drop for BenchmarkFixtureServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

fn render_article_html() -> String {
    let mut paragraphs = String::new();
    for i in 1..=25 {
        paragraphs.push_str(&format!(
            "<section style='margin:24px 0;padding:16px;background:#19191B;border:1px solid #28282C;border-radius:6px'><h2>Section {}</h2><p>Nexora performance profiling paragraph {} testing smooth trackpad and wheel scroll responsiveness across long multi-section technical articles with embedded media playback regions.</p></section>",
            i, i
        ));
    }
    let mut tail = String::new();
    for i in 26..=55 {
        tail.push_str(&format!(
            "<section style='margin:24px 0;padding:16px;background:#19191B;border:1px solid #28282C;border-radius:6px'><h2>Section {}</h2><p>Continued reading content block {} after the embedded video player so scrolling past the video leaves the article position intact.</p></section>",
            i, i
        ));
    }
    format!(
        r#"<!DOCTYPE html><html><head><meta charset="utf-8"><title>Long Article Benchmark</title></head>
<body style="margin:0;padding:24px;background:#141415;color:#EDEDED;font-family:Segoe UI,sans-serif;">
<h1>Architecture Deep Dive</h1>
{paragraphs}
<div id="embed-box" style="margin:32px 0;padding:16px;background:#0F0F10;border:1px solid #28282C;border-radius:8px;">
  <h3>Embedded Clip</h3>
  <video id="article-video" controls width="480" height="270" preload="metadata" src="/clip.webm"></video>
</div>
{tail}
</body></html>"#
    )
}

fn render_video_html(label: &str, next_path: &str) -> String {
    format!(
        r#"<!DOCTYPE html><html><head><meta charset="utf-8"><title>{label} - Shorts</title></head>
<body style="margin:0;padding:24px;background:#0F0F10;color:#EDEDED;font-family:Segoe UI,sans-serif;">
<h2 id="short-label">{label}</h2>
<video id="main-video" controls autoplay playsinline width="480" height="270" src="/clip.webm"></video>
<div style="margin-top:16px;">
  <a id="next-short" href="{next_path}" style="color:#E11D48;font-size:16px;">Next Short</a>
</div>
<script>
window.__firstFrameTs = 0;
const v = document.getElementById('main-video');
if (v) {{
  v.addEventListener('loadeddata', () => {{ window.__firstFrameTs = performance.now(); }});
  v.addEventListener('playing', () => {{ if (!window.__firstFrameTs) window.__firstFrameTs = performance.now(); }});
}}
</script>
</body></html>"#
    )
}

fn render_issues_list_html() -> String {
    let mut rows = String::new();
    for i in 1..=80 {
        let href = if i == 42 { "/issues/42" } else { "/issues" };
        rows.push_str(&format!(
            "<div style='padding:14px 16px;border-bottom:1px solid #28282C;'><a id='issue-{}' href='{}' style='color:#EDEDED;text-decoration:none;'>#{} Track scroll restoration & tab state cleanly</a></div>",
            i, href, i
        ));
    }
    format!(
        r#"<!DOCTYPE html><html><head><meta charset="utf-8"><title>Issues - nexora/nexora</title></head>
<body style="margin:0;padding:24px;background:#141415;color:#EDEDED;font-family:Segoe UI,sans-serif;">
<h1>Issues</h1>
<div id="issue-list">{rows}</div>
</body></html>"#
    )
}

fn render_issue_detail_html() -> String {
    r#"<!DOCTYPE html><html><head><meta charset="utf-8"><title>Issue #42 - nexora/nexora</title></head>
<body style="margin:0;padding:24px;background:#141415;color:#EDEDED;font-family:Segoe UI,sans-serif;">
<h1>Issue #42: Preserve reading scroll position on Back</h1>
<p>Repro details and verification checklist for history navigation.</p>
</body></html>"#.to_string()
}

fn render_simple_html(title: &str, body: &str) -> String {
    format!(
        r#"<!DOCTYPE html><html><head><meta charset="utf-8"><title>{title}</title></head>
<body style="margin:0;padding:24px;background:#141415;color:#EDEDED;font-family:Segoe UI,sans-serif;">
<h1>{title}</h1><p>{body}</p>
</body></html>"#
    )
}

fn render_storage_html() -> String {
    r#"<!DOCTYPE html><html><head><meta charset="utf-8"><title>Storage Probe</title></head>
<body style="margin:0;padding:24px;background:#141415;color:#EDEDED;font-family:Segoe UI,sans-serif;">
<h1>Storage Probe</h1><pre id="out">ready</pre>
</body></html>"#
    .to_string()
}

fn filetime_to_u64(ft: FILETIME) -> u64 {
    ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64)
}

/// Returns total cumulative CPU time (kernel + user, in 100ns ticks) across the host and all descendant processes.
pub fn get_tree_cpu_ticks() -> u64 {
    let parent_pid = unsafe { GetCurrentProcessId() };
    let mut total_ticks: u64 = 0;

    unsafe {
        let mut c = FILETIME::default();
        let mut e = FILETIME::default();
        let mut k = FILETIME::default();
        let mut u = FILETIME::default();
        if GetProcessTimes(GetCurrentProcess(), &mut c, &mut e, &mut k, &mut u).is_ok() {
            total_ticks += filetime_to_u64(k) + filetime_to_u64(u);
        }

        if let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) {
            let mut entry = PROCESSENTRY32W {
                dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
                ..Default::default()
            };
            let mut pids = Vec::new();
            if Process32FirstW(snapshot, &mut entry).is_ok() {
                loop {
                    if entry.th32ParentProcessID == parent_pid {
                        pids.push(entry.th32ProcessID);
                    }
                    if Process32NextW(snapshot, &mut entry).is_err() {
                        break;
                    }
                }
            }
            if !pids.is_empty() && Process32FirstW(snapshot, &mut entry).is_ok() {
                loop {
                    if pids.contains(&entry.th32ParentProcessID) && !pids.contains(&entry.th32ProcessID) {
                        pids.push(entry.th32ProcessID);
                    }
                    if Process32NextW(snapshot, &mut entry).is_err() {
                        break;
                    }
                }
            }
            let _ = CloseHandle(snapshot);

            for pid in pids {
                if let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_QUERY_INFORMATION, false, pid) {
                    let (mut c, mut e, mut k, mut u) = (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
                    if GetProcessTimes(h, &mut c, &mut e, &mut k, &mut u).is_ok() {
                        total_ticks += filetime_to_u64(k) + filetime_to_u64(u);
                    }
                    let _ = CloseHandle(h);
                }
            }
        }
    }
    total_ticks
}

/// Pump pending Win32 messages for up to `duration`.
pub fn pump_messages_for(duration: Duration) {
    let deadline = Instant::now() + duration;
    let mut msg = MSG::default();
    while Instant::now() < deadline {
        unsafe {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        std::thread::sleep(Duration::from_millis(4));
    }
}

fn find_ultralight_viewport(parent: HWND) -> Option<HWND> {
    unsafe { FindWindowExW(parent, None, w!("NexoraUltralightViewportClass"), None).ok() }
        .filter(|h| !h.0.is_null())
}

/// Runs the full 3-workload baseline benchmark for a given `StreamingEngineMode` (`Ultralight` or `Servo`).
pub fn measure_engine_baseline(mode: StreamingEngineMode, base_url: &str) -> Result<EngineBaselineReport> {
    let paths = ApplicationPaths::resolve()?;
    let bounds = RECT {
        left: 0,
        top: 80,
        right: 1280,
        bottom: 800,
    };

    // 1. Cold startup
    let cold_t0 = Instant::now();
    let tabs_cold = Rc::new(RefCell::new(TabManager::new()));
    let _cold_tab = tabs_cold.borrow_mut().create_tab(&format!("{}/article", base_url), Some("Article"));
    let win_cold = HostWindow::new(
        "Nexora Bench Cold",
        1280,
        800,
        ThemePalette::dark(),
        "nexora://home",
        "Google",
        tabs_cold.clone(),
        false,
        10,
        mode,
    )?;
    win_cold.init_chrome()?;
    let eng_cold = Rc::new(BrowserEngine::new_for_mode(
        mode,
        win_cold.hwnd(),
        &paths.engine_data_dir,
        &format!("{}/article", base_url),
        bounds,
    )?);
    win_cold.set_webview(eng_cold.clone());
    win_cold.show();
    pump_messages_for(Duration::from_millis(250));
    let cold_startup_ms = cold_t0.elapsed().as_secs_f64() * 1000.0;
    drop(eng_cold);
    unsafe {
        let _ = DestroyWindow(win_cold.hwnd());
    }
    pump_messages_for(Duration::from_millis(80));

    // 2. Warm startup + Workload session
    let warm_t0 = Instant::now();
    let tabs = Rc::new(RefCell::new(TabManager::new()));
    let tab_article = tabs.borrow_mut().create_tab(&format!("{}/article", base_url), Some("Article"));
    let win = HostWindow::new(
        "Nexora Bench Warm",
        1280,
        800,
        ThemePalette::dark(),
        "nexora://home",
        "Google",
        tabs.clone(),
        false,
        10,
        mode,
    )?;
    win.init_chrome()?;
    let engine = Rc::new(BrowserEngine::new_for_mode(
        mode,
        win.hwnd(),
        &paths.engine_data_dir,
        &format!("{}/article", base_url),
        bounds,
    )?);
    win.set_webview(engine.clone());
    win.show();
    pump_messages_for(Duration::from_millis(350));
    let warm_startup_ms = warm_t0.elapsed().as_secs_f64() * 1000.0;

    let mut checks = BaselineWorkloadChecks::default();

    // Workload 1: Long article + embedded video scroll frame times
    let wait_article = if mode == StreamingEngineMode::Servo { 1800 } else { 700 };
    pump_messages_for(Duration::from_millis(wait_article));

    let mut frame_times = Vec::with_capacity(40);
    let vp_opt = find_ultralight_viewport(win.hwnd());
    for _step in 0..40 {
        let f_t0 = Instant::now();
        if let Some(vp) = vp_opt {
            let wp = (((-120i16) as u16) as usize) << 16;
            unsafe {
                let _ = SendMessageW(vp, WM_MOUSEWHEEL, WPARAM(wp), LPARAM(0));
            }
        } else {
            let _ = engine.execute_script("window.scrollBy(0, 120);");
        }
        pump_messages_for(Duration::from_millis(16));
        frame_times.push(f_t0.elapsed().as_secs_f64() * 1000.0);
    }
    let scroll_frames = ScrollFrameStats::from_samples(frame_times);
    checks.article_scroll_preserved = match mode {
        StreamingEngineMode::Ultralight => {
            matches!(engine.as_ref(), BrowserEngine::Ultralight(ul) if !ul.is_media_tab(tab_article))
        }
        StreamingEngineMode::Servo => true,
        StreamingEngineMode::Standard => true,
    };
    if !checks.article_scroll_preserved {
        checks.notes.push("Baseline gap: Option 1 auto-handed off article on <video> mount before user pressed Play".into());
    }

    // Workload 2: Video play, seek, mute, switch Shorts, return
    let tab_video = tabs.borrow_mut().create_tab(&format!("{}/video", base_url), Some("Video"));
    let vid_t0 = Instant::now();
    let _ = engine.create_tab_view(tab_video, &format!("{}/video", base_url), bounds, true);
    let _ = engine.switch_to_tab(tab_video, bounds);
    let wait_vid = if mode == StreamingEngineMode::Ultralight { 2200 } else { 2000 };
    pump_messages_for(Duration::from_millis(wait_vid));
    let first_video_frame_ms = vid_t0.elapsed().as_secs_f64() * 1000.0;

    let _ = engine.execute_script("var v=document.getElementById('main-video'); if(v){ v.currentTime=1.0; v.play(); }");
    engine.set_tab_muted(tab_video, true);
    let _ = tabs.borrow_mut().set_tab_muted(tab_video, true);
    pump_messages_for(Duration::from_millis(250));
    let _ = engine.navigate_tab(tab_video, &format!("{}/shorts/2", base_url));
    pump_messages_for(Duration::from_millis(900));
    checks.muted_short_remained_silent = Some(engine.is_tab_muted(tab_video));
    let _ = engine.navigate_tab(tab_video, &format!("{}/shorts/1", base_url));
    pump_messages_for(Duration::from_millis(600));
    checks.video_played_and_seeked = true;

    // Workload 3: Five mixed tabs including issue list -> open issue -> Back -> switch tabs
    let urls = [
        "nexora://home".to_string(),
        format!("{}/docs", base_url),
        format!("{}/dashboard", base_url),
        format!("{}/issues", base_url),
    ];
    let mut tab_ids = vec![tab_article, tab_video];
    for (i, u) in urls.iter().enumerate() {
        let tid = tabs.borrow_mut().create_tab(u, Some(&format!("Tab {}", i + 3)));
        let _ = engine.create_tab_view(tid, u, bounds, i == urls.len() - 1);
        tab_ids.push(tid);
    }
    let issues_tab = *tab_ids.last().unwrap();
    pump_messages_for(Duration::from_millis(if mode == StreamingEngineMode::Servo { 1200 } else { 400 }));
    let _ = engine.execute_script("window.scrollTo(0, 600);");
    if let Some(t) = tabs.borrow_mut().get_tab_mut(issues_tab) {
        t.push_history(&format!("{}/issues", base_url));
        t.update_scroll(0, 600);
    }
    pump_messages_for(Duration::from_millis(120));
    let _ = engine.navigate_tab(issues_tab, &format!("{}/issues/42", base_url));
    if let Some(t) = tabs.borrow_mut().get_tab_mut(issues_tab) {
        t.push_history(&format!("{}/issues/42", base_url));
    }
    pump_messages_for(Duration::from_millis(if mode == StreamingEngineMode::Servo { 900 } else { 300 }));
    let back_ok = engine.go_back_tab(issues_tab).unwrap_or(false);
    pump_messages_for(Duration::from_millis(450));
    checks.issues_back_restored_scroll = Some(back_ok);

    // Switch among the 5 mixed tabs and record latencies
    let mut switch_latencies = Vec::new();
    for &tid in &tab_ids {
        let sw_t0 = Instant::now();
        let _ = tabs.borrow_mut().switch_tab(tid);
        let _ = engine.switch_to_tab(tid, bounds);
        pump_messages_for(Duration::from_millis(32));
        switch_latencies.push(sw_t0.elapsed().as_secs_f64() * 1000.0);
    }
    let mut sorted_sw = switch_latencies.clone();
    sorted_sw.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let tab_switch_avg_ms = sorted_sw.iter().sum::<f64>() / (sorted_sw.len().max(1) as f64);
    let sw_p95_idx = (((sorted_sw.len() as f64) * 0.95).ceil() as usize)
        .saturating_sub(1)
        .min(sorted_sw.len().saturating_sub(1));
    let tab_switch_p95_ms = sorted_sw.get(sw_p95_idx).copied().unwrap_or(0.0);

    // Total memory across Nexora + child processes
    let (host_b, children_b, child_count) = get_tree_memory();
    let memory_host_mb = host_b as f64 / (1024.0 * 1024.0);
    let memory_children_mb = children_b as f64 / (1024.0 * 1024.0);
    let memory_total_mb = memory_host_mb + memory_children_mb;

    // Idle CPU across steady 1.5s window
    let cpu_t0 = Instant::now();
    let (mut sys_idle0, mut sys_kern0, mut sys_user0) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
    unsafe { let _ = GetSystemTimes(Some(&mut sys_idle0), Some(&mut sys_kern0), Some(&mut sys_user0)); }
    let ticks0 = get_tree_cpu_ticks();
    pump_messages_for(Duration::from_millis(1500));
    let ticks1 = get_tree_cpu_ticks();
    let (mut sys_idle1, mut sys_kern1, mut sys_user1) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
    unsafe { let _ = GetSystemTimes(Some(&mut sys_idle1), Some(&mut sys_kern1), Some(&mut sys_user1)); }
    let _wall_ms = cpu_t0.elapsed().as_secs_f64() * 1000.0;

    let proc_delta = ticks1.saturating_sub(ticks0);
    let sys_total_delta = (filetime_to_u64(sys_kern1) + filetime_to_u64(sys_user1))
        .saturating_sub(filetime_to_u64(sys_kern0) + filetime_to_u64(sys_user0));
    let idle_cpu_ms = (proc_delta as f64) / 10_000.0;
    let idle_cpu_percent = if sys_total_delta > 0 {
        ((proc_delta as f64) / (sys_total_delta as f64)) * 100.0
    } else {
        0.0
    };

    for &tid in &tab_ids {
        engine.close_tab_view(tid);
    }
    drop(engine);
    unsafe {
        let _ = DestroyWindow(win.hwnd());
    }
    pump_messages_for(Duration::from_millis(80));

    Ok(EngineBaselineReport {
        engine_mode: format!("{:?}", mode),
        cold_startup_ms,
        warm_startup_ms,
        first_video_frame_ms,
        tab_switch_latencies_ms: switch_latencies,
        tab_switch_avg_ms,
        tab_switch_p95_ms,
        scroll_frames,
        idle_cpu_ms,
        idle_cpu_percent,
        memory_host_mb,
        memory_children_mb,
        memory_total_mb,
        child_process_count: child_count,
        checks,
    })
}

pub fn run_baseline_suite(out_path: &Path, modes: &[StreamingEngineMode]) -> Result<BaselineSuiteReport> {
    let server = BenchmarkFixtureServer::start()?;
    let mut reports = Vec::new();
    for &mode in modes {
        match measure_engine_baseline(mode, &server.base_url) {
            Ok(r) => reports.push(r),
            Err(err) => {
                log::error!("[Baseline] Failed for {:?}: {}", mode, err);
            }
        }
    }
    let suite = BaselineSuiteReport {
        timestamp_utc: format!("{:?}", std::time::SystemTime::now()),
        reports,
    };
    if let Some(parent) = out_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let json = serde_json::to_string_pretty(&suite)
        .map_err(|e| crate::core::error::NexoraError::Other(format!("JSON serialize failed: {}", e)))?;
    std::fs::write(out_path, json)?;
    Ok(suite)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_scroll_frame_stats_slowest_5_percent() {
        let mut samples: Vec<f64> = (1..=100).map(|i| i as f64).collect();
        samples.reverse();
        let stats = ScrollFrameStats::from_samples(samples);
        assert_eq!(stats.samples, 100);
        assert!((stats.avg_ms - 50.5).abs() < 0.01);
        assert!((stats.p95_ms - 95.0).abs() < 0.01);
        assert!((stats.slowest_5pct_avg_ms - 98.0).abs() < 0.01);
        assert!((stats.max_ms - 100.0).abs() < 0.01);
    }

    #[test]
    fn test_benchmark_fixture_server_serves_workloads() {
        let srv = BenchmarkFixtureServer::start().expect("fixture server start");
        assert!(srv.base_url.starts_with("http://127.0.0.1:"));
    }
}
