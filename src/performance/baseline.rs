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
use windows::Win32::Foundation::{CloseHandle, FILETIME, RECT};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentProcessId, GetProcessTimes, GetSystemTimes, OpenProcess,
    PROCESS_QUERY_INFORMATION, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyWindow, DispatchMessageW, PeekMessageW,
    TranslateMessage, MSG, PM_REMOVE,
};

use crate::app::application::ApplicationPaths;
use crate::app::config::StreamingEngineMode;
use crate::browser::HostWindow;
use crate::core::error::Result;
use crate::engine::BrowserEngine;
use crate::performance::memory::sample_tree_memory;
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
    pub cold_startup_ms: Option<f64>,
    pub warm_view_ms: Option<f64>,
    pub first_video_frame_ms: Option<f64>,
    pub dropped_frames: Option<u64>,
    pub buffering_ms: Option<f64>,
    pub tab_switch_latencies_ms: Vec<f64>,
    pub tab_switch_avg_ms: Option<f64>,
    pub tab_switch_p95_ms: Option<f64>,
    pub scroll_frames: Option<ScrollFrameStats>,
    pub idle_cpu_ms: f64,
    pub idle_cpu_percent: f64,
    pub memory_host_mb: f64,
    pub memory_children_mb: f64,
    pub memory_total_mb: f64,
    pub private_commit_mib: Option<f64>,
    pub settled_working_set_mib: Option<f64>,
    pub settled_private_commit_mib: Option<f64>,
    pub settled_child_count: Option<usize>,
    pub switch_median_ms: Option<f64>,
    pub switch_stalls_over_250ms: Option<usize>,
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
type Events = Arc<std::sync::Mutex<std::collections::HashMap<String, Vec<f64>>>>;

pub struct BenchmarkFixtureServer {
    pub base_url: String,
    events: Events,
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
        let events = Events::default();
        let incoming = events.clone();

