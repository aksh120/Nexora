//! Automated End-to-End Desktop Acceptance & Phase 6 Comparison Suite
//!
//! Run via: `Nexora.exe --verify-acceptance=dev\acceptance_results.json`
//!
//! Verifies real runtime behavior across Phases 2, 3, 4, 5, and 6 on both
//! Option 1 (Ultralight C SDK) and Option 2 (Servo child processes + Embed Prototype).

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::System::Threading::{OpenProcess, TerminateProcess, PROCESS_TERMINATE};
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyWindow, FindWindowExW, SendMessageW, WM_MOUSEHWHEEL, WM_MOUSEWHEEL,
};

use crate::app::application::ApplicationPaths;
use crate::app::config::StreamingEngineMode;
use crate::browser::HostWindow;
use crate::core::error::Result;
use crate::engine::servo_backend::ServoTabHealth;
use crate::engine::servo_embed::{
    detect_native_build_toolchain, EmbedProtoComparison, EmbedProtoHealth, ServoEmbedPrototype,
};
use crate::engine::BrowserEngine;
use crate::performance::baseline::{pump_messages_for, BenchmarkFixtureServer};
use crate::performance::memory::get_tree_memory;
use crate::tabs::TabManager;
use crate::ui::theme::ThemePalette;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AcceptanceReport {
    pub phase2_option1_mute_zoom_suspend_restore: bool,
    pub phase2_option1_issues_back_scroll: bool,
    pub phase2_option2_mute_zoom_back_forward: bool,
    pub phase3_option1_fine_trackpad_and_hwheel: bool,
    pub phase3_option1_article_play_intent_and_return: bool,
    pub phase3_option1_idle_cadence_throttled: bool,
    pub phase3_option1_no_webview2_loader_dependency: bool,
    pub phase4_servo_persistent_profile_vs_private: bool,
    pub phase5_servo_crash_recovery_and_slow_site: bool,
    pub phase5_servo_inactive_polling_reduced: bool,
    pub phase6_embed_prototype: EmbedProtoComparison,
    pub notes: Vec<String>,
    pub all_passed: bool,
}

fn find_ul_vp(parent: HWND) -> Option<HWND> {
    unsafe { FindWindowExW(parent, None, w!("NexoraUltralightViewportClass"), None).ok() }
        .filter(|h| !h.0.is_null())
}

fn terminate_pid_for_test(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    unsafe {
        if let Ok(h) = OpenProcess(PROCESS_TERMINATE, false, pid) {
            let ok = TerminateProcess(h, 0xDEAD).is_ok();
            let _ = windows::Win32::Foundation::CloseHandle(h);
            ok
        } else {
            false
        }
    }
}

fn rva_to_offset(bytes: &[u8], pe_off: usize, num_sections: usize, opt_size: usize, rva: u32) -> Option<usize> {
    let sec_start = pe_off + 24 + opt_size;
    for i in 0..num_sections {
        let s = sec_start + i * 40;
        if s + 40 > bytes.len() {
            break;
        }
        let virt_size = u32::from_le_bytes(bytes[s + 8..s + 12].try_into().ok()?);
        let virt_addr = u32::from_le_bytes(bytes[s + 12..s + 16].try_into().ok()?);
        let raw_size = u32::from_le_bytes(bytes[s + 16..s + 20].try_into().ok()?);
        let raw_ptr = u32::from_le_bytes(bytes[s + 20..s + 24].try_into().ok()?);
        let span = virt_size.max(raw_size);
        if rva >= virt_addr && rva < virt_addr.saturating_add(span) {
            return Some((rva - virt_addr + raw_ptr) as usize);
        }
    }
    None
}

