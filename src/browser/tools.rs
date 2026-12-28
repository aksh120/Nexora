//! Native tools shared by the three browser modes.
use super::*;

fn menu_text(title: &str) -> String {
    title
        .chars()
        .filter(|c| {
            !c.is_control() && !matches!(*c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
        .take(52)
        .collect::<String>()
        .replace('&', "&&")
}

#[test]
fn menu_labels_cannot_insert_shortcuts() {
    assert_eq!(menu_text("A&B\tCtrl+T\n"), "A&&BCtrl+T");
}

fn process_stats(pid: u32) -> String {
    use windows::Win32::Foundation::{CloseHandle, FILETIME};
    use windows::Win32::System::Threading::{
        GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    let Some(mib) = crate::performance::memory::renderer_private_mib(pid) else {
        return "Unavailable".into();
    };
    let mut stats = format!("PID {pid} · {mib} MiB private");
    unsafe {
        if let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
            let [mut start, mut end, mut kernel, mut user] = [FILETIME::default(); 4];
            if GetProcessTimes(handle, &mut start, &mut end, &mut kernel, &mut user).is_ok() {
                let ticks =
                    |v: FILETIME| ((v.dwHighDateTime as u64) << 32) | v.dwLowDateTime as u64;
                stats.push_str(&format!(
                    " · {:.1}s CPU",
                    (ticks(kernel) + ticks(user)) as f64 / 1e7
                ));
            }
            let _ = CloseHandle(handle);
        }
    }
    stats
}

impl HostWindow {
    // Return a one-based selection. No model borrow crosses the nested message loop.
    pub(super) unsafe fn choose(hwnd: HWND, heading: &str, items: &[String]) -> usize {
        use windows::Win32::UI::WindowsAndMessaging::{GetCursorPos, MF_GRAYED};
        let Ok(menu) = CreatePopupMenu() else {
            return 0;
        };
        let _ = AppendMenuW(menu, MF_GRAYED, 0, &windows::core::HSTRING::from(heading));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        for (i, item) in items.iter().enumerate() {
            let _ = AppendMenuW(
                menu,
                MF_STRING,
                i + 1,
                &windows::core::HSTRING::from(item.as_str()),
            );
        }
        let mut pt = windows::Win32::Foundation::POINT::default();
        let _ = GetCursorPos(&mut pt);
        let cmd = TrackPopupMenuEx(
            menu,
            TPM_RETURNCMD.0 | TPM_NONOTIFY.0,
            pt.x,
            pt.y,
            hwnd,
            None,
        );
        let _ = DestroyMenu(menu);
        cmd.0 as usize
    }

    pub(super) unsafe fn tasks(hwnd: HWND, ptr: *mut WindowContext) {
        loop {
            let mut rows = vec!["Refresh snapshot".to_string()];
            let mut ids = Vec::new();
            for tab in (*ptr)
                .tab_manager
                .borrow()
                .tabs()
                .iter()
                .filter(|t| !t.is_private)
            {
                let id = tab.id;
                let renderer = match (*ptr).webview.as_deref() {
                    Some(BrowserEngine::Servo(s)) => s.tab_pid(id),
                    Some(BrowserEngine::Ultralight(u)) => u.media.get().and_then(|s| s.tab_pid(id)),
                    _ => None,
                };
                let usage = if tab.is_suspended() {
                    "Suspended".into()
                } else if let Some(pid) = renderer {
                    format!("Servo · {}", process_stats(pid))
                } else {
                    "Shared or unavailable".into()
                };
                let audio = if tab.is_muted {
                    " · Muted"
                } else if tab.media_active || tab.is_playing_audio {
                    " · Playing"
                } else {
                    ""
                };
                rows.push(format!(
                    "#{} {}{}\t{}",
                    id,
                    menu_text(&tab.title),
                    audio,
                    usage
                ));
                ids.push(id);
            }
            let cmd = Self::choose(
                hwnd,
                &format!("Task manager · Host {}", process_stats(std::process::id())),
                &rows,
            );
            if cmd == 1 {
                continue;
            }
            let Some(&id) = ids.get(cmd.wrapping_sub(2)) else {
                return;
            };
            match Self::choose(
                hwnd,
                &format!("Tab #{id}"),
                &[
                    "Switch to tab".into(),
                    "Mute / unmute".into(),
                    "Suspend idle tab".into(),
                ],
            ) {
                1 => Self::select_tab(hwnd, ptr, id),
                2 => Self::mute_id(hwnd, ptr, id),
                3 => {
                    if let Some(engine) = (*ptr).webview.as_ref() {
                        if !engine.protects_background_work(id)
                            && (*ptr).tab_manager.borrow_mut().suspend_tab(id)
                        {
                            engine.suspend_tab_view(id);
                            let _ = InvalidateRect(hwnd, None, false);
                        }
                    }
                }
                _ => continue,
            }
            return;
        }
    }

    unsafe fn mute_id(hwnd: HWND, ptr: *mut WindowContext, id: usize) {
        let muted = (*ptr).tab_manager.borrow_mut().toggle_tab_mute(id);
        if let (Some(engine), Some(on)) = (&(*ptr).webview, muted) {
            engine.set_tab_muted(id, on);
            let _ = InvalidateRect(hwnd, None, false);
        }
    }
}

impl HostWindow {
    pub(crate) unsafe fn select_tab(hwnd: HWND, ptr: *mut WindowContext, id: usize) {
        let mut tabs = (*ptr).tab_manager.borrow_mut();
        let was_suspended = tabs.get_tab(id).map(|t| t.is_suspended()).unwrap_or(false);
        if tabs.switch_tab(id) {
            if let Some(active) = tabs.get_active_tab() {
                let url = active.url.clone();
                let title = active.title.clone();
                let tab_zoom = active.zoom_factor;
                let tab_muted = active.is_muted;
                drop(tabs);
                if was_suspended {
                    log::info!(
                        "Waking suspended/lazy tab #{} and navigating to {}",
                        id,
                        url
                    );
                }

                // Update bookmark star state for switched tab
                Self::refresh_bookmark(hwnd, &url);

                if let Some(ref mut chrome) = (*ptr).chrome {
                    chrome.set_omnibox_text(&url);
                    chrome.set_is_bookmarked(false);
                }
                (*ptr).sync_tab_loader(hwnd, id);

                // Update window title immediately to this tab's own title
                let full_title = format!("{} - Nexora", title);
                let wide_title: Vec<u16> = full_title
                    .encode_utf16()
                    .chain(std::iter::once(0))
                    .collect();
                let _ = windows::Win32::UI::WindowsAndMessaging::SetWindowTextW(
                    hwnd,
                    windows::core::PCWSTR(wide_title.as_ptr()),
                );

                // Instant multi-controller visibility switch (< 15ms)
                let (x, y, w, h) = (*ptr).current_webview_rect();
                let bounds = RECT {
                    left: x,
                    top: y,
                    right: x + w,
                    bottom: y + h,
                };
                let t0 = std::time::Instant::now();
                if let Some(ref webview) = (*ptr).webview {
                    Self::activate_tab(hwnd, webview, id, bounds);
                    if (webview.get_tab_zoom(id)-tab_zoom).abs()>0.001 { let _ = webview.set_tab_zoom(id, tab_zoom); }
                    if webview.is_tab_muted(id)!=tab_muted { webview.set_tab_muted(id,tab_muted); }
                }
                let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
                log::info!(
                    "[Tab Switch] Switched to tab #{} in {:.2} ms (instant persistent view)",
                    id,
                    elapsed_ms
                );

                let _ = InvalidateRect(hwnd, None, false);
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Profile {
    #[default]
    Balanced,
    Performance,
    BatterySaver,
    Streaming,
}

impl Profile {
    pub(crate) fn policy(self, base: u32) -> (u32, usize, u64) {
        match self {
            Self::Balanced => (base, 4, 90),
            Self::Performance => (30, 8, 180),
            Self::BatterySaver => (2, 1, 30),
            Self::Streaming => (15, 5, 120),
        }
    }
}

#[test]
fn profile_limits_preserve_custom_balanced_timeout() {
    assert_eq!(Profile::Balanced.policy(7), (7, 4, 90));
    assert!(Profile::Performance.policy(7).1 > Profile::BatterySaver.policy(7).1);
    assert_eq!(Profile::Streaming.policy(7).2, 120);
}

impl HostWindow {
    pub(super) unsafe fn profiles(hwnd: HWND, ptr: *mut WindowContext) {
        let choices = [
            Profile::Balanced,
            Profile::Performance,
            Profile::BatterySaver,
            Profile::Streaming,
        ];
        let items = ["Balanced", "Performance", "Battery Saver", "Streaming"]
            .iter()
            .zip(choices)
            .map(|(name, mode)| {
                if mode == (*ptr).profile {
                    format!("✓ {name}")
                } else {
                    name.to_string()
                }
            })
            .collect::<Vec<_>>();
        let index = Self::choose(hwnd, "Performance profile", &items);
        let Some(&mode) = choices.get(index.wrapping_sub(1)) else {
            return;
        };
        if let Ok(paths) = crate::app::application::ApplicationPaths::resolve() {
            let mut cfg = crate::app::config::NexoraConfig::load_or_default(&paths.app_data_dir);
            cfg.profile = mode;
            if cfg.save(&paths.app_data_dir).is_ok() {
                (*ptr).profile = mode;
                (*ptr).suspension_engine.base_timeout_minutes =
                    mode.policy(cfg.suspension_timeout_minutes).0;
            }
        }
    }
}

const CONTROL: &str = include_str!("media_control.js");

impl HostWindow {
    pub(super) unsafe fn media_controls(hwnd: HWND, ptr: *mut WindowContext) {
        let mut players = (*ptr)
            .tab_manager
            .borrow()
            .tabs()
            .iter()
            .filter(|t| !t.is_private && !t.is_suspended() && !t.url.starts_with("nexora://"))
            .map(|t| {
                (
                    t.id,
                    t.media_active || t.is_playing_audio,
                    menu_text(&t.title),
                    t.is_muted,
                )
            })
            .collect::<Vec<_>>();
        players.sort_by_key(|p| !p.1);
        let mut items = vec![if players.is_empty() {
            "No available media tabs".into()
        } else {
            "Pause all".into()
        }];
        for (id, playing, title, muted) in &players {
            items.push(format!(
                "#{id} {title}\t{}{}",
                if *playing { "Playing" } else { "Page" },
                if *muted { " · Muted" } else { "" }
            ));
        }
        let profile=items.len()+1;
        items.push(format!("Performance profile · {:?} (Streaming available)",(*ptr).profile));
        let choice = Self::choose(hwnd, "Media center · Regular tabs", &items);
        if choice==profile{Self::profiles(hwnd,ptr);return;}
        let Some(engine) = (*ptr).webview.clone() else {
            return;
        };
        let send = |id, cmd: &str| {
            let script = format!("({CONTROL})('{cmd}');");
            let _ = engine.execute_script_tab(id, &script);
        };
        if choice == 1 {
            for (id, ..) in players {
                send(id, "pause");
            }
        } else if let Some((id, _, title, _)) = players.get(choice.wrapping_sub(2)) {
            let actions = [
                "Play",
                "Pause",
                "Back 10 seconds",
                "Forward 10 seconds",
                "Mute / unmute",
                "Switch to tab",
                "Open player selector, volume and quality",
            ]
            .map(String::from);
            match Self::choose(hwnd, title, &actions) {
                1 => send(*id, "play"),
                2 => send(*id, "pause"),
                3 => send(*id, "back"),
                4 => send(*id, "forward"),
                5 => Self::mute_id(hwnd, ptr, *id),
                6 => Self::select_tab(hwnd, ptr, *id),
                7 => {
                    if (*ptr).tab_manager.borrow().get_tab(*id).is_none_or(|t|t.is_private||t.is_suspended()){return}
                    Self::select_tab(hwnd,ptr,*id);
                    if engine.execute_script_tab(*id,include_str!("media_center.js")).is_err(){
                        Self::choose(hwnd,"Player not ready. Retry once the page loads.",&[]);
                    }
                }
                _ => {}
            }
        }
    }
}

use crate::app::config::StreamingEngineMode as Mode;

fn site_key(url: &str) -> Option<String> {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))?;
    let host = rest.split(['/', '?', '#']).next()?;
    if host.is_empty()
        || !host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-:".contains(&b))
    {
        return None;
    }
    Some(host.to_ascii_lowercase())
}

#[test]
fn routing_uses_exact_authority_only() {
    assert_eq!(
        site_key("https://News.test:443/path?q").unwrap(),
        "news.test:443"
    );
    assert_eq!(site_key("http://a.test?next=b.test").unwrap(), "a.test");
    for bad in [
        "https://a.test@other.test",
        "https:///bad",
        "nexora://settings",
        "https://bad\\host",
    ] {
        assert!(site_key(bad).is_none());
    }
}

impl HostWindow {

    pub(super) unsafe fn route_site(hwnd:HWND,ptr: *mut WindowContext, url: &str) -> bool {
        if crate::app::application::site_mode().is_some(){return false}
        let private=(*ptr).tab_manager.borrow().get_active_tab().is_none_or(|t|t.is_private);
        let Some(mode)=(*ptr).suggested(url,private) else{return false};
        Self::handoff(hwnd,ptr,url,mode,true)
    }
    unsafe fn handoff(hwnd:HWND,ptr:*mut WindowContext,url:&str,mode:Mode,stay:bool)->bool{
        if !eligible((*ptr).streaming_engine_mode,mode,(*ptr).tab_manager.borrow().get_active_tab().is_none_or(|t|t.is_private),url){return false}
        let heading=format!("{} · Separate profile. Only the URL is sent. Cookies and forms stay here.",site_key(url).unwrap().chars().take(64).collect::<String>());
        let answer=Self::choose(hwnd,&heading,&[format!("Open in {}",mode.display_name()),if stay{"Open here instead"}else{"Keep current page"}.into(),"Cancel".into()]);
        if answer!=1{return answer!=2}
        let arg=match mode{Mode::Standard=>"--site-standard",Mode::Ultralight=>"--site-ultralight",Mode::Servo=>"--site-servo"};
        if std::env::current_exe().and_then(|exe|std::process::Command::new(exe).arg(arg).arg(url).spawn()).is_err(){
            Self::choose(hwnd,"Could not start that engine. Original tab kept.",&[]);
        }
        true
    }

    pub(super) unsafe fn engines(hwnd: HWND, ptr: *mut WindowContext) {
        let Some(url) = (*ptr)
            .tab_manager
            .borrow()
            .get_active_tab()
            .filter(|t| !t.is_private)
            .map(|t| t.url.clone())
        else {
            return;
        };
        let Some(key) = site_key(&url) else {
            Self::choose(hwnd, "Open a website to set its engine", &[]);
            return;
        };
        if crate::app::application::site_mode().is_some() {
            Self::choose(hwnd, "Manage engine choices in the main window", &[]);
            return;
        }
        let mut modes = vec![None, Some(Mode::Ultralight), Some(Mode::Servo)];
        if (*ptr).streaming_engine_mode != Mode::Ultralight {
            modes.insert(1, Some(Mode::Standard));
        }
        let current = (*ptr).site_modes.get(&key).copied();
        let items = modes
            .iter()
            .map(|m| {
                format!(
                    "{}{}",
                    if *m == current { "✓ " } else { "" },
                    m.map(|v| v.display_name()).unwrap_or("Use browser default")
                )
            })
            .collect::<Vec<_>>();
        let n = Self::choose(hwnd, &format!("Website engine · {key}"), &items);
        let Some(choice) = modes.get(n.wrapping_sub(1)) else {
            return;
        };
        if let Ok(paths) = crate::app::application::ApplicationPaths::resolve() {
            let mut cfg = crate::app::config::NexoraConfig::load_or_default(&paths.app_data_dir);
            if let Some(mode) = choice {
                cfg.site_modes.insert(key, *mode);
            } else {
                cfg.site_modes.remove(&key);
            }
            if cfg.save(&paths.app_data_dir).is_ok() {
                (*ptr).site_modes = cfg.site_modes;
                Self::route_site(hwnd,ptr, &url);
            }
        }
    }
}

impl HostWindow {
    pub(super) unsafe fn permission_center(hwnd: HWND, ptr: *mut WindowContext) {
        use crate::privacy::{
            PermissionKind as Kind, PermissionState as State, PermissionsManager as Manager,
        };
        if !matches!((*ptr).webview.as_deref(), Some(BrowserEngine::WebView2(_))) {
            Self::choose(hwnd, "Site rules require Standard (WebView2)", &[]);
            return;
        }
        let Ok(db) = crate::storage::db::shared_db() else {
            return;
        };
        let mgr = Manager::new(db);
        let current = (*ptr)
            .tab_manager
            .borrow()
            .get_active_tab()
            .filter(|t| !t.is_private && site_key(&t.url).is_some())
            .map(|t| Manager::normalize_origin(&t.url));
        let mut origins = mgr
            .get_all_permissions()
            .unwrap_or_default()
            .into_iter()
            .map(|p| p.origin)
            .filter(|s| site_key(s).is_some())
            .collect::<Vec<_>>();
        origins.sort();
        origins.dedup();
        if let Some(origin) = current {
            origins.retain(|s| s != &origin);
            origins.insert(0, origin);
        }
        let heading = if origins.is_empty() {
            "No saved rules · Open a public website"
        } else {
            "Website permissions"
        };
        let index = Self::choose(hwnd, heading, &origins);
        let Some(origin) = origins.get(index.wrapping_sub(1)) else {
            return;
        };
        let kinds = [
            Kind::Camera,
            Kind::Microphone,
            Kind::Geolocation,
            Kind::Notifications,
            Kind::Autoplay,
            Kind::ClipboardRead,
        ];
        loop {
            let mut rows = kinds
                .iter()
                .map(|&kind| {
                    format!(
                        "{}\t{}",
                        kind.as_str(),
                        mgr.get_permission(origin, kind)
                            .map(|s| s.as_str())
                            .unwrap_or("Unavailable")
                    )
                })
                .collect::<Vec<_>>();
            rows.push("Reset site permissions".into());
            let n = Self::choose(hwnd, origin, &rows);
            let outcome = if n == rows.len() {
                mgr.clear_all_for_origin(origin)
            } else if let Some(&kind) = kinds.get(n.wrapping_sub(1)) {
                match Self::choose(
                    hwnd,
                    &format!("{} · {}", origin, kind.as_str()),
                    &["Block", "Ask", "Allow", "Reset to default"].map(String::from),
                ) {
                    1 => mgr.set_permission(origin, kind, State::Block),
                    2 => mgr.set_permission(origin, kind, State::Prompt),
                    3 => mgr.set_permission(origin, kind, State::Allow),
                    4 => mgr.clear_permission(origin, kind),
                    _ => continue,
                }
            } else {
                return;
            };
            if outcome.is_err() {
                Self::choose(hwnd, "Unable to save permission", &[]);
                return;
            }
        }
    }
}

fn collection_path(name: &str) -> Option<std::path::PathBuf> {
    crate::app::application::ApplicationPaths::resolve()
        .ok()
        .map(|p| p.data_dir.join(name))
}

fn read_collection(name: &str) -> Vec<Vec<String>> {
    let mut sets: Vec<Vec<String>> = collection_path(name)
        .and_then(|p| std::fs::read(p).ok())
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    for set in &mut sets {
        set.retain(|s| crate::app::application::valid_launch_url(s));
    }
    sets
}

fn save_collection(name: &str, sets: &[Vec<String>]) -> bool {
    let Some(path) = collection_path(name) else {
        return false;
    };
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, serde_json::to_vec(sets).unwrap())
        .and_then(|_| std::fs::rename(tmp, path))
        .is_ok()
}

const WINDOWS: &str = "recent-windows.json";
pub(crate) fn consume_restored(tabs: &[crate::tabs::Tab]) {
    let urls: Vec<_> = tabs.iter().filter(|t|!t.is_private && crate::app::application::valid_launch_url(&t.url))
        .map(|t|t.url.clone()).collect();
    if urls.is_empty(){return;}
    let mut windows=read_collection(WINDOWS);
    let count=windows.len();
    windows.retain(|w|w!=&urls);
    if windows.len()!=count {save_collection(WINDOWS,&windows);}
}

pub(super) fn remember_window(tabs: &[crate::tabs::Tab]) {
    let urls: Vec<_> = tabs
        .iter()
        .filter(|t| !t.is_private && crate::app::application::valid_launch_url(&t.url))
        .map(|t| t.url.clone())
        .collect();
    if urls.is_empty() {
        return;
    }
    let mut sets = read_collection(WINDOWS);
    sets.retain(|v| v != &urls);
    sets.insert(0, urls);
    sets.truncate(5);
    save_collection(WINDOWS, &sets);
}

impl HostWindow {
    pub(crate) unsafe fn tool_shortcut(key: u32) -> Option<usize> {
        shortcut(
            key,
            GetKeyState(VK_CONTROL.0 as i32) < 0,
            GetKeyState(VK_SHIFT.0 as i32) < 0,
            GetKeyState(VK_MENU.0 as i32) < 0,
        )
    }

    unsafe fn restore_set(hwnd: HWND, ptr: *mut WindowContext, urls: &[String]) {
        let first = (*ptr).tab_manager.borrow_mut().append_dormant(urls);
        if let Some(id) = first {
            Self::select_tab(hwnd, ptr, id);
        }
    }

    pub(super) unsafe fn recent(hwnd: HWND, ptr: *mut WindowContext) {
        Self::reopen(hwnd, ptr, false)
    }

    pub(super) unsafe fn reopen(hwnd: HWND, ptr: *mut WindowContext, shortcut: bool) {
        let mut windows = read_collection(WINDOWS);
        let closed = (*ptr).tab_manager.borrow().recent.clone();
        let mut rows = closed.iter().map(|s| menu_text(s)).collect::<Vec<_>>();
        for set in &windows {
            rows.push(format!(
                "Window · {} tabs · {}",
                set.len(),
                set.first().map(|s| menu_text(s)).unwrap_or_default()
            ));
        }
        let index = if shortcut {
            0
        } else {
            rows.push("Clear recently closed".into());
            let cmd = Self::choose(hwnd, "Recently closed", &rows);
            if cmd == 0 {
                return;
            }
            if cmd == rows.len() {
                (*ptr).tab_manager.borrow_mut().recent.clear();
                save_collection(WINDOWS, &[]);
                return;
            }
            cmd - 1
        };
        if let Some(url) = closed.get(index) {
            (*ptr).tab_manager.borrow_mut().recent.remove(index);
            Self::restore_set(hwnd, ptr, std::slice::from_ref(url));
        } else if let Some(set) = windows.get(index - closed.len()) {
            Self::restore_set(hwnd, ptr, set);
            windows.remove(index - closed.len());
            save_collection(WINDOWS, &windows);
        }
    }
}

pub(crate) unsafe fn clear_recent(hwnd: HWND) {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut WindowContext;
    if !ptr.is_null() {
        (*ptr).tab_manager.borrow_mut().recent.clear();
    }
    save_collection(WINDOWS, &[]);
}

const GROUPS: [&str; 6] = ["Work", "Personal", "Study", "Projects", "Reading", "Media"];
const WORKSPACES: &str = "workspaces.json";

fn workspace_urls(tabs: &[crate::tabs::Tab], group: Option<&str>) -> Vec<String> {
    tabs.iter()
        .filter(|t| {
            !t.is_private
                && group.is_none_or(|g| t.group == Some(g))
                && crate::app::application::valid_launch_url(&t.url)
        })
        .map(|t| t.url.clone())
        .collect()
}

#[test]
fn saved_groups_skip_private_and_internal_tabs() {
    let mut tabs = crate::tabs::TabManager::new();
    let id = tabs.create_tab("https://example.org", None);
    tabs.get_tab_mut(id).unwrap().group = Some("Work");
    tabs.create_tab("https://other.test", None);
    tabs.create_tab("nexora://home", None);
    tabs.create_private_tab("https://private.test", None);
    assert_eq!(
        workspace_urls(tabs.tabs(), Some("Work")),
        vec!["https://example.org"]
    );
    assert_eq!(workspace_urls(tabs.tabs(), None).len(), 2);
}

impl HostWindow {
    pub(super) unsafe fn workspaces(hwnd: HWND, ptr: *mut WindowContext) {
        let mut slots = read_collection(WORKSPACES);
        slots.resize_with(GROUPS.len(), Vec::new);
        let mut items = vec!["Assign active tab".into(), "Ungroup active tab".into()];
        for (i, name) in GROUPS.iter().enumerate() {
            let count = (*ptr)
                .tab_manager
                .borrow()
                .tabs()
                .iter()
                .filter(|t| !t.is_private && t.group == Some(*name))
                .count();
            items.push(format!("{name}\t{count} live · {} saved", slots[i].len()));
        }
        let cmd = Self::choose(hwnd, "Groups and workspaces", &items);
        if cmd == 1 || cmd == 2 {
            let group = if cmd == 2 {
                None
            } else {
                let n = Self::choose(hwnd, "Assign tab", &GROUPS.map(String::from));
                let Some(&name) = GROUPS.get(n.wrapping_sub(1)) else {
                    return;
                };
                Some(name)
            };
            if let Some(t) = (*ptr)
                .tab_manager
                .borrow_mut()
                .get_active_tab_mut()
                .filter(|t| !t.is_private)
            {
                t.group = group;
            }
            let _ = InvalidateRect(hwnd, None, false);
            return;
        }
        let index = cmd.wrapping_sub(3);
        let Some(&name) = GROUPS.get(index) else {
            return;
        };
        let mut actions = vec![
            "Save this group".into(),
            "Save all public tabs".into(),
            "Open saved workspace".into(),
            "Delete saved workspace".into(),
        ];
        let mut ids = Vec::new();
        for t in (*ptr)
            .tab_manager
            .borrow()
            .tabs()
            .iter()
            .filter(|t| !t.is_private && t.group == Some(name))
        {
            ids.push(t.id);
            actions.push(format!("Switch to {}", menu_text(&t.title)));
        }
        let action = Self::choose(hwnd, name, &actions);
        match action {
            1 | 2 | 4 => {
                let urls = if action == 4 {
                    Vec::new()
                } else {
                    let list = workspace_urls(
                        (*ptr).tab_manager.borrow().tabs(),
                        (action == 1).then_some(name),
                    );
                    if list.is_empty() {
                        Self::choose(hwnd, "No public website tabs to save", &[]);
                        return;
                    }
                    list
                };
                if !slots[index].is_empty()
                    && Self::choose(
                        hwnd,
                        name,
                        &[
                            "Cancel".into(),
                            if action == 4 {
                                "Delete snapshot".into()
                            } else {
                                "Replace snapshot".into()
                            },
                        ],
                    ) != 2
                {
                    return;
                }
                slots[index] = urls;
                if !save_collection(WORKSPACES, &slots) {
                    Self::choose(hwnd, "Unable to save changes", &[]);
                }
            }
            3 => {
                let mut tabs = (*ptr).tab_manager.borrow_mut();
                let start = tabs.tab_count();
                let first = tabs.append_dormant(&slots[index]);
                for t in &mut tabs.tabs_mut()[start..] {
                    t.group = Some(name);
                }
                drop(tabs);
                if let Some(id) = first {
                    Self::select_tab(hwnd, ptr, id);
                } else {
                    Self::choose(hwnd, "This workspace is empty", &[]);
                }
            }
            _ => {
                if let Some(&id) = ids.get(action.wrapping_sub(5)) {
                    Self::select_tab(hwnd, ptr, id);
                }
            }
        }
    }
}

#[test]
fn browser_shortcuts_respect_modifiers() {
    assert_eq!(shortcut(b'T' as u32, true, true, false), Some(1));
    assert_eq!(shortcut(b'T' as u32, true, false, false), None);
    assert_eq!(shortcut(b'L' as u32, true, false, false), Some(2));
    assert_eq!(shortcut(0x1b, false, true, false), Some(3));
    assert_eq!(shortcut(b'M' as u32, true, true, false), Some(4));
    assert_eq!(shortcut(b'M' as u32, true, true, true), None);
}

fn shortcut(key: u32, ctrl: bool, shift: bool, alt: bool) -> Option<usize> {
    if alt {
        return None;
    }
    match (key, ctrl, shift) {
        (0x54, true, true) => Some(1),
        (0x4c, true, false) | (0x75, false, false) => Some(2),
        (0x1b, false, true) => Some(3),
        (0x4d, true, true) => Some(4),
        _ => None,
    }
}

#[test]
fn restore_consumes_matching_window_only() {
    let tabs = [crate::tabs::Tab::new(1,"https://a.test/",None)];
    let other=vec!["https://other.test/".to_string()];
    assert!(save_collection(WINDOWS,&[vec![tabs[0].url.clone()],other.clone()]));
    consume_restored(&tabs);
    assert_eq!(read_collection(WINDOWS),vec![other]);
    save_collection(WINDOWS,&[]);
}

pub(crate) fn filter_origin(url: &str) -> Option<String> {
    let u = url::Url::parse(url).ok()?;
    matches!(u.scheme(), "https" | "http").then(|| u.origin().ascii_serialization())
}

impl HostWindow {
    pub(super) unsafe fn site_panel(hwnd: HWND, ptr: *mut WindowContext) {
        let Some((url, private, zoom, id)) = (*ptr)
            .tab_manager
            .borrow()
            .get_active_tab()
            .map(|t| (t.url.clone(), t.is_private, t.zoom_factor, t.id))
        else {
            return;
        };
        let Some(origin) = filter_origin(&url) else {
            Self::choose(hwnd, "Open a website for site controls", &[]);
            return;
        };
        let standard = matches!((*ptr).webview.as_deref(), Some(BrowserEngine::WebView2(_)));
        let excluded = (*ptr).filter_exceptions.contains(&origin);
        let mut rows = vec![
            format!("Zoom in · {:.0}%", zoom * 100.),
            "Zoom out".into(),
            "Reset zoom".into(),
            "Stored data · Show storage estimate".into(),
        ];
        if !private {
            rows.push("Compatibility · Choose engine".into());
            if standard {
                rows.push("Permissions".into());
                rows.push(
                    if excluded {
                        "Restore filtering"
                    } else {
                        "Disable filtering for this origin"
                    }
                    .into(),
                );
            } else {
                rows.push("Permissions and filtering require Standard".into())
            }
        } else {
            rows.push("Private · Site changes are not saved".into())
        }
        let check = rows.len() + 1;
        let (issue, count) = (*ptr)
            .tab_manager
            .borrow()
            .get_tab(id)
            .map(|t| (t.page_issue, t.blocked_count))
            .unwrap_or_default();
        rows.push("Check DNS for this host".into());
        rows.push("Reload / recover tab".into());
        if standard {
            rows.push(format!("Blocked in this tab · {count}"));
        }
        let fallback=rows.len()+1;
        let mut options=vec![];
        if !private{
           options=[Mode::Standard,Mode::Ultralight,Mode::Servo].into_iter().filter(|&mode|eligible((*ptr).streaming_engine_mode,mode,false,&url)).collect();
           for m in &options{
             let preferred=(*ptr).suggested(&url,private)==Some(*m);
             rows.push(format!("{} in {}{}",if issue.is_some(){"Retry address"}else{"Reopen address"},m.display_name(),if preferred{" · remembered"}else{""}));
           }
        }
        let heading=format!("{} · {}",(*ptr).engine_label(id),issue.unwrap_or(&origin));
        let choice=Self::choose(hwnd,&heading,&rows);
        if !(*ptr)
            .tab_manager
            .borrow()
            .get_active_tab()
            .is_some_and(|t| t.id == id && t.url == url)
        {
            return;
        }
        if let Some(&mode)=options.get(choice.wrapping_sub(fallback)){
            Self::handoff(hwnd,ptr,&url,mode,false);
            return
        }
        if choice == check {
            if let Ok(u) = url::Url::parse(&url) {
                if let Some(host) = u.host_str().map(str::to_owned) {
                    std::thread::spawn(move || {
                        use std::net::ToSocketAddrs;
                        use windows::Win32::UI::WindowsAndMessaging::*;
                        let result = if (host.as_str(), 443)
                            .to_socket_addrs()
                            .is_ok_and(|mut a| a.next().is_some())
                        {
                            "The host resolves. This does not confirm connectivity or certificate trust."
                        } else {
                            "Name lookup failed. Check spelling, the network and DNS settings."
                        };
                        MessageBoxW(
                            HWND::default(),
                            &windows::core::HSTRING::from(result),
                            &windows::core::HSTRING::from(format!("DNS · {host}")),
                            MB_OK,
                        );
                    });
                }
            }
            return;
        }
        if choice == check + 1 {
            if let Some(e) = &(*ptr).webview {
                let _ = e.reload_tab(id);
            }
            return;
        }
        if standard && choice == check + 2 {
            Self::choose(
                hwnd,
                "Ad or tracker rules matched. Use site filtering controls to troubleshoot.",
                &[],
            );
            return;
        }
        match choice {
            1 | 2 => Self::apply_zoom_step(hwnd, ptr, choice == 1),
            3 => Self::reset_zoom(hwnd, ptr),
            4 => {
                if let Some(engine) = &(*ptr).webview {
                    let _=engine.execute_script("void(async()=>{try{const s=await navigator.storage.estimate();alert(location.origin+' uses approximately '+Math.ceil(s.usage/1024)+' KiB of site storage.')}catch(e){alert('Site storage estimates are unavailable.')}})()");
                }
            }
            5 if !private => Self::engines(hwnd, ptr),
            6 if !private && standard => Self::show_permissions_menu(hwnd, ptr),
            7 if !private && standard => {
                if let Ok(paths) = crate::app::application::ApplicationPaths::resolve() {
                    let mut cfg =
                        crate::app::config::NexoraConfig::load_or_default(&paths.app_data_dir);
                    if excluded {
                        cfg.filter_exceptions.remove(&origin);
                    } else {
                        cfg.filter_exceptions.insert(origin);
                    }
                    if cfg.save(&paths.app_data_dir).is_ok() {
                        (*ptr).filter_exceptions = cfg.filter_exceptions;
                        Self::choose(hwnd, "Reload to apply filtering changes", &[]);
                    } else {
                        Self::choose(hwnd, "Unable to save site exception", &[]);
                    }
                }
            }
            _ => {}
        }
    }
}
#[test]
fn exact_filter_origin() {
    assert_eq!(
        filter_origin("https://Example.org:443/p").as_deref(),
        Some("https://example.org")
    );
    assert_ne!(
        filter_origin("https://example.org:444"),
        filter_origin("https://example.org")
    );
    assert!(filter_origin("file:///x").is_none())
}
fn eligible(current: Mode, target: Mode, private: bool, url: &str) -> bool {
    !private
        && current != target
        && !(current == Mode::Ultralight && target == Mode::Standard)
        && crate::app::application::valid_launch_url(url)
        && site_key(url).is_some()
        && url::Url::parse(url).is_ok_and(|u| u.username().is_empty() && u.password().is_none())
}
fn brief(mode: Mode) -> &'static str {
    match mode {
        Mode::Standard => "WebView2",
        Mode::Ultralight => "Ultralight",
        Mode::Servo => "Servo",
    }
}
impl WindowContext {
    fn suggested(&self, url: &str, private: bool) -> Option<Mode> {
        if private || self.site_modes.is_empty() {
            return None;
        }
        let m = *self.site_modes.get(&site_key(url)?)?;
        eligible(self.streaming_engine_mode, m, private, url).then_some(m)
    }
    pub(super) fn engine_label(&self, id: usize) -> &'static str {
        if matches!(self.webview.as_deref(),Some(BrowserEngine::Ultralight(e)) if e.is_media_tab(id))
        {
            "Servo"
        } else {
            brief(self.streaming_engine_mode)
        }
    }
    pub(super) fn tab_badge(&self, t: &crate::tabs::Tab) -> String {
        let now = self.engine_label(t.id);
        if t.page_issue.is_some() && !t.is_private {
            return format!("{now} · Retry via site panel");
        }
        if let Some(next) = self.suggested(&t.url, t.is_private) {
            if brief(next) != now {
                return format!("{now} → {}", brief(next));
            }
        }
        now.into()
    }
}
#[test]
fn safe_handoff() {
    for (a, b) in [
        (Mode::Standard, Mode::Servo),
        (Mode::Ultralight, Mode::Servo),
        (Mode::Servo, Mode::Standard),
    ] {
        assert!(eligible(a, b, false, "https://a.test/a?q=1#x"));
        for u in [
            "file:///x",
            "javascript:test",
            "https://name@a.test",
            "https://host:bad/",
        ] {
            assert!(!eligible(a, b, false, u))
        }
        assert!(!eligible(a, b, true, "https://a.test"));
    }
    assert!(!eligible(
        Mode::Ultralight,
        Mode::Standard,
        false,
        "https://a.test"
    ));
}