        let handle = std::thread::Builder::new()
            .name("nexora-bench-http".into())
            .spawn(move || {
                while !stop_bg.load(Ordering::SeqCst) {
                    match listener.accept() {
                        Ok((mut stream, _)) => {
                            let incoming = incoming.clone();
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

                                if let Some(key) = path.strip_prefix("/__probe/") {
                                    let mut data = key.split('/');
                                    let name = data.next().unwrap_or("");
                                    let values = data.filter_map(|s| s.parse::<f64>().ok()).filter(|v| v.is_finite()).collect();
                                    incoming.lock().unwrap().insert(name.to_owned(), values);
                                    let _ = stream.write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n");
                                    return;
                                }
                                let (content_type, mut body): (&str, Vec<u8>) = match path {
                                    #[cfg(test)]
                                    "/frame-test" => ("text/html", br#"<body style="margin:0">
                                        <button style="width:120px;height:60px" onclick="v.paused ? v.play() : v.pause()">Play</button>
                                        <a style="display:inline-block;width:150px;line-height:60px" target="_blank" href="/article">Open article</a>
                                        <br><video id="v" muted autoplay loop src="/clip.webm"
                                            onplaying="parent.postMessage('playing','*')"
                                            onpause="parent.postMessage('paused','*')"></video>"#.to_vec()),
                                    #[cfg(test)]
                                    "/incomplete" => {
                                        let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Disposition: attachment; filename=interrupted.txt\r\nContent-Length: 1000000\r\nConnection: close\r\n\r\npartial");
                                        return;
                                    }
                                    #[cfg(test)]
                                    "/soak" => ("text/html",include_bytes!("soak.html").to_vec()),
                                    #[cfg(test)]
                                    "/download" => {
                                        let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Disposition: attachment; filename=fixture.txt\r\nContent-Length: 7\r\nConnection: close\r\n\r\nNexora!");
                                        return;
                                    }
                                    "/favicon.ico" => ("image/x-icon", include_bytes!("../../assets/branding/icon.ico").to_vec()),
                                    "/clip.webm" => ("video/webm", SAMPLE_WEBM.to_vec()),
                                    #[cfg(test)]
                                    "/switch-green" => ("text/html", b"<!doctype html><title>First</title><body style='background:lime'></body>".to_vec()),
                                    #[cfg(test)]
                                    "/switch-blue" => ("text/html", b"<!doctype html><title>Second</title><body style='background:blue'></body>".to_vec()),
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

                                if content_type.starts_with("text/html") && !path.starts_with("/frame-test") {
                                    body.extend_from_slice(include_bytes!("probe.html"));
                                }
                                if path == "/clip.webm" {
                                    let range = req.lines().find_map(|l| {
                                        let (name,val) = l.split_once(':')?;
                                        if !name.eq_ignore_ascii_case("range") { return None; }
                                        let (a,b) = val.trim().strip_prefix("bytes=")?.split_once('-')?;
                                        Some((a.parse::<usize>().ok()?, b.parse::<usize>().unwrap_or(body.len()-1).min(body.len()-1)))
                                    });
                                    if let Some((a,b)) = range {
                                        if a > b {
                                            let _ = stream.write_all(b"HTTP/1.1 416 Range Not Satisfiable\r\nContent-Length: 0\r\n\r\n");
                                            return;
                                        }
                                        let header = format!("HTTP/1.1 206 Partial Content\r\nContent-Type: video/webm\r\nContent-Range: bytes {a}-{b}/{}\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\nConnection: close\r\n\r\n",body.len(),b-a+1);
                                        let _ = stream.write_all(header.as_bytes());
                                        let _ = stream.write_all(&body[a..=b]);
                                        return;
                                    }
                                }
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
            events,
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

impl BenchmarkFixtureServer {
    pub(super) fn wait(&self, name: &str, seconds: u64) -> Option<Vec<f64>> {
        let deadline = Instant::now() + Duration::from_secs(seconds);
        loop {
            if let Some(v) = self.events.lock().unwrap().remove(name) { return Some(v); }
            if Instant::now() >= deadline { return None; }
            pump_messages_for(Duration::from_millis(4));
        }
    }
}

// Timings include local IPC and use the second animation callback as a paint proxy.
pub fn measure_engine_baseline(mode: StreamingEngineMode, server: &BenchmarkFixtureServer) -> Result<EngineBaselineReport> {
    let base_url = &server.base_url;
    server.events.lock().unwrap().clear();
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
    eprintln!("cold view created");
    let cold_startup_ms = server.wait("ready-article",15).map(|_| cold_t0.elapsed().as_secs_f64()*1000.);
    // Ultralight permits one renderer per process. Measure an additional
    // article view on the initialized engine, without restarting its platform.
    let (engine,win,tabs) = (eng_cold,win_cold,tabs_cold);
    let tab_article = tabs.borrow_mut().create_tab(&format!("{base_url}/article"),Some("Article"));
    let warm_t0 = Instant::now();
    engine.create_tab_view(tab_article, &format!("{base_url}/article"),bounds,true)?;
    eprintln!("warm view created");
    let warm_startup_ms = server.wait("ready-article",15).map(|_| warm_t0.elapsed().as_secs_f64()*1000.);
    let mut checks = BaselineWorkloadChecks::default();
    engine.close_tab_view(_cold_tab);
    tabs.borrow_mut().close_tab(_cold_tab);
    if let BrowserEngine::Servo(servo)=engine.as_ref(){
        let deadline=Instant::now()+Duration::from_secs(10);
        while !servo.script_ready(tab_article)&&Instant::now()<deadline{
            pump_messages_for(Duration::from_millis(20));
        }
    }
    #[cfg(test)]
    {
        let js=crate::browser::host_window::addons::reading(&base_url).script();
        engine.execute_script_tab(tab_article,&format!("{js}window.reportProbe('addon',Number(document.getElementById('nx-page-addon')?.textContent.includes('21px')));document.getElementById('nx-page-addon')?.remove();"))?;
        assert_eq!(server.wait("addon",8),Some(vec![1.0]));
        if let BrowserEngine::WebView2(_)=engine.as_ref(){
            engine.execute_script_tab(tab_article,"(()=>{const e=document.createElement('link');e.rel='icon';e.href='/favicon.ico';document.head.appendChild(e)})()")?;
            let until=Instant::now()+Duration::from_secs(6);
            while !crate::ui::favicon::loaded(win.hwnd(),base_url)&&Instant::now()<until{pump_messages_for(Duration::from_millis(25));}
            assert!(crate::ui::favicon::loaded(win.hwnd(),base_url),"WebView2 site icon never reached tab cache");
        }
    }
    let mut samples=None;
    for _ in 0..4{
        engine.execute_script_tab(tab_article,"if(window.measureScroll && !window.measuring){window.measuring=true; window.measureScroll()}")?;
        samples=server.wait("scroll",3);
        if samples.is_some(){break}
    }
    if samples.is_none(){if let BrowserEngine::Servo(s)=engine.as_ref(){
        eprintln!("Article state {:?}",s.eval_tab_json(tab_article,"return [location.href,window.measuring,scrollY,document.visibilityState,innerHeight,document.body.scrollHeight]"));
    }}
    checks.article_scroll_preserved = samples.as_ref().is_some_and(|s| s.len() >= 2 && s[0] > 500.);
    let scroll_frames = samples.filter(|s| s.len()>1).map(|s| ScrollFrameStats::from_samples(s[1..].to_vec()));
    let video_url = format!("{base_url}/video");
    let tab_video = tabs.borrow_mut().create_tab(&video_url, Some("Video"));
    let vid_t0 = Instant::now();
    let mut retained_scroll = None;
    if let BrowserEngine::Ultralight(ul) = engine.as_ref() {
        // Exercise the same retained article -> media transition as explicit Play.
        ul.create_tab_view(tab_video, &format!("{base_url}/article"), bounds, true)?;
        let _ = server.wait("ready-article",10);
        engine.execute_script_tab(tab_video,"window.scrollTo(0,480);requestAnimationFrame(()=>window.reportProbe('retained',scrollY))")?;
        retained_scroll = server.wait("retained",4).and_then(|s|s.first().copied());
        ul.open_media(tab_video,&video_url)?;
    } else {
        engine.create_tab_view(tab_video, &video_url, bounds, true)?;
    }
    eprintln!("video view created");
    let first_video_frame_ms = server.wait("frame", 10).map(|_| vid_t0.elapsed().as_secs_f64()*1000.);
    let video = server.wait("seek", 8);
    if video.is_none() { checks.notes.push(format!("Last video sample {:?}",server.events.lock().unwrap().get("sample"))); }
    checks.video_played_and_seeked = video.as_ref().is_some_and(|v| v.first() == Some(&1.));
    let dropped_frames = video.as_ref().and_then(|v| v.get(1)).filter(|v| **v >= 0.).map(|v| *v as u64);
    let buffering_ms = video.as_ref().and_then(|v| v.get(2)).copied();
    if first_video_frame_ms.is_none() { checks.notes.push("No presented frame callback observed".into()); }
    engine.set_tab_muted(tab_video, true);
    tabs.borrow_mut().set_tab_muted(tab_video, true);
    let next = |path:&str| {
        let url = format!("{base_url}/{path}");
        match engine.as_ref() {
            BrowserEngine::Ultralight(ul) => ul.navigate_media(tab_video,&url),
            _ => engine.navigate_tab(tab_video,&url),
        }
    };
    next("shorts/2")?;
    if server.wait("ready-shorts-2", 10).is_some() {
        checks.muted_short_remained_silent = Some(engine.is_tab_muted(tab_video));
        checks.notes.push("Mute state is engine-reported. Audio output was not sampled.".into());
    }
    next("shorts/1")?;
    let _ = server.wait("ready-shorts-1", 8);
    if let BrowserEngine::Ultralight(ul) = engine.as_ref() {
        if !ul.return_from_media(tab_video)? { checks.article_scroll_preserved = false; }
        engine.execute_script_tab(tab_video,"requestAnimationFrame(()=>window.reportProbe('returned',scrollY))")?;
        let restored = server.wait("returned",4).and_then(|s|s.first().copied());
        checks.article_scroll_preserved &= retained_scroll.zip(restored).is_some_and(|(x,y)|x>0. && (x-y).abs()<3.);
    }
    let mut tab_ids = vec![tab_article,tab_video];
    for path in ["docs","dashboard","issues"] {
        eprintln!("loading {path}");
        let u = format!("{base_url}/{path}");
        let tid = tabs.borrow_mut().create_tab(&u, Some(path));
        engine.create_tab_view(tid,&u,bounds,true)?;
        tab_ids.push(tid);
        if server.wait(&format!("ready-{path}"), 15).is_none() {
            return Err(crate::core::error::NexoraError::Engine(format!("Missing page readiness signal for {path}")));
        }
        if let BrowserEngine::Servo(servo) = engine.as_ref() {
            // A pageshow event can precede WebDriver session creation.
            let deadline = Instant::now() + Duration::from_secs(10);
            while !servo.script_ready(tid) && Instant::now() < deadline {
                pump_messages_for(Duration::from_millis(20));
            }
            if !servo.script_ready(tid) {
                return Err(crate::core::error::NexoraError::Engine(format!("No script session for {path}")));
            }
        }
    }
    let issues_tab = *tab_ids.last().unwrap();
    // Servo can expose the document before the compositor has applied a scroll.
    // Issue one scroll per document, and wait for its actual offset. Never
    // repeat it on the Back leg, which must restore the position by itself.
    let mut before = None;
    for _ in 0..4 {
        engine.execute_script_tab(issues_tab, r#"
            if (location.pathname === '/issues' && window.reportProbe && !window.scrollProbeStarted) {
                window.scrollProbeStarted = true;
                const started = performance.now();
                scrollTo(0,600);
                function observe() {
                    if (scrollY > 0 || performance.now() - started > 5000) {
                        requestAnimationFrame(()=>requestAnimationFrame(()=>window.reportProbe('before',scrollY)));
                    } else requestAnimationFrame(observe);
                }
                requestAnimationFrame(observe);
            }"#)?;
        before = server.wait("before",2).and_then(|v|v.first().copied());
        if before.is_some() { break; }
    }
    if !before.is_some_and(|offset| offset > 0.) {
        return Err(crate::core::error::NexoraError::Engine(format!("Initial scroll not observed before navigation: {before:?}")));
    }
    engine.navigate_tab(issues_tab, &format!("{base_url}/issues/42"))?;
    // The pageshow probe already carries the actual scroll position after two
    // animation frames. Avoid racing another command against the restored view.
    let detail_ready=server.wait("ready-issues-42",10).is_some();
    let deadline=Instant::now()+Duration::from_secs(4);
    while detail_ready&&!engine.can_go_back_tab(issues_tab)&&Instant::now()<deadline{
        pump_messages_for(Duration::from_millis(16));
    }
    let mut after = if detail_ready && engine.go_back_tab(issues_tab)? {
        server.wait("ready-issues",10).and_then(|v|v.first().copied())
    } else { None };
    // Allow asynchronous native restoration to settle. Never set the offset here.
    if after==Some(0.) && matches!(engine.as_ref(),BrowserEngine::Servo(_)){
        if let BrowserEngine::Servo(servo)=engine.as_ref(){
            for _ in 0..10{
                pump_messages_for(Duration::from_millis(120));
                after=servo.eval_tab_json(issues_tab,"return location.pathname==='/issues'?scrollY:null")
                    .and_then(|s|serde_json::from_str::<serde_json::Value>(&s).ok()).and_then(|v|v["value"].as_f64());
                if after.is_some_and(|n|n>0.){break}
            }
        }
    }else if after==Some(0.){
        engine.execute_script_tab(issues_tab,"if(location.pathname==='/issues')setTimeout(()=>window.reportProbe('settled-back',scrollY),500)")?;
        after=server.wait("settled-back",3).and_then(|v|v.first().copied());
    }
    checks.issues_back_restored_scroll = before.zip(after).map(|(a,b)| a>0. && (a-b).abs() < 3.);
    if checks.issues_back_restored_scroll != Some(true) {
        checks.notes.push(format!("Back scroll samples before={before:?}, restored={after:?}"));
    }
    let mut switch_latencies = Vec::new();
    for &tid in &tab_ids {
        let t = Instant::now();
        tabs.borrow_mut().switch_tab(tid);
        engine.switch_to_tab(tid,bounds)?;
        let js = format!("requestAnimationFrame(()=>requestAnimationFrame(()=>window.reportProbe('switch{tid}',1)))");
        let _ = engine.execute_script_tab(tid, &js);
        if server.wait(&format!("switch{tid}"),4).is_some() { switch_latencies.push(t.elapsed().as_secs_f64()*1000.); }
        else { checks.notes.push(format!("No switch paint signal for tab {tid}")); }
    }
    let mut sorted = switch_latencies.clone();
    sorted.sort_by(f64::total_cmp);
    let tab_switch_avg_ms = (!sorted.is_empty()).then(|| sorted.iter().sum::<f64>() / sorted.len() as f64);
    let tab_switch_p95_ms = sorted.get((sorted.len()*95).div_ceil(100).saturating_sub(1)).copied();

    // Total memory across Nexora + child processes
    let (host_b, children_b, child_count, private_bytes) = sample_tree_memory();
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

    // Keep the original five-view sample comparable. Opt in to a second
    // reading after two background probes, the idle threshold and child reaping.
    let mut settled = None;
    if let BrowserEngine::Servo(servo) = engine.as_ref() {
        if std::env::var("NEXORA_MEASURE_SETTLED").as_deref() == Ok("1") {
            let draft = tab_ids[2];
            engine.execute_script_tab(draft, "const field = document.createElement('textarea');document.body.append(field);field.value='draft';window.reportProbe('draft',1)")?;
            if server.wait("draft", 8).is_none() {
                return Err(crate::core::error::NexoraError::Engine("Draft setup failed".into()));
            }
            pump_messages_for(Duration::from_secs(78));
            if !servo.has_tab_view(draft) || !servo.has_tab_view(issues_tab) {
                return Err(crate::core::error::NexoraError::Engine("Draft or foreground tab was discarded".into()));
            }
            engine.execute_script_tab(draft, "window.reportProbe('kept', Number(document.querySelector('textarea')?.value==='draft'))")?;
            if server.wait("kept", 8).and_then(|v| v.first().copied()) != Some(1.) {
                return Err(crate::core::error::NexoraError::Engine("Lost background draft".into()));
            }
            let sample = sample_tree_memory();
            eprintln!("After idle: {} children, {:.1} MiB working set", sample.2, (sample.0 + sample.1) as f64 / 1048576.);
            settled = Some(sample);
        }
    }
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
        warm_view_ms: warm_startup_ms,
        first_video_frame_ms, dropped_frames, buffering_ms,
        tab_switch_latencies_ms: switch_latencies,
        tab_switch_avg_ms,
        tab_switch_p95_ms,
        scroll_frames,
        idle_cpu_ms,
        idle_cpu_percent,
        memory_host_mb,
        memory_children_mb,
        memory_total_mb,
        private_commit_mib: private_bytes.map(|bytes| bytes as f64 / 1048576.0),
        settled_working_set_mib: settled.map(|(host, children, _, _)| (host + children) as f64 / 1048576.),
        settled_private_commit_mib: settled.and_then(|(_, _, _, bytes)| bytes).map(|b| b as f64 / 1048576.),
        settled_child_count: settled.map(|(_, _, count, _)| count),
        switch_median_ms: sorted.get(sorted.len()/2).copied(),
        switch_stalls_over_250ms: (!sorted.is_empty()).then(|| sorted.iter().filter(|&&ms| ms > 250.).count()),
        child_process_count: child_count,
        checks,
    })
}

pub fn run_baseline_suite(out_path: &Path, modes: &[StreamingEngineMode]) -> Result<BaselineSuiteReport> {
    let server = BenchmarkFixtureServer::start()?;
    let mut reports = Vec::new();
    for &mode in modes {
        match measure_engine_baseline(mode, &server) {
            Ok(r) => reports.push(r),
            Err(err) => {
                return Err(err);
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
    if suite.reports.is_empty() || suite.reports.iter().any(|r| r.cold_startup_ms.is_none()
        || r.warm_view_ms.is_none() || r.tab_switch_latencies_ms.len()!=5
        || !r.checks.article_scroll_preserved || !r.checks.video_played_and_seeked
        || r.checks.muted_short_remained_silent!=Some(true)
        || r.checks.issues_back_restored_scroll!=Some(true)) {
        return Err(crate::core::error::NexoraError::Other("Incomplete benchmark or failed engine checks".into()));
    }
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
    #[ignore="Requires a desktop with installed browser runtimes"]
    fn local_search_and_bar() {
        use windows::Win32::Foundation::{WPARAM,LPARAM};
        use windows::Win32::UI::WindowsAndMessaging::*;
        use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
        use crate::browser::host_window::WindowContext;
        let mode=match std::env::var("NEXORA_TEST_ENGINE").as_deref() {
            Ok("ultralight")=>StreamingEngineMode::Ultralight,
            Ok("servo")=>StreamingEngineMode::Servo,
            _=>StreamingEngineMode::Standard,
        };
        let fixture=BenchmarkFixtureServer::start().unwrap();
        let url=format!("{}/article",fixture.base_url);
        let tabs=Rc::new(RefCell::new(TabManager::new()));
        let id=tabs.borrow_mut().create_tab(&url,None);
        let win=HostWindow::new("Nexora keyboard test",850,600,ThemePalette::dark(),&url,"Google",tabs.clone(),true,10,mode).unwrap();
        win.init_chrome().unwrap();
        let hwnd=win.hwnd();
        let bounds=RECT{left:0,top:80,right:850,bottom:600};
        let paths=ApplicationPaths::resolve().unwrap();
        let db=crate::storage::db::shared_db().unwrap();
        crate::storage::BookmarkManager::new(db.clone()).add_bookmark("Keyboard","https://local-keyboard.test/",None).unwrap();
        crate::storage::HistoryManager::new(db).add_visit("https://old-keyboard.test/","Old").unwrap();
        let engine=Rc::new(BrowserEngine::new_for_mode(mode,hwnd,&paths.engine_data_dir,&url,bounds).unwrap());
        win.set_webview(engine.clone());
        win.show();
        assert!(fixture.wait("ready-article",20).is_some());
        unsafe {
            let p=GetWindowLongPtrW(hwnd,GWLP_USERDATA) as *mut WindowContext;
            assert!(!p.is_null());
            use crate::browser::host_window::private_window;
            let private=private_window::open(hwnd,p,"nexora://home").expect("private window");
            let private_ctx=GetWindowLongPtrW(private,GWLP_USERDATA) as *mut WindowContext;
            assert_ne!(private,hwnd);
            assert!(private_window::is_private(private));
            assert!(!private_window::is_private(hwnd));
            if std::env::var_os("NEXORA_REVIEW_TASKS").is_some(){
                pump_messages_for(Duration::from_secs(6));
            }
            let private_engine=(*private_ctx).webview.as_ref().unwrap().clone();
            let tab=(*private_ctx).tab_manager.borrow().active_tab_id().unwrap();
            let probe=format!("if(document.title==='Private · New tab' && !document.querySelector('#welcome')){{window.location.href='{}/docs';}}",fixture.base_url);
            let mut loaded=false;
            for _ in 0..10{
                let _=private_engine.execute_script_tab(tab,&probe);
                if fixture.wait("ready-docs",3).is_some(){loaded=true;break;}
            }
            assert!(loaded,"Private start page did not load");
            HostWindow::action_open_tab(private,private_ctx,false);
            assert_eq!((*private_ctx).tab_manager.borrow().tab_count(),2);
            assert!((*private_ctx).tab_manager.borrow().tabs().iter().all(|t|t.is_private));
            assert_eq!(tabs.borrow().tab_count(),1);
            drop(private_engine);
            SendMessageW(private,WM_CLOSE,WPARAM(0),LPARAM(0));
            assert!(!IsWindow(private).as_bool() && IsWindow(hwnd).as_bool());
            use crate::browser::host_window::tools::palette;
            let panel=palette::open(hwnd).unwrap();
            let query=GetDlgItem(panel,1).unwrap();
            let _=SetWindowTextW(query,windows::core::w!("address bar"));
            assert_eq!(SendMessageW(GetDlgItem(panel,2).unwrap(),LB_GETCOUNT,WPARAM(0),LPARAM(0)).0,1);
            assert!(palette::key(panel,40));
            assert!(palette::key(panel,13));
            assert!(!IsWindow(panel).as_bool());
            use crate::browser::host_window::tools::workspace;
            let second=format!("{}/docs",fixture.base_url);
            assert!(workspace::split(hwnd,p,&second));
            assert!(fixture.wait("ready-docs",25).is_some());
            let side=(*p).side.unwrap();
            let q=GetWindowLongPtrW(side,GWLP_USERDATA) as *mut WindowContext;
            for (ctx,letter) in [(q,65),(p,66)]{
                let field=(*ctx).chrome.as_ref().unwrap().hwnd_omnibox;
                let _=SetFocus(field);
                let _=SetWindowTextW(field,windows::core::w!(""));
                SendMessageW(field,WM_CHAR,WPARAM(letter),LPARAM(0));
                assert!(GetWindowTextLengthW(field)>0);
            }
            workspace::checkpoint(p);
            DestroyWindow(side).unwrap();
            assert!((*p).side.is_none());
            workspace::restore(hwnd);
            assert!(fixture.wait("ready-docs",25).is_some());
            DestroyWindow((*p).side.unwrap()).unwrap();
            let monitor=crate::browser::host_window::tools::task_window::open(hwnd).unwrap();
            let sample=Instant::now();
            for _ in 0..5{SendMessageW(monitor,WM_TIMER,WPARAM(1),LPARAM(0));}
            println!("Task manager sample mean {:?}, interval 1500ms",sample.elapsed()/5);
            let list=GetDlgItem(monitor,4).unwrap();
            let filter=GetDlgItem(monitor,5).unwrap();
            pump_messages_for(Duration::from_millis(300));
            SendMessageW(monitor,WM_TIMER,WPARAM(1),LPARAM(0));
            SetWindowTextW(filter,windows::core::w!("nonexistent-123")).unwrap();
            assert_eq!(SendMessageW(list,LB_GETCOUNT,WPARAM(0),LPARAM(0)).0,0);
            SetWindowTextW(filter,windows::core::w!("Active")).unwrap();
            assert_eq!(SendMessageW(list,LB_GETCURSEL,WPARAM(0),LPARAM(0)).0,0);
            SetWindowTextW(filter,windows::core::w!("")).unwrap();
            if std::env::var_os("NEXORA_REVIEW_TASKS").is_some(){
                pump_messages_for(Duration::from_secs(6));
                crate::browser::host_window::surface::preview(hwnd);
            }
            assert_eq!(SendMessageW(list,LB_GETCOUNT,WPARAM(0),LPARAM(0)).0,1);
            SendMessageW(monitor,WM_COMMAND,WPARAM(3),LPARAM(0));
            assert!(!tabs.borrow().get_tab(id).unwrap().is_suspended());
            DestroyWindow(monitor).unwrap();
            assert!(!IsWindow(monitor).as_bool());
            (*p).bookmark_bar=Some(vec![]);
            (*p).refresh_bar(hwnd);
            (*p).relayout(hwnd,false);
            assert_eq!((*p).current_webview_rect().1,110);
            let edit=(*p).chrome.as_ref().unwrap().hwnd_omnibox;
            let read=||{
                let mut text=[0u16;256];
                let len=GetWindowTextW(edit,&mut text);
                String::from_utf16_lossy(&text[..len as usize])
            };
            let type_text=|s:&str|{
                let _=SetFocus(edit);
                let _=SetWindowTextW(edit,windows::core::w!(""));
                for ch in s.encode_utf16(){
                    SendMessageW(edit,WM_KEYDOWN,WPARAM(ch as usize),LPARAM(0));
                    SendMessageW(edit,WM_CHAR,WPARAM(ch as usize),LPARAM(0));
                }
            };
            type_text("local-k");
            assert_eq!(read(),"local-keyboard.test/");
            SendMessageW(edit,WM_KEYDOWN,WPARAM(8),LPARAM(0));
            SendMessageW(edit,WM_CHAR,WPARAM(8),LPARAM(0));
            assert_eq!(read(),"local-k");
            type_text("old-k");
            assert_eq!(read(),"old-keyboard.test/");
            crate::storage::db::clear_history().unwrap();
            type_text("old-k");
            assert_eq!(read(),"old-k");
            let private=tabs.borrow_mut().create_private_tab(&url,None);
            engine.set_tab_private(private,true);
            engine.create_tab_view(private,&url,bounds,true).unwrap();
            assert!(fixture.wait("ready-article",20).is_some());
            type_text("local-k");
            assert_eq!(read(),"local-k");
            engine.close_tab_view(private);
            engine.close_tab_view(id);
            DestroyWindow(hwnd).unwrap();
        }
    }

    #[test]
    #[ignore = "requires an unobstructed Windows desktop"]
    fn local_filter_apply() {
        let mode=match std::env::var("NEXORA_TEST_ENGINE").as_deref() {
            Ok("ultralight")=>StreamingEngineMode::Ultralight,
            Ok("servo")=>StreamingEngineMode::Servo,
            _=>StreamingEngineMode::Standard,
        };
        let url="nexora://settings";
        let tabs=Rc::new(RefCell::new(TabManager::new()));
        let id=tabs.borrow_mut().create_tab(url,None);
        let win=HostWindow::new("Nexora settings test",850,600,ThemePalette::dark(),url,"Google",tabs.clone(),true,10,mode).unwrap();
        win.init_chrome().unwrap();
        let paths=ApplicationPaths::resolve().unwrap();
        let engine=Rc::new(BrowserEngine::new_for_mode(mode,win.hwnd(),&paths.engine_data_dir,url,RECT{left:0,top:80,right:850,bottom:600}).unwrap());
        win.set_webview(engine.clone());
        win.show();

        let mut ok=false;
        for _ in 0..45{
            pump_messages_for(Duration::from_millis(400));
            let _=engine.execute_script_tab(id,r#"if(window.saveCustomAdblockRules && !window.done){
                window.done=true;
                document.getElementById('custom-adblock-rules').value='||sample.test^';
                saveCustomAdblockRules();
            }"#);
            if std::fs::read_to_string(paths.app_data_dir.join("custom_rules.txt")).is_ok_and(|v|v=="||sample.test^"){ok=true;break}
        }
        engine.close_tab_view(id);
        unsafe{DestroyWindow(win.hwnd()).unwrap();}
        assert!(ok,"in-page check failed for nexora://settings");
    }

    #[test]
    #[ignore = "requires an unobstructed Windows desktop"]
    fn bookmark_folder_apply() {
        let mode=match std::env::var("NEXORA_TEST_ENGINE").as_deref() {
            Ok("ultralight")=>StreamingEngineMode::Ultralight,
            Ok("servo")=>StreamingEngineMode::Servo,
            _=>StreamingEngineMode::Standard,
        };
        let url="nexora://bookmarks";
        let tabs=Rc::new(RefCell::new(TabManager::new()));
        let id=tabs.borrow_mut().create_tab(url,None);
        let win=HostWindow::new("Nexora settings test",850,600,ThemePalette::dark(),url,"Google",tabs.clone(),true,10,mode).unwrap();
        win.init_chrome().unwrap();
        let paths=ApplicationPaths::resolve().unwrap();
        let engine=Rc::new(BrowserEngine::new_for_mode(mode,win.hwnd(),&paths.engine_data_dir,url,RECT{left:0,top:80,right:850,bottom:600}).unwrap());
        win.set_webview(engine.clone());
        win.show();

        let mut ok=false;
        for _ in 0..45{
            pump_messages_for(Duration::from_millis(400));
            let _=engine.execute_script_tab(id,r#"if(window.createFolder && window.chrome?.webview && !window.done){
                window.done=true;
                document.getElementById('folder-name').value='Phase 3';
                createFolder();
            }"#);
            if crate::storage::db::shared_db().is_ok_and(|db|crate::storage::BookmarkManager::new(db).get_all().unwrap().iter().any(|b|b.is_folder&&b.title=="Phase 3")){ok=true;break}
        }
        engine.close_tab_view(id);
        unsafe{DestroyWindow(win.hwnd()).unwrap();}
        assert!(ok,"in-page check failed for nexora://bookmarks");
    }

    #[test]
    #[ignore = "requires an unobstructed Windows desktop"]
    fn home_first_run() {
        let mode=match std::env::var("NEXORA_TEST_ENGINE").as_deref() {
            Ok("ultralight")=>StreamingEngineMode::Ultralight,
            Ok("servo")=>StreamingEngineMode::Servo,
            _=>StreamingEngineMode::Standard,
        };
        let url="nexora://home";
        let tabs=Rc::new(RefCell::new(TabManager::new()));
        let id=tabs.borrow_mut().create_tab(url,None);
        let win=HostWindow::new("Nexora settings test",850,600,ThemePalette::dark(),url,"Google",tabs.clone(),true,10,mode).unwrap();
        win.init_chrome().unwrap();
        let paths=ApplicationPaths::resolve().unwrap();
        let engine=Rc::new(BrowserEngine::new_for_mode(mode,win.hwnd(),&paths.engine_data_dir,url,RECT{left:0,top:80,right:850,bottom:600}).unwrap());
        win.set_webview(engine.clone());
        win.show();

        let mut ok=false;
        for _ in 0..45{
            pump_messages_for(Duration::from_millis(400));
            let _=engine.execute_script_tab(id,r#"if(document.querySelector('#welcome #advance') && !window.done){
                window.done=true;
                const next=()=>document.getElementById('advance').click();
                next();document.getElementById('previous').click();
                next();next();next();
                document.querySelectorAll('#welcome label')[1].click();
                next();next();
            }"#);
            if {let cfg=crate::app::config::NexoraConfig::load_or_default(&paths.app_data_dir);!cfg.setup_pending&&cfg.local_statistics}{ok=true;break}
        }
        engine.close_tab_view(id);
        unsafe{DestroyWindow(win.hwnd()).unwrap();}
        assert!(ok,"in-page check failed for nexora://home");
    }

    #[test]
    #[ignore = "requires an unobstructed Windows desktop"]
    fn home_skip_setup() {
        let mode=match std::env::var("NEXORA_TEST_ENGINE").as_deref() {
            Ok("ultralight")=>StreamingEngineMode::Ultralight,
            Ok("servo")=>StreamingEngineMode::Servo,
            _=>StreamingEngineMode::Standard,
        };
        let url="nexora://home";
        let tabs=Rc::new(RefCell::new(TabManager::new()));
        let id=tabs.borrow_mut().create_tab(url,None);
        let win=HostWindow::new("Nexora settings test",850,600,ThemePalette::dark(),url,"Google",tabs.clone(),true,10,mode).unwrap();
        win.init_chrome().unwrap();
        let paths=ApplicationPaths::resolve().unwrap();
        let engine=Rc::new(BrowserEngine::new_for_mode(mode,win.hwnd(),&paths.engine_data_dir,url,RECT{left:0,top:80,right:850,bottom:600}).unwrap());
        win.set_webview(engine.clone());
        win.show();

        let mut ok=false;
        for _ in 0..45{
            pump_messages_for(Duration::from_millis(400));
            let _=engine.execute_script_tab(id,r#"if(document.querySelector('#skip-setup') && !window.done){window.done=true;document.querySelector('#skip-setup').click()}"#);
            if {let cfg=crate::app::config::NexoraConfig::load_or_default(&paths.app_data_dir);!cfg.setup_pending&&!cfg.local_statistics}{ok=true;break}
        }
        engine.close_tab_view(id);
        unsafe{DestroyWindow(win.hwnd()).unwrap();}
        assert!(ok,"in-page check failed for nexora://home");
    }

    #[test]
    #[ignore = "requires an unobstructed Windows desktop"]
    fn settings_session_counts() {
        let mode=match std::env::var("NEXORA_TEST_ENGINE").as_deref() {
            Ok("ultralight")=>StreamingEngineMode::Ultralight,
            Ok("servo")=>StreamingEngineMode::Servo,
            _=>StreamingEngineMode::Standard,
        };
        let url="nexora://settings";
        let tabs=Rc::new(RefCell::new(TabManager::new()));
        let id=tabs.borrow_mut().create_tab(url,None);
        let win=HostWindow::new("Nexora settings test",850,600,ThemePalette::dark(),url,"Google",tabs.clone(),true,10,mode).unwrap();
        win.init_chrome().unwrap();
        let paths=ApplicationPaths::resolve().unwrap();
        let engine=Rc::new(BrowserEngine::new_for_mode(mode,win.hwnd(),&paths.engine_data_dir,url,RECT{left:0,top:80,right:850,bottom:600}).unwrap());
        win.set_webview(engine.clone());
        win.show();

        let mut ok=false;
        for _ in 0..45{
            pump_messages_for(Duration::from_millis(400));
            let _=engine.execute_script_tab(id,r#"if(window.stats&&window.settingResult&&window.saveSetting&&!window.done){
                 window.done=true;
                 const orig=window.settingResult;
                 window.settingResult=state=>{
                     orig(state);
                     if(state.saved&&state.key==='local_statistics')stats('refresh');
                 };
                 const display=document.getElementById("counts");
                 new MutationObserver(()=>{
                     if(display.textContent.includes("visits"))saveSetting("homepage","https://counter.test/");
                 }).observe(display,{childList:true});
                 saveSetting("local_statistics",true);
             }"#);
            if crate::app::config::NexoraConfig::load_or_default(&paths.app_data_dir).homepage=="https://counter.test/"{ok=true;break}
        }
        engine.close_tab_view(id);
        unsafe{DestroyWindow(win.hwnd()).unwrap();}
        assert!(ok,"in-page check failed for nexora://settings");
    }

    #[test]
    #[ignore = "requires an unobstructed Windows desktop"]
    fn settings_acknowledged_in_page() {
        let mode=match std::env::var("NEXORA_TEST_ENGINE").as_deref() {
            Ok("ultralight")=>StreamingEngineMode::Ultralight,
            Ok("servo")=>StreamingEngineMode::Servo,
            _=>StreamingEngineMode::Standard,
        };
        let url="nexora://settings";
        let tabs=Rc::new(RefCell::new(TabManager::new()));
        let id=tabs.borrow_mut().create_tab(url,None);
        let win=HostWindow::new("Nexora settings test",850,600,ThemePalette::dark(),url,"Google",tabs.clone(),true,10,mode).unwrap();
        win.init_chrome().unwrap();
        let paths=ApplicationPaths::resolve().unwrap();
        let engine=Rc::new(BrowserEngine::new_for_mode(mode,win.hwnd(),&paths.engine_data_dir,url,RECT{left:0,top:80,right:850,bottom:600}).unwrap());
        win.set_webview(engine.clone());
        win.show();
        if let BrowserEngine::WebView2(v)=engine.as_ref(){unsafe{crate::engine::webview::vault::exercise_profile(v);crate::engine::webview::extensions::exercise(v);}}
        let mut confirmed=false;
        for _ in 0..60 {
            pump_messages_for(Duration::from_millis(400));
            let _=engine.execute_script_tab(id,r#"
                if (window.settingResult && window.saveSetting && !window.testStarted && document.getElementById('updates')?.dataset.phase === 'current' && document.getElementById('update-title')?.textContent.includes('up to date') && document.getElementById('update-download').hidden) {
                    window.testStarted=true;
                    const original=window.settingResult;
                    window.settingResult=state=>{
                        original(state);
                        if(state.saved && state.key==='suspension_timeout_minutes' &&
                            document.getElementById('effective-timeout').textContent.includes('min') &&
                            document.getElementById('engine-state').textContent.includes('Running')) {
                            saveSetting('homepage','https://ack.test/');
                        }
                    };
                    saveSetting('suspension_timeout_minutes',15);
                }"#);
            let cfg=crate::app::config::NexoraConfig::load_or_default(&paths.app_data_dir);
            if cfg.homepage=="https://ack.test/" && cfg.suspension_timeout_minutes==15 {confirmed=true;break;}
        }
        if !confirmed {
            let cfg=crate::app::config::NexoraConfig::load_or_default(&paths.app_data_dir);
            eprintln!("Timeout saved {} minutes, tab {:?}",cfg.suspension_timeout_minutes,tabs.borrow().get_tab(id).map(|t|&t.url));
            if let BrowserEngine::Servo(sv)=engine.as_ref() {
                eprintln!("Page status {:?}",sv.eval_tab_json(id,"return [typeof window.saveSetting,window.testStarted,document.getElementById('updates')?.dataset.phase,document.getElementById('update-detail')?.textContent,document.getElementById('engine-state')?.textContent,document.getElementById('effective-timeout')?.textContent]"));
            }
        }
        engine.close_tab_view(id);
        unsafe {DestroyWindow(win.hwnd()).unwrap();}
        assert!(confirmed,"settings page did not acknowledge persistence");
    }

    #[test]
    #[ignore = "requires an unobstructed Windows desktop"]
    fn toolbar_visible_switches() {
        // Match the production host's DPI context before embedding cross-process HWNDs.
        unsafe {
            use windows::Win32::UI::HiDpi::{SetThreadDpiAwarenessContext,DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
            SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        }
        use windows::Win32::Foundation::{LPARAM,WPARAM};
        use windows::Win32::Graphics::Gdi::{GetDC,GetPixel,ReleaseDC};
        use windows::Win32::UI::WindowsAndMessaging::{GetWindowLongPtrW,GWLP_USERDATA,SendMessageW,WM_LBUTTONDOWN,WM_LBUTTONUP};
        let mode = match std::env::var("NEXORA_TEST_ENGINE").as_deref() {
            Ok("ultralight") => StreamingEngineMode::Ultralight,
            Ok("servo") => StreamingEngineMode::Servo,
            _ => StreamingEngineMode::Standard,
        };
        let server=BenchmarkFixtureServer::start().unwrap();
        let url=format!("{}/switch-green",server.base_url);
        let tabs=Rc::new(RefCell::new(TabManager::new()));
        let first=tabs.borrow_mut().create_tab(&url,None);
        let win=HostWindow::new("Nexora toolbar test",850,600,ThemePalette::dark(),&url,"Google",tabs.clone(),false,10,mode).unwrap();
        win.init_chrome().unwrap();
        let hwnd=win.hwnd();
        let bounds=RECT {left:0,top:80,right:850,bottom:600};
        let data=ApplicationPaths::resolve().unwrap().engine_data_dir;
        let engine=Rc::new(BrowserEngine::new_for_mode(mode,hwnd,&data,&url,bounds).unwrap());
        win.set_webview(engine.clone());
        win.show();
        let pixel = || unsafe {
            // Parent DC clips child renderers. Sample only the fixture marker
            // at the matching screen coordinate after desktop composition.
            let mut p=windows::Win32::Foundation::POINT{x:250,y:250};
            assert!(windows::Win32::Graphics::Gdi::ClientToScreen(hwnd,&mut p).as_bool());
            use windows::Win32::UI::WindowsAndMessaging::{WindowFromPoint,GetAncestor,GA_ROOT};
            if GetAncestor(WindowFromPoint(p),GA_ROOT)!=hwnd { return u32::MAX; }
            let dc=GetDC(None);
            let color=GetPixel(dc,p.x,p.y).0;
            ReleaseDC(None,dc);
            color
        };
        let wait_for = |expected:u32| {
            let start=Instant::now();
            loop {
                pump_messages_for(Duration::from_millis(5));
                let value=pixel();
                if value==expected {break;}
                if start.elapsed()>=Duration::from_secs(5) {
                    unsafe {
                        use windows::Win32::UI::WindowsAndMessaging::*;
                        let mut pt=windows::Win32::Foundation::POINT{x:250,y:250};
                        let _=windows::Win32::Graphics::Gdi::ClientToScreen(hwnd,&mut pt);
                        let hit=WindowFromPoint(pt);
                        let mut cls=[0u16;100];
                        let n=GetClassNameW(hit,&mut cls);
                        eprintln!("hit {hit:?} {:?}, pt {pt:?}",String::from_utf16_lossy(&cls[..n as usize]));
                    }
                    assert_ne!(value,u32::MAX,"fixture marker obscured or screen unavailable");
                    let labels=tabs.borrow().tabs().iter().map(|t|(t.id,t.url.clone(),t.title.clone())).collect::<Vec<_>>();
                    panic!("expected {expected:x}, got {value:x}, active {:?}, fixture tabs {labels:?}",tabs.borrow().active_tab_id());
                }
            }
        };
        let markers=[0x00ff00,0xff0000];
        // Distinct fixture URLs keep the marker stable across renderer startup reloads.
        assert!(server.wait("ready-switch-green",30).is_some());
        // Raise the fixture only after the renderer has created its first surface.
        unsafe {
            use windows::Win32::UI::WindowsAndMessaging::*;
            SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE).unwrap();
        }
        wait_for(markers[0]);
        let url=format!("{}/switch-blue",server.base_url);
        let second=tabs.borrow_mut().create_tab(&url,None);
        engine.create_tab_view(second,&url,bounds,true).unwrap();
        assert!(server.wait("ready-switch-blue",30).is_some());
        wait_for(markers[1]);
        let mut timings=Vec::new();
        for i in 0..100 {
            let idx=i%2;
            let (x,y,w,h)=unsafe {
                let ctx=GetWindowLongPtrW(hwnd,GWLP_USERDATA) as *mut crate::browser::host_window::WindowContext;
                (*ctx).layout.calculate_tab_rects_for_tabs(tabs.borrow().tabs())[idx]
            };
            let point=LPARAM((((y+h/2)<<16)|(x+w/2)) as isize);
            let start=Instant::now();
            unsafe {
                let _=SendMessageW(hwnd,WM_LBUTTONDOWN,WPARAM(1),point);
                let _=SendMessageW(hwnd,WM_LBUTTONUP,WPARAM(0),point);
            }
            wait_for(markers[idx]);
            assert_eq!(tabs.borrow().active_tab_id(),Some([first,second][idx]));
            timings.push(start.elapsed().as_secs_f64()*1000.);
        }
        timings.sort_by(f64::total_cmp);
        println!("{mode:?} visible switch ms median {:.1}, p95 {:.1}, max {:.1}",timings[49],timings[94],timings[99]);
        engine.close_tab_view(second);
        engine.close_tab_view(first);
        unsafe {DestroyWindow(hwnd).unwrap();}
    }

    #[test]
    #[ignore = "requires Windows desktop and installed browser runtimes"]
    fn engine_workloads() {
        let mode = match std::env::var("NEXORA_TEST_ENGINE").as_deref() {
            Ok("ultralight") => StreamingEngineMode::Ultralight,
            Ok("servo") => StreamingEngineMode::Servo,
            _ => StreamingEngineMode::Standard,
        };
        let path = std::path::PathBuf::from(format!("target/bench-{mode:?}.json"));
        let suite = run_baseline_suite(&path,&[mode]).unwrap();
        let report = &suite.reports[0];
        println!("{report:#?}");
        assert!(report.cold_startup_ms.is_some() && report.warm_view_ms.is_some());
        assert!(report.checks.video_played_and_seeked, "play/seek did not complete");
        assert!(report.checks.article_scroll_preserved);
        assert_eq!(report.checks.muted_short_remained_silent,Some(true));
        assert_eq!(report.checks.issues_back_restored_scroll,Some(true));
        assert_eq!(report.tab_switch_latencies_ms.len(),5);
    }

    #[test]
    #[ignore = "requires a Windows desktop and engine runtimes"]
    fn player_selection() {
        let mode = match std::env::var("NEXORA_TEST_ENGINE").as_deref() {
            Ok("ultralight") => StreamingEngineMode::Ultralight,
            Ok("servo") => StreamingEngineMode::Servo,
            _ => StreamingEngineMode::Standard,
        };
        let server = BenchmarkFixtureServer::start().unwrap();

        let article = format!("{}/article",server.base_url);
        let tabs = Rc::new(RefCell::new(TabManager::new()));
        let id = tabs.borrow_mut().create_tab(&article,None);
        let window = HostWindow::new("Nexora embedded playback test", 710,520,ThemePalette::dark(),
            &article,"Google",tabs.clone(),false,10,mode).unwrap();
        window.init_chrome().unwrap();
        let bounds = RECT { left:0, top:80,right:710,bottom:520 };
        let data = ApplicationPaths::resolve().unwrap().engine_data_dir;
        let engine = Rc::new(BrowserEngine::new_for_mode(mode,window.hwnd(),&data,&article,bounds).unwrap());
        window.set_webview(engine.clone());
        window.show();
        // Keep video areas visible when the three desktop tests run together.
        use windows::Win32::UI::WindowsAndMessaging::{SetWindowPos, SWP_NOSIZE, SWP_NOZORDER, SWP_NOACTIVATE};
        let x = match mode { StreamingEngineMode::Standard => 0, StreamingEngineMode::Ultralight => 580, _ => 1160 };
        unsafe { let _ = SetWindowPos(window.hwnd(), None, x, 40, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE); }
        assert!(server.wait("ready-article",30).is_some());
        if let BrowserEngine::Ultralight(ul) = engine.as_ref() {
            ul.open_media(id,&article).unwrap();
            assert!(server.wait("ready-article",30).is_some());
        }
        let deadline=Instant::now()+Duration::from_secs(10);
        while engine.execute_script_tab(id,"void 0").is_err(){
            assert!(Instant::now()<deadline,"Media renderer command session did not start");
            pump_messages_for(Duration::from_millis(30));
        }

        // A command session can attach before the media document finishes its initial navigation.
        let mut ready=false;
        for _ in 0..10 {
            engine.execute_script_tab(id,"if(window.reportProbe) setTimeout(()=>window.reportProbe('panel-ready',1),700)").unwrap();
            if server.wait("panel-ready",2).is_some(){ready=true;break;}
        }
        assert!(ready,"Media document did not acknowledge the player command");
        let panel=include_str!("../browser/media_center.js");
        let network=include_str!("../browser/network.js");
        let script=format!(r#"
            try{{
            {network}
            if(!document.getElementById('nexora-network-report'))throw Error('Network panel missing');
            {network}
            if(document.getElementById('nexora-network-report'))throw Error('Network panel still open');
            const a=document.createElement('video'), b=document.createElement('video');
            for(const el of [a,b]){{el.muted=true;document.body.prepend(el)}}
            let hits=0;
            a.play=()=>{{hits+=1}}; b.play=()=>{{hits+=10}};
            {panel}
            const ui=document.getElementById('nexora-media-panel').shadowRoot;
            const pick=ui.getElementById('players');
            pick.selectedIndex=1; pick.onchange();
            ui.getElementById('toggle').click();
            const slider=ui.getElementById('volume');
            slider.value=30;slider.oninput();
            const speed=ui.getElementById('speed');
            speed.value='4';speed.onchange();
            const good=hits===1 && a.volume===0.3 && b.volume===0.3 &&
                 speed.value==='4' && ui.getElementById('previousFrame') &&
                 ui.getElementById('frameTools') && ui.getElementById('decode') &&
                 ui.getElementById('balance') && ui.getElementById('remember').disabled;
            const raw=document.createElement('iframe');
            raw.style.cssText='position:absolute;width:300px;height:190px';
            document.body.appendChild(raw);
            pick.onchange();
            const frameList=ui.getElementById('frameList');
            frameList.selectedIndex=frameList.options.length-1;
            ui.getElementById('expandFrame').click();
            const expanded=raw.style.position==='fixed';
            ui.getElementById('expandFrame').click();
            const restored=raw.style.position==='absolute';
            raw.remove();
            ui.getElementById('close').click();
            window.reportProbe('player-check',Number(good&&expanded&&restored&&!document.getElementById('nexora-media-panel')));
            }}catch(e){{window.reportProbe('player-check', ...Array.from(String(e),c=>c.charCodeAt(0)))}}
        "#);
        engine.execute_script_tab(id,&script).unwrap();
        let measured=server.wait("player-check",12);
        engine.close_tab_view(id);
        unsafe{DestroyWindow(window.hwnd()).unwrap();}
        assert_eq!(measured,Some(vec![1.0]));
    }

    #[test]
    #[ignore = "requires a Windows desktop and engine runtimes"]
    fn sustained_iframe_controls() {
        let mode = match std::env::var("NEXORA_TEST_ENGINE").as_deref() {
            Ok("ultralight") => StreamingEngineMode::Ultralight,
            Ok("servo") => StreamingEngineMode::Servo,
            _ => StreamingEngineMode::Standard,
        };
        let server = BenchmarkFixtureServer::start().unwrap();
        let frame = BenchmarkFixtureServer::start().unwrap();
        let article = format!("{}/article",server.base_url);
        let tabs = Rc::new(RefCell::new(TabManager::new()));
        let id = tabs.borrow_mut().create_tab(&article,None);
        let window = HostWindow::new("Nexora embedded playback test", 710,520,ThemePalette::dark(),
            &article,"Google",tabs.clone(),false,10,mode).unwrap();
        window.init_chrome().unwrap();
        let bounds = RECT { left:0, top:80,right:710,bottom:520 };
        let data = ApplicationPaths::resolve().unwrap().engine_data_dir;
        let engine = Rc::new(BrowserEngine::new_for_mode(mode,window.hwnd(),&data,&article,bounds).unwrap());
        window.set_webview(engine.clone());
        window.show();
        // Keep video areas visible when the three desktop tests run together.
        use windows::Win32::UI::WindowsAndMessaging::{SetWindowPos, SWP_NOSIZE, SWP_NOZORDER, SWP_NOACTIVATE};
        let x = match mode { StreamingEngineMode::Standard => 0, StreamingEngineMode::Ultralight => 580, _ => 1160 };
        unsafe { let _ = SetWindowPos(window.hwnd(), None, x, 40, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE); }
        assert!(server.wait("ready-article",30).is_some());
        if let BrowserEngine::Ultralight(ul) = engine.as_ref() {
            ul.open_media(id,&article).unwrap();
            assert!(server.wait("ready-article",30).is_some());
        }
        let deadline=Instant::now()+Duration::from_secs(10);
        while engine.execute_script_tab(id,"void 0").is_err(){
            assert!(Instant::now()<deadline,"Media renderer command session did not start");
            pump_messages_for(Duration::from_millis(30));
        }
        if std::env::var_os("NEXORA_TEST_AUDIO").is_some() {
            engine.execute_script_tab(id,r#"
                (() => {
                    const wave = new Uint8Array(44+16000);
                    const d = new DataView(wave.buffer);
                    const ascii = (offset,text) => [...text].forEach((c,i)=>wave[offset+i]=c.charCodeAt(0));
                    ascii(0,'RIFF');d.setUint32(4,wave.length-8,true);ascii(8,'WAVEfmt ');
                    d.setUint32(16,16,true); d.setUint16(20,1,true);d.setUint16(22,1,true);
                    d.setUint32(24,8000,true);d.setUint32(28,16000,true);d.setUint16(32,2,true);
                    d.setUint16(34,16,true);ascii(36,'data'); d.setUint32(40,16000,true);
                    for(let i=0;i<8000;i++)d.setInt16(44+i*2,1000*Math.sin(i*2*Math.PI*440/8000),true);
                    const a = window.testTone = new Audio('data:audio/wav;base64,'+btoa(String.fromCharCode(...wave)));
                    document.body.appendChild(a); a.loop = true; a.play().catch(()=>reportProbe('blocked',1));
                })()"#).unwrap();
            let mut peak: f32 = 0.0;
            for _ in 0..40 {
                pump_messages_for(Duration::from_millis(100));
                peak=peak.max(crate::media::audio_mute::test_peak().unwrap_or_default().0);
                if peak>0.0001 {break;}
            }
            engine.set_tab_muted(id,true);
            pump_messages_for(Duration::from_millis(700));
            let mut muted: f32=0.0;
            let mut session_muted=true;
            for _ in 0..8 {
                pump_messages_for(Duration::from_millis(100));
                if let Some((raw,flag))=crate::media::audio_mute::test_peak(){
                    muted=muted.max(raw);
                    session_muted &= flag;
                } else {session_muted=false;}
            }
            engine.execute_script_tab(id,"window.testTone?.pause()").unwrap();
            pump_messages_for(Duration::from_millis(200));
            engine.set_tab_muted(id,false);
            println!("WASAPI test tone peak {peak}, raw after mute {muted}, Windows mute {session_muted}");
            assert!(peak>0.0001 && (muted<0.0001 || session_muted),"Missing test tone or failed mute");
        }
        let load = format!(r#"if (!window.probeFrame) {{
            const f = window.probeFrame = document.createElement("iframe");
            f.width=500; f.height=300; f.allow="autoplay"; f.src="{}/soak";
            document.body.prepend(f); scrollTo(0,0);
        }}"#,frame.base_url);
        for _ in 0..10 {
            engine.execute_script_tab(id,&load).unwrap();
            if frame.wait("ready-soak",3).is_some() {break}
        }
        let seconds = std::env::var("NEXORA_SOAK_SECONDS").ok().and_then(|s|s.parse().ok()).unwrap_or(20u64);
        let start = Instant::now();
        let mut cycles = 0;
        loop {
            if cycles>0 && cycles%20==0 {
                engine.execute_script_tab(id,"window.probeFrame.src=window.probeFrame.src").unwrap();
                assert!(frame.wait("ready-soak",25).is_some(),"same URL iframe reload");
            }
            let js = format!("window.probeFrame.contentWindow.postMessage('check{cycles}', '{}')",frame.base_url);
            engine.execute_script_tab(id,&js).unwrap();
            let sample = frame.wait(&format!("check{cycles}"),15);
            assert!(sample.as_ref().is_some_and(|v|v.first()==Some(&1.)), "Iframe did not resume after pause and seek. Cycle {cycles}, {sample:?}");
            cycles += 1;
            if start.elapsed().as_secs() >= seconds {break}
            pump_messages_for(Duration::from_secs(10));
        }
        println!("{mode:?} completed {cycles} iframe control cycles in {:?}",start.elapsed());
        engine.close_tab_view(id);
        unsafe {DestroyWindow(window.hwnd()).unwrap();}
    }

    #[test]
    fn test_benchmark_fixture_server_serves_workloads() {
        let srv = BenchmarkFixtureServer::start().expect("fixture server start");
        assert!(srv.base_url.starts_with("http://127.0.0.1:"));
    }
}