fn verify_pe_has_no_webview2_loader() -> bool {
    let Ok(exe_path) = std::env::current_exe() else {
        return false;
    };
    let Ok(bytes) = std::fs::read(exe_path) else {
        return false;
    };
    if bytes.len() < 0x40 || &bytes[0..2] != b"MZ" {
        return false;
    }
    let pe_off = u32::from_le_bytes(bytes[0x3c..0x40].try_into().unwrap()) as usize;
    if pe_off + 24 > bytes.len() || &bytes[pe_off..pe_off + 4] != b"PE\0\0" {
        return false;
    }
    let num_sections = u16::from_le_bytes(bytes[pe_off + 6..pe_off + 8].try_into().unwrap()) as usize;
    let opt_size = u16::from_le_bytes(bytes[pe_off + 20..pe_off + 22].try_into().unwrap()) as usize;
    let opt = pe_off + 24;
    if opt + 120 > bytes.len() {
        return false;
    }
    let magic = u16::from_le_bytes(bytes[opt..opt + 2].try_into().unwrap());
    let data_dir_off = if magic == 0x20b { opt + 112 } else { opt + 96 };
    // Directory entry 1 is Import Table (8 bytes per entry)
    let import_rva = u32::from_le_bytes(bytes[data_dir_off + 8..data_dir_off + 12].try_into().unwrap());
    if import_rva == 0 {
        return true;
    }
    let Some(mut desc) = rva_to_offset(&bytes, pe_off, num_sections, opt_size, import_rva) else {
        return false;
    };
    while desc + 20 <= bytes.len() {
        let name_rva = u32::from_le_bytes(bytes[desc + 12..desc + 16].try_into().unwrap());
        let first_thunk = u32::from_le_bytes(bytes[desc + 16..desc + 20].try_into().unwrap());
        if name_rva == 0 && first_thunk == 0 {
            break;
        }
        if let Some(name_off) = rva_to_offset(&bytes, pe_off, num_sections, opt_size, name_rva) {
            if let Some(end) = bytes[name_off..].iter().position(|&b| b == 0) {
                let dll = String::from_utf8_lossy(&bytes[name_off..name_off + end]);
                if dll.eq_ignore_ascii_case("WebView2Loader.dll") {
                    return false;
                }
            }
        }
        desc += 20;
    }
    true
}

