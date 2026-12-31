//! Native tools shared by the three browser modes.
use super::*;

pub(crate) fn menu_text(title: &str) -> String {
    title
        .chars()
        .filter(|c| {
            !c.is_control() && !matches!(*c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
        .take(52)
        .collect::<String>()
}

#[test]
fn menu_labels_cannot_insert_shortcuts() {
    assert_eq!(menu_text("A&B\tCtrl+T\n"), "A&BCtrl+T");
}

#[path="task_window.rs"]
pub(crate) mod task_window;
impl HostWindow {
    // Return a one-based selection. No model borrow crosses the nested message loop.
    pub(crate) unsafe fn choose(hwnd: HWND, heading: &str, items: &[String]) -> usize {
        Self::picker(hwnd,heading,items,"\u{e946}",&[],&[])
    }

    pub(super) unsafe fn picker(hwnd: HWND, heading:&str,items:&[String],icon:&'static str,icons:&[&'static str],groups:&[usize])->usize{
        use surface::Row;
        let mut rows=vec![Row::new(0,icon,heading)];
        for (i,item) in items.iter().enumerate(){
            let selected=if heading=="Performance profile" || heading.starts_with("Website engine · "){item.strip_prefix("✓ ")}else{None};
            let glyph=icons.get(i).copied().unwrap_or(icon);
            let mut row=Row::new(i+1,glyph,selected.unwrap_or(item));
            row.checked=selected.is_some();
            row.line=i==0||groups.contains(&i);
            rows.push(row);
        }
        let mut pt=POINT::default();
        let _=windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut pt);
        surface::popup(hwnd,pt,rows,362,true)
    }

    pub(super) unsafe fn tasks(hwnd: HWND, _ptr: *mut WindowContext) {
        if task_window::open(hwnd).is_err(){Self::choose(hwnd,"Could not open task manager",&[]);}
    }

    pub(super) unsafe fn mute_id(hwnd: HWND, ptr: *mut WindowContext, id: usize) {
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
                        "Waking suspended/lazy tab #{}", id
                    );
                }

                // Queue the bookmark lookup after the visible controller swap.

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
                Self::refresh_bookmark(hwnd,&url);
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
        let mut items = ["Balanced", "Performance", "Battery Saver", "Streaming"]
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
        items.push(format!("Resource limits\t{}",(*ptr).budget_reason));
        let index = HostWindow::picker(hwnd, "Performance profile", &items, "\u{e945}", &["\u{e9d9}","\u{e945}","\u{e83f}","\u{e768}"], &[]);
        if index==5 { Self::resource_limits(hwnd,ptr); return; }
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

impl HostWindow {
    pub(crate) unsafe fn focus_audio(ptr: *mut WindowContext, source: usize) {
        if ptr.is_null() || !(*ptr).audio_focus || (*ptr).private_window {
            return;
        }
        let Some(engine) = (*ptr).webview.clone() else {
            return;
        };
        let others: Vec<_> = {
            let Ok(tabs) = (*ptr).tab_manager.try_borrow() else {
                return;
            };
            if !tabs.get_active_tab().is_some_and(|t| {
                t.id == source
                    && !t.is_private
                    && !t.is_muted
                    && (t.is_playing_audio || t.media_active)
            }) {
                return;
            }
            tabs.tabs()
                .iter()
                .filter(|t| {
                    t.id != source
                        && !t.is_private
                        && !t.is_suspended()
                        && !t.is_muted
                        && (t.is_playing_audio || t.media_active)
                        && !t.has_active_pip
                })
                .map(|t| t.id)
                .collect()
        };
        if others.is_empty() {
            return;
        }
        let script = format!("({CONTROL})('pause');");
        for id in others {
            let _ = engine.execute_script_tab(id, &script);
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
        items.push(format!("Audio focus (pause other tabs)\t{}",if (*ptr).audio_focus {"On"}else{"Off"}));
        let focus=items.len();
        let profile=items.len()+1;
        items.push(format!("Performance profile · {:?} (Streaming available)",(*ptr).profile));
        let choice = HostWindow::picker(hwnd, "Media center · Regular tabs", &items, "\u{e768}", &["\u{e769}"], &[1, profile-1]);
        if choice==focus {
            (*ptr).audio_focus=!(*ptr).audio_focus;
            let id=(*ptr).tab_manager.borrow().get_active_tab().map(|t|t.id);
            if let Some(id)=id {Self::focus_audio(ptr,id)}
            return;
        }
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
                "Player controls and automatic PiP",
                "Mute other tabs", "Pause other players", "Float playback",
            ]
            .map(String::from);
            match HostWindow::picker(hwnd, title, &actions, "\u{e768}", &["\u{e768}","\u{e769}","\u{e892}","\u{e893}","\u{e767}","\u{e8a5}","\u{e713}"], &[4]) {
                1 => send(*id, "play"),
                2 => send(*id, "pause"),
                3 => send(*id, "back"),
                4 => send(*id, "forward"),
                5 => Self::mute_id(hwnd, ptr, *id),
                6 => Self::select_tab(hwnd, ptr, *id),
                8|9|10 if GetWindowLongPtrW(hwnd,GWLP_USERDATA)!=ptr as isize => return,
                8=>{for (other,_,_,muted) in &players {if other!=id&& !muted{Self::mute_id(hwnd,ptr,*other);}}}
                9=>{for (other,..) in &players{if other!=id{send(*other,"pause");}}}
                10=>{Self::select_tab(hwnd,ptr,*id);Self::picture(hwnd,ptr);}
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

pub(super) fn site_key(url: &str) -> Option<String> {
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
    pub(super) unsafe fn handoff(hwnd:HWND,ptr:*mut WindowContext,url:&str,mode:Mode,stay:bool)->bool{
        if crate::app::application::container().is_some(){Self::choose(hwnd,"Engine handoff is disabled inside a container",&[]);return false}
        if !eligible((*ptr).streaming_engine_mode,mode,(*ptr).tab_manager.borrow().get_active_tab().is_none_or(|t|t.is_private),url){return false}
        let heading=format!("{} · Separate profile. Only the URL is sent. Cookies and forms stay here.",site_key(url).unwrap().chars().take(64).collect::<String>());
        let answer=HostWindow::picker(hwnd,&heading,&[format!("Open in {}",mode.display_name()),if stay{"Open here instead"}else{"Keep current page"}.into(),"Cancel".into()], "\u{e774}", &["\u{e8a7}","\u{e8a5}","\u{e711}"], &[]);
        if answer!=1{return answer!=2}
        if !super::automation::launch(url,mode){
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
        let n = HostWindow::picker(hwnd, &format!("Website engine · {key}"), &items, "\u{e774}", &["\u{e713}"], &[]);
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
        let permissions=mgr.get_all_permissions().unwrap_or_default();
        let mut origins=permissions.iter().map(|p|p.origin.clone())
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
        let labels=origins.iter().map(|o|{
            let count=|state|permissions.iter().filter(|p|p.origin==*o&&p.state==state).count();
            format!("{o}\t{} allowed · {} blocked",count(State::Allow),count(State::Block))
        }).collect::<Vec<_>>();
        let index = HostWindow::picker(hwnd, heading, &labels, "\u{e774}", &[], &[]);
        if GetWindowLongPtrW(hwnd,GWLP_USERDATA)!=ptr as isize{return}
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
            rows.push("Revoke saved grants".into());
            rows.push("Reset site permissions".into());
            let n = HostWindow::picker(hwnd, origin, &rows, "\u{e73d}", &["\u{e722}","\u{e720}","\u{e707}","\u{e7ed}","\u{e768}","\u{e77f}","\u{e777}"], &[6]);
            let outcome = if n == rows.len() {
                mgr.clear_all_for_origin(origin)
            } else if n+1==rows.len(){
                mgr.get_all_permissions().and_then(|rules|rules.into_iter().filter(|p|p.origin==*origin&&p.state==State::Allow).try_for_each(|p|mgr.clear_permission(origin,p.kind)))
            } else if let Some(&kind) = kinds.get(n.wrapping_sub(1)) {
                match HostWindow::picker(
                    hwnd,
                    &format!("{} · {}", origin, kind.as_str()),
                    &["Block", "Ask", "Allow", "Reset to default"].map(String::from), "\u{e73d}", &["\u{e733}","\u{e897}","\u{e73e}","\u{e777}"], &[3]) {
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
        if (0x31..=0x39).contains(&key) && GetKeyState(VK_CONTROL.0 as i32)<0 && GetKeyState(VK_SHIFT.0 as i32)<0 && GetKeyState(VK_MENU.0 as i32)>=0 {
            let h=private_window::target(windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow())?;
            let ctx=(GetWindowLongPtrW(h,GWLP_USERDATA) as *const WindowContext).as_ref()?;
            let cmd=ctx.bindings.actions[(key-0x31) as usize];
            return (cmd>0 && cmd<=15).then_some(cmd);
        }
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
        if (*ptr).tab_manager.borrow().get_active_tab().is_some_and(|t|t.is_private){return}
        let windows = read_collection(WINDOWS);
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
            let cmd = HostWindow::picker(hwnd, "Recently closed", &rows, "\u{e81c}", &[], &[rows.len()-1]);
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
            let mut tm=(*ptr).tab_manager.borrow_mut();
            if tm.recent.get(index)!=Some(url){return}
            tm.recent.remove(index);drop(tm);
            Self::restore_set(hwnd, ptr, std::slice::from_ref(url));
        } else if let Some(set) = windows.get(index - closed.len()) {
            if !shortcut{
                let mut entries=vec![format!("Restore all {} tabs",set.len())];
                entries.extend(set.iter().map(|s|menu_text(s)));
                if HostWindow::picker(hwnd,"Window preview · choose Restore all to reopen",&entries, "\u{e8a5}", &["\u{e777}"], &[1])!=1{return}
            }
            let mut latest=read_collection(WINDOWS);
            let Some(i)=latest.iter().position(|row|row==set)else{return};
            let pages=latest.remove(i);
            if save_collection(WINDOWS,&latest){Self::restore_set(hwnd,ptr,&pages);}
            else{Self::choose(hwnd,"Could not update recently closed windows",&[]);}
        }
    }
}

pub(crate) unsafe fn clear_recent(hwnd: HWND) {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut WindowContext;
    if !ptr.is_null() {
        (*ptr).tab_manager.borrow_mut().recent.clear();
    }
    save_collection(WINDOWS, &[]);
    workspace::clear_timeline();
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

#[path="palette.rs"]
pub(crate) mod palette;
#[path="workspace.rs"]
pub(crate) mod workspace;
impl HostWindow {
    pub(super) unsafe fn workspaces(hwnd: HWND, ptr: *mut WindowContext) { workspace::menu(hwnd,ptr); }
}

#[test]
fn browser_shortcuts_respect_modifiers() {
    assert_eq!(shortcut(b'T' as u32, true, true, false), Some(1));
    assert_eq!(shortcut(b'T' as u32,true,false,false),Some(7));
    assert_eq!(shortcut(b'N' as u32,true,true,false),Some(6));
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
        (0x50, true, true) => Some(16),
        (0x4b, true, false) => Some(5),
        (0x4e,true,true)=>Some(6),
        (0x54,true,false)=>Some(7),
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
        rows.push("Website performance".into());
        let inspector=rows.len();
        let heading=format!("{} · {}",(*ptr).engine_label(id),issue.unwrap_or(&origin));
        let choice=HostWindow::picker(hwnd,&heading,&rows, "\u{e774}", &["\u{e8a3}","\u{e71f}","\u{e777}","\u{e7f1}","\u{e774}","\u{e73d}","\u{e72e}"], &[3]);
        if !(*ptr)
            .tab_manager
            .borrow()
            .get_active_tab()
            .is_some_and(|t| t.id == id && t.url == url)
        {
            return;
        }
        if choice==inspector {
            Self::inspect_page(hwnd, ptr, id, &url);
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
pub(super) fn eligible(current: Mode, target: Mode, private: bool, url: &str) -> bool {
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

impl HostWindow {
    unsafe fn inspect_page(hwnd: HWND, ptr: *mut WindowContext, id: usize, url: &str) {
        use surface::Row;
        let mut rows = vec![Row::new(0, "\u{e9d9}", "Website performance")];
        {
            let tabs = (*ptr).tab_manager.borrow();
            let Some(tab) = tabs.get_tab(id) else { return };
            rows.push(Row::new(0, "\u{e774}", (*ptr).engine_label(id)));
            if let Some(issue) = tab.page_issue {
                rows.push(Row::new(0, "\u{e7ba}", issue));
            }
            if let Some((ms, count, bytes)) = tab.page_metrics {
                rows.push(Row::new(0, "\u{e916}", &format!("Load · {ms} ms")));
                rows.push(Row::new(
                    0,
                    "\u{e896}",
                    &format!("{count} resources · {} KiB reported", bytes / 1024),
                ));
            } else {
                rows.push(Row::new(0, "\u{e916}", "Load metrics unavailable"));
            }
            if let Some((total, dropped, buffer)) = tab.playback {
                rows.push(Row::new(
                    0,
                    "\u{e768}",
                    &format!("Frames dropped · {dropped} of {total}"),
                ));
                rows.push(Row::new(0, "\u{e823}", &format!("Buffering · {buffer} ms")));
            }
            rows.push(Row::new(
                0,
                "\u{e73d}",
                &format!("Blocked requests · {}", tab.blocked_count),
            ));
        }
        rows.push(Row::new(1, "\u{e9d9}", "Open Task Manager").group());
        rows.push(Row::new(2, "\u{e72c}", "Rebuild this tab…"));
        let mut pt = POINT::default();
        let _ = windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut pt);
        match surface::popup(hwnd, pt, rows, 340, true) {
            1 => Self::tasks(hwnd, ptr),
            2 => {
                if Self::choose(hwnd,"Reopen the current address in a fresh view? Unsaved changes and playback will be lost.",&["Rebuild tab".into(),"Cancel".into()])!=1{return}
                if GetWindowLongPtrW(hwnd, GWLP_USERDATA) != ptr as isize {
                    return;
                }
                let Some(engine) = (*ptr).webview.clone() else {
                    return;
                };
                {
                    let mut tabs = (*ptr).tab_manager.borrow_mut();
                    if tabs.active_tab_id() != Some(id) {
                        return;
                    }
                    let Some(tab) = tabs.get_tab_mut(id).filter(|t| t.url == url) else {
                        return;
                    };
                    tab.pending_restore_scroll = Some(tab.scroll_position);
                    tab.page_issue = None;
                    tab.page_metrics = None;
                    tab.playback = None;
                    tab.preview_excerpt = None;
                }
                engine.close_tab_view(id);
                let (left, top, w, h) = (*ptr).current_webview_rect();
                Self::activate_tab(
                    hwnd,
                    &engine,
                    id,
                    RECT {
                        left,
                        top,
                        right: left + w,
                        bottom: top + h,
                    },
                );
                let _ = InvalidateRect(hwnd, None, false);
            }
            _ => {}
        }
    }
}

impl HostWindow {
    unsafe fn resource_limits(hwnd: HWND, ptr: *mut WindowContext) {
        let Ok(paths) = crate::app::application::ApplicationPaths::resolve() else {
            return;
        };
        loop {
            let mut limits = (*ptr).limits;
            let toggle = |x| if x { "On" } else { "Off" };
            let items = [
                format!("Gaming mode · this window\\t{}", toggle((*ptr).gaming)),
                format!(
                    "Auto gaming · fullscreen apps\\t{}",
                    toggle(limits.auto_game)
                ),
                format!("Save power on battery\\t{}", toggle(limits.on_battery)),
                format!(
                    "RAM target\\t{}",
                    if limits.mib == 0 {
                        "Off".into()
                    } else {
                        format!("{} MiB", limits.mib)
                    }
                ),
                format!(
                    "Warm tab limit\\t{}",
                    if limits.warm == 0 {
                        "Profile".into()
                    } else {
                        limits.warm.to_string()
                    }
                ),
                "Reset limits".into(),
            ];
            let choice = Self::picker(
                hwnd,
                "Resource limits",
                &items,
                "\u{e945}",
                &[
                    "\u{e7fc}", "\u{e740}", "\u{e83f}", "\u{e9d9}", "\u{e8a5}", "\u{e777}",
                ],
                &[3, 5],
            );
            if GetWindowLongPtrW(hwnd, GWLP_USERDATA) != ptr as isize {
                return;
            }
            match choice {
                1 => {
                    (*ptr).gaming = !(*ptr).gaming;
                    continue;
                }
                2 => limits.auto_game = !limits.auto_game,
                3 => limits.on_battery = !limits.on_battery,
                4 | 5 => {
                    let choices = if choice == 4 {
                        [0, 512, 1024, 2048, 4096, 8192]
                    } else {
                        [0, 1, 2, 4, 6, 8]
                    };
                    let labels = choices.map(|v| {
                        if v == 0 {
                            "Use profile".into()
                        } else if choice == 4 {
                            format!("{v} MiB")
                        } else {
                            format!("{v} tabs")
                        }
                    });
                    let index = Self::choose(
                        hwnd,
                        if choice == 4 {
                            "Soft RAM target"
                        } else {
                            "Maximum warm tabs"
                        },
                        &labels,
                    );
                    if GetWindowLongPtrW(hwnd, GWLP_USERDATA) != ptr as isize {
                        return;
                    }
                    let Some(&v) = choices.get(index.wrapping_sub(1)) else {
                        continue;
                    };
                    if choice == 4 {
                        limits.mib = v
                    } else {
                        limits.warm = v
                    }
                }
                6 => {
                    limits = Default::default();
                    (*ptr).gaming = false;
                }
                _ => return,
            }
            if !(*ptr).private_window {
                let mut cfg =
                    crate::app::config::NexoraConfig::load_or_default(&paths.app_data_dir);
                cfg.limits = limits;
                if cfg.save(&paths.app_data_dir).is_err() {
                    Self::choose(hwnd, "Could not save resource limits", &[]);
                    return;
                }
            }
            (*ptr).limits = limits;
        }
    }
}