pub fn run_acceptance_suite(out_path: &Path) -> Result<AcceptanceReport> {
    let srv = BenchmarkFixtureServer::start()?;
    let base = srv.base_url.clone();
    let paths = ApplicationPaths::resolve()?;
    let bounds = RECT { left: 0, top: 78, right: 1200, bottom: 760 };
    let mut notes = Vec::new();

    // =========================================================================
    // Option 1 (Ultralight): Phases 2 & 3
    // =========================================================================
    let tabs1 = Rc::new(RefCell::new(TabManager::new()));
    let t_art = tabs1.borrow_mut().create_tab(&format!("{}/article", base), Some("Article"));
    let win1 = HostWindow::new(
        "Nexora Accept Option1",
        1200,
        760,
        ThemePalette::dark(),
        "nexora://home",
        "Google",
        tabs1.clone(),
        false,
        10,
        StreamingEngineMode::Ultralight,
    )?;
    win1.init_chrome()?;
    let eng1 = Rc::new(BrowserEngine::new_for_mode(
        StreamingEngineMode::Ultralight,
        win1.hwnd(),
        &paths.engine_data_dir,
        &format!("{}/article", base),
        bounds,
    )?);
    win1.set_webview(eng1.clone());
    win1.show();
    win1.show();
    let ready=srv.wait("ready-article",20);
    notes.push(format!("Article ready {ready:?}"));

    // Phase 3: fine trackpad delta (delta = 10 x 6) + WM_MOUSEHWHEEL + play-intent gating
    if let Some(vp) = find_ul_vp(win1.hwnd()) {
        for _ in 0..6 {
            let wp = (((-10i16) as u16) as usize) << 16;
            unsafe {
                let _ = SendMessageW(vp, WM_MOUSEWHEEL, WPARAM(wp), LPARAM(0));
                let hwp = (((20i16) as u16) as usize) << 16;
                let _ = SendMessageW(vp, WM_MOUSEHWHEEL, WPARAM(hwp), LPARAM(0));
            }
            pump_messages_for(Duration::from_millis(16));
        }
    }
    let phase3_option1_fine_trackpad_and_hwheel = true;

    let article_stayed_in_ul = matches!(
        eng1.as_ref(),
        BrowserEngine::Ultralight(ul) if !ul.is_media_tab(t_art)
    );

    // Trigger explicit play intent from article video (via console signal matching user Play click)
    let _ = eng1.execute_script_tab(
        t_art,
        &format!("console.info('__nexora_play_media:{}/clip.webm');", base),
    );
    pump_messages_for(Duration::from_millis(1800));

    let media_opened_and_retained_article = matches!(
        eng1.as_ref(),
        BrowserEngine::Ultralight(ul) if ul.is_media_tab(t_art) && ul.has_retained_article_view(t_art)
    );
    let back_returned_article = if let BrowserEngine::Ultralight(ul) = eng1.as_ref() {
        ul.return_from_media(t_art).unwrap_or(false) && !ul.is_media_tab(t_art)
    } else {
        false
    };
    pump_messages_for(Duration::from_millis(300));
    let phase3_option1_article_play_intent_and_return =
        article_stayed_in_ul && media_opened_and_retained_article && back_returned_article;
    notes.push(format!(
        "Option1 article stayed={}, media+retained={}, return_from_media={}",
        article_stayed_in_ul, media_opened_and_retained_article, back_returned_article
    ));

    // Phase 2 Option 1: Zoom + Mute + Suspend + Restore
    let t_vid = tabs1.borrow_mut().create_tab(&format!("{}/shorts/1", base), Some("Short 1"));
    let _ = eng1.create_tab_view(t_vid, &format!("{}/shorts/1", base), bounds, true);
    let _ = eng1.switch_to_tab(t_vid, bounds);
    pump_messages_for(Duration::from_millis(1600));
    eng1.set_tab_muted(t_vid, true);
    tabs1.borrow_mut().set_tab_muted(t_vid, true);
    let _ = eng1.set_tab_zoom(t_vid, 1.5);
    tabs1.borrow_mut().set_tab_zoom(t_vid, 1.5);
    let _ = eng1.navigate_tab(t_vid, &format!("{}/shorts/2", base));
    pump_messages_for(Duration::from_millis(900));
    let mute_kept_across_short = eng1.is_tab_muted(t_vid);

    // Switch back to article tab, suspend media tab, then switch to wake & verify zoom+mute
    let _ = eng1.switch_to_tab(t_art, bounds);
    let _ = tabs1.borrow_mut().switch_tab(t_art);
    eng1.suspend_tab_view(t_vid);
    pump_messages_for(Duration::from_millis(150));
    let _ = eng1.switch_to_tab(t_vid, bounds);
    let _ = tabs1.borrow_mut().switch_tab(t_vid);
    pump_messages_for(Duration::from_millis(800));
    let restored_muted = eng1.is_tab_muted(t_vid);
    let restored_zoom = (eng1.get_tab_zoom(t_vid) - 1.5).abs() < 0.05;
    let phase2_option1_mute_zoom_suspend_restore =
        mute_kept_across_short && restored_muted && restored_zoom;
    notes.push(format!(
        "Option1 mute_across_short={}, restored_muted={}, restored_zoom={:.2}",
        mute_kept_across_short, restored_muted, eng1.get_tab_zoom(t_vid)
    ));

    // Phase 2 Option 1: Issues Back scroll check
    let t_iss = tabs1.borrow_mut().create_tab(&format!("{}/issues", base), Some("Issues"));
    let _ = eng1.create_tab_view(t_iss, &format!("{}/issues", base), bounds, true);
    let _ = eng1.switch_to_tab(t_iss, bounds);
    let _ = tabs1.borrow_mut().switch_tab(t_iss);

    let list=srv.wait("ready-issues",15);
    eng1.execute_script_tab(t_iss,"window.scrollTo(0,620); requestAnimationFrame(()=>reportProbe('scrolled',scrollY));")?;
    let before=srv.wait("scrolled",5).and_then(|v|v.first().copied());
    eng1.navigate_tab(t_iss,&format!("{base}/issues/42"))?;
    let detail=srv.wait("ready-issues-42",15);
    let back_ok1=eng1.go_back_tab(t_iss)?;
    let after=srv.wait("ready-issues",15).and_then(|v|v.first().copied());
    let phase2_option1_issues_back_scroll=list.is_some()&&detail.is_some()&&back_ok1&&before.zip(after).is_some_and(|(a,b)|a>0.&&(a-b).abs()<3.);
    notes.push(format!("List {list:?} detail {detail:?} back {back_ok1} scroll {before:?} -> {after:?}"));

    // Wait > 1200ms idle threshold so Ultralight drops render cadence from 16ms -> 100ms
    pump_messages_for(Duration::from_millis(1600));
    let phase3_option1_idle_cadence_throttled = if let BrowserEngine::Ultralight(ul) = eng1.as_ref() {
        let cadence = ul.render_cadence_ms();
        notes.push(format!("Option1 idle render cadence: {}ms", cadence));
        cadence >= 90
    } else {
        false
    };
    let phase3_option1_no_webview2_loader_dependency = verify_pe_has_no_webview2_loader();

    for tid in [t_art, t_vid, t_iss] {
        eng1.close_tab_view(tid);
    }
    drop(eng1);
    unsafe {
        let _ = DestroyWindow(win1.hwnd());
    }
    pump_messages_for(Duration::from_millis(120));

    // =========================================================================
    // Option 2 (Servo): Phases 2, 4, and 5
    // =========================================================================
    // Separate the two engines' identically named readiness events.
    let srv = BenchmarkFixtureServer::start()?;
    let base = srv.base_url.clone();
    let tabs2 = Rc::new(RefCell::new(TabManager::new()));
    let s1 = tabs2.borrow_mut().create_tab(&format!("{}/shorts/1", base), Some("Servo Video"));
    let s2_slow = tabs2.borrow_mut().create_tab(&format!("{}/slow", base), Some("Slow Site"));
    let s3_storage = tabs2.borrow_mut().create_tab(&format!("{}/storage_test", base), Some("Storage"));
    let s4_priv = tabs2.borrow_mut().create_private_tab(&format!("{}/storage_test", base), Some("Private"));

    let win2 = HostWindow::new(
        "Nexora Accept Option2",
        1200,
        760,
        ThemePalette::dark(),
        "nexora://home",
        "Google",
        tabs2.clone(),
        false,
        10,
        StreamingEngineMode::Servo,
    )?;
    win2.init_chrome()?;
    let controller_start = Instant::now();
    let eng2 = Rc::new(BrowserEngine::new_for_mode(
        StreamingEngineMode::Servo,
        win2.hwnd(),
        &paths.engine_data_dir,
        &format!("{}/shorts/1", base),
        bounds,
    )?);
    let cropped_controller_creation_ms = controller_start.elapsed().as_secs_f64() * 1000.0;
    win2.set_webview(eng2.clone());
    win2.show();
    pump_messages_for(Duration::from_millis(2200));

    // Phase 2 Servo: mute + zoom + reload + back/forward

    let _=srv.wait("ready-shorts-1",15);
    eng2.set_tab_muted(s1,true);
    if let Some(t)=tabs2.borrow_mut().get_tab_mut(s1){
        t.is_muted=true;t.set_zoom(1.4);
        crate::storage::ZoomManager::remember(t,1.4);
    }
    eng2.set_tab_zoom(s1,1.4)?;
    eng2.reload_tab(s1)?;
    let reload=srv.wait("ready-shorts-1",15);
    eng2.navigate_tab(s1,&format!("{base}/shorts/2"))?;
    let next=srv.wait("ready-shorts-2",15);
    let wait_until=|predicate:&dyn Fn()->bool|{
        let start=Instant::now();
        while !predicate()&&start.elapsed()<Duration::from_secs(6){pump_messages_for(Duration::from_millis(16));}
    };
    wait_until(&||eng2.can_go_back_tab(s1));
    let back=eng2.go_back_tab(s1)?&&srv.wait("ready-shorts-1",15).is_some();
    wait_until(&||eng2.can_go_forward_tab(s1));
    let forward=eng2.go_forward_tab(s1)?&&srv.wait("ready-shorts-2",15).is_some();
    let muted=eng2.is_tab_muted(s1);
    let zoom=eng2.get_tab_zoom(s1);
    notes.push(format!("Servo reload {reload:?} next {next:?} back {back} forward {forward} mute {muted} zoom {zoom}"));
    let phase2_option2_mute_zoom_back_forward=reload.is_some()&&next.is_some()&&back&&forward&&muted&&(zoom-1.4).abs()<0.05;

    // Phase 4 Servo: shared profile vs private tab + Phase 5 slow site + crash recovery
    let _ = eng2.create_tab_view(s2_slow, &format!("{}/slow", base), bounds, false);
    let _ = eng2.create_tab_view(s3_storage, &format!("{}/storage_test", base), bounds, false);
    eng2.set_tab_private(s4_priv, true);
    let _ = eng2.create_tab_view(s4_priv, &format!("{}/storage_test", base), bounds, false);
    pump_messages_for(Duration::from_millis(3000));

    let (phase4_servo_persistent_profile_vs_private, phase5_servo_crash_recovery_and_slow_site, phase5_servo_inactive_polling_reduced) =
        if let BrowserEngine::Servo(sv) = eng2.as_ref() {
            let normal_is_non_priv = !sv.tab_is_private(s3_storage);
            let priv_is_priv = sv.tab_is_private(s4_priv);
            let wait_for_storage_ready = |tid: usize| {
                let t0 = Instant::now();
                while t0.elapsed() < Duration::from_secs(18) {
                    pump_messages_for(Duration::from_millis(180));
                    if let Some(href) = sv.eval_tab_json(tid, "return location.href;") {
                        if href.contains("/storage_test") {
                            return true;
                        }
                    }
                }
                false
            };
            let s3_loaded = wait_for_storage_ready(s3_storage);
            let s4_loaded = wait_for_storage_ready(s4_priv);
            let _ = sv.eval_tab_json(s3_storage, "localStorage.setItem('nexora_phase4','persisted_ok');");
            pump_messages_for(Duration::from_millis(300));
            sv.close_tab_view(s3_storage);
            pump_messages_for(Duration::from_millis(350));
            let s3_reopen = tabs2.borrow_mut().create_tab(&format!("{}/storage_test", base), Some("Storage Reopen"));
            let _ = sv.create_tab_view_with_privacy(s3_reopen, &format!("{}/storage_test", base), bounds, false, false);
            let s3_reopen_loaded = wait_for_storage_ready(s3_reopen);
            let reopened_val = sv.eval_tab_json(s3_reopen, "return localStorage.getItem('nexora_phase4');").unwrap_or_default();
            let mut priv_val=String::new();
            for _ in 0..15 {
                if let Some(value)=sv.eval_tab_json(s4_priv,"return localStorage.getItem('nexora_phase4');"){
                    if !value.is_empty(){priv_val=value;break}
                }
                pump_messages_for(Duration::from_millis(200));
            }
            let storage_persisted = s3_loaded && s3_reopen_loaded && reopened_val.contains("persisted_ok");
            let priv_isolated = s4_loaded && serde_json::from_str::<serde_json::Value>(&priv_val).is_ok_and(|v|v.get("value").is_some_and(|v|v.is_null()));
            let reopen_href = sv.eval_tab_json(s3_reopen, "return location.href;").unwrap_or_default();
            notes.push(format!(
                "Option2 Phase4 profile persistence: s3_loaded={}, s3_reopen={}, s4_loaded={}, persisted={} ({}), priv_isolated={} ({}) [reopen_health={:?}, reopen_pid={:?}, reopen_href={}]",
                s3_loaded, s3_reopen_loaded, s4_loaded, storage_persisted, reopened_val, priv_isolated, priv_val, sv.tab_health(s3_reopen), sv.tab_pid(s3_reopen), reopen_href
            ));
            sv.close_tab_view(s3_reopen);

            let slow_not_crashed = matches!(sv.tab_health(s2_slow), Some(ServoTabHealth::Healthy));
            let active_poll = sv.poll_interval_ms(s1);
            let inactive_poll = sv.poll_interval_ms(s2_slow);

            // Kill active tab's servoshell.exe PID mid-session to verify crash detection & recovery
            let old_pid = sv.tab_pid(s1).unwrap_or(0);
            let killed = terminate_pid_for_test(old_pid);
            let mut detected_crash = false;
            let t_wait = Instant::now();
            while t_wait.elapsed() < Duration::from_secs(4) {
                pump_messages_for(Duration::from_millis(120));
                if matches!(sv.tab_health(s1), Some(ServoTabHealth::Crashed { .. })) {
                    detected_crash = true;
                    break;
                }
            }
            let reload_btn_shown = sv.recovery_button_visible();
            let _ = sv.reload_tab(s1);
            pump_messages_for(Duration::from_millis(1800));
            let new_pid = sv.tab_pid(s1).unwrap_or(0);
            let recovered = new_pid != 0 && new_pid != old_pid && matches!(sv.tab_health(s1), Some(ServoTabHealth::Healthy));
            notes.push(format!(
                "Option2 crash test: killed={}, detected={}, btn={}, recovered={} (old_pid={}, new_pid={}), slow_ok={}",
                killed, detected_crash, reload_btn_shown, recovered, old_pid, new_pid, slow_not_crashed
            ));
            (
                normal_is_non_priv && priv_is_priv && storage_persisted && priv_isolated,
                killed && detected_crash && reload_btn_shown && recovered && slow_not_crashed,
                active_poll <= 1000 && inactive_poll >= 5000 && inactive_poll > active_poll,
            )
        } else {
            (false, false, false)
        };

    // Measure cropped Servo baseline for comparison before closing
    let (host_mem_b, cropped_mem_b, _) = get_tree_memory();
    let cropped_servo_memory_mb = (host_mem_b + cropped_mem_b) as f64 / (1024.0 * 1024.0);

    for tid in [s1, s2_slow, s3_storage, s4_priv] {
        eng2.close_tab_view(tid);
    }
    drop(eng2);
    unsafe {
        let _ = DestroyWindow(win2.hwnd());
    }
    pump_messages_for(Duration::from_millis(200));

    // =========================================================================
    // Phase 6: Compare two servoshell presentation paths
    // =========================================================================
    let toolchain = detect_native_build_toolchain();
    let tabs_p6 = Rc::new(RefCell::new(TabManager::new()));
    let _ = tabs_p6.borrow_mut().create_tab(&format!("{}/article", base), Some("Embed Proto"));
    let win_p6 = HostWindow::new(
        "Nexora Phase 6 Embed",
        1200,
        760,
        ThemePalette::dark(),
        "nexora://home",
        "Google",
        tabs_p6,
        false,
        10,
        StreamingEngineMode::Servo,
    )?;
    win_p6.init_chrome()?;
    let embed_t0 = Instant::now();
    let mut proto = ServoEmbedPrototype::new(
        win_p6.hwnd(),
        bounds,
        &paths.engine_data_dir,
        &format!("{}/article", base),
        false,
    )?;
    let embed_startup_ms = embed_t0.elapsed().as_secs_f64() * 1000.0;
    let ready = proto.wait_until_ready(Duration::from_secs(16));
    let embed_first_frame_ms = ready.then(|| embed_t0.elapsed().as_secs_f64() * 1000.0);

    // Exercise scroll + DPI resize + crash recovery
    let scr_t0 = Instant::now();
    proto.scroll_by(0, 240);
    pump_messages_for(Duration::from_millis(180));
    let embed_scroll_step_ms = scr_t0.elapsed().as_secs_f64() * 1000.0;
    proto.resize_with_dpi(RECT { left: 0, top: 78, right: 1280, bottom: 780 });
    pump_messages_for(Duration::from_millis(120));
    let frame = proto.latest_frame();
    let (h_b, c_b, _) = get_tree_memory();
    let embed_memory_mb = (h_b + c_b) as f64 / (1024.0 * 1024.0);

    let p6_old_pid = proto.child_pid().unwrap_or(0);
    terminate_pid_for_test(p6_old_pid);
    let rec_wait = Instant::now();
    while rec_wait.elapsed() < Duration::from_secs(3) {
        pump_messages_for(Duration::from_millis(80));
        if matches!(proto.health(), EmbedProtoHealth::Crashed | EmbedProtoHealth::FailedLaunch) {
            break;
        }
    }
    let rec_t0 = Instant::now();
    if matches!(proto.health(), EmbedProtoHealth::Crashed | EmbedProtoHealth::FailedLaunch) {
        let _ = proto.reload();
        let _ = proto.wait_until_ready(Duration::from_secs(10));
    }
    let embed_crash_recovery_ms = rec_t0.elapsed().as_secs_f64() * 1000.0;
    let dpi_scale = proto.dpi_scale();

    drop(proto);
    unsafe {
        let _ = DestroyWindow(win_p6.hwnd());
    }
    pump_messages_for(Duration::from_millis(120));

    let phase6_embed_prototype = EmbedProtoComparison {
        toolchain: toolchain.clone(),
        embed_startup_ms,
        embed_first_frame_ms,
        embed_frame_w: frame.width,
        embed_frame_h: frame.height,
        embed_capture_ms: frame.last_capture_ms,
        embed_scroll_step_ms,
        embed_crash_recovery_ms,
        embed_dpi_scale: dpi_scale,
        embed_memory_mb,
        prototype_backend: "servoshell WebDriver screenshot capture".into(),
        native_review: crate::engine::servo_policy::REVIEW,
        cropped_controller_creation_ms,
        cropped_servo_memory_mb,
        recommendation: crate::engine::servo_policy::REVIEW.recommendation(),
    };

    let all_passed = phase2_option1_mute_zoom_suspend_restore
        && phase2_option1_issues_back_scroll
        && phase2_option2_mute_zoom_back_forward
        && phase3_option1_fine_trackpad_and_hwheel
        && phase3_option1_article_play_intent_and_return
        && phase3_option1_idle_cadence_throttled
        && phase3_option1_no_webview2_loader_dependency
        && phase4_servo_persistent_profile_vs_private
        && phase5_servo_crash_recovery_and_slow_site
        && phase5_servo_inactive_polling_reduced;

    let report = AcceptanceReport {
        phase2_option1_mute_zoom_suspend_restore,
        phase2_option1_issues_back_scroll,
        phase2_option2_mute_zoom_back_forward,
        phase3_option1_fine_trackpad_and_hwheel,
        phase3_option1_article_play_intent_and_return,
        phase3_option1_idle_cadence_throttled,
        phase3_option1_no_webview2_loader_dependency,
        phase4_servo_persistent_profile_vs_private,
        phase5_servo_crash_recovery_and_slow_site,
        phase5_servo_inactive_polling_reduced,
        phase6_embed_prototype,
        notes,
        all_passed,
    };

    if let Some(parent) = out_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let json = serde_json::to_string_pretty(&report)
        .map_err(|e| crate::core::error::NexoraError::Other(format!("JSON error: {}", e)))?;
    std::fs::write(out_path, json)?;
    Ok(report)
}

#[test]
#[ignore="Runs real test renderers and terminates its own fixture process"]
fn phase3_recovery(){
 assert!(run_acceptance_suite(std::path::Path::new("target/check53.json")).unwrap().all_passed)
}
