use super::*;
use crate::app::{application::ApplicationPaths, config::NexoraConfig};
use tools::filter_origin;

unsafe fn page(p: *mut WindowContext) -> Option<(usize, String)> {
    let tabs = (*p).tab_manager.try_borrow().ok()?;
    let t = tabs.get_active_tab()?;
    if t.is_private {
        return None;
    }
    Some((t.id, filter_origin(&t.url)?))
}
unsafe fn settings(h: HWND, change: impl FnOnce(&mut NexoraConfig)) -> bool {
    if let Ok(paths) = ApplicationPaths::resolve() {
        let mut cfg = NexoraConfig::load_or_default(&paths.app_data_dir);
        change(&mut cfg);
        if cfg.save(&paths.app_data_dir).is_ok() {
            return true;
        }
    }
    HostWindow::choose(h, "Could not save this change", &[]);
    false
}
impl HostWindow {
    pub(super) unsafe fn shields(h: HWND, p: *mut WindowContext) {
        if (*p).private_window {
            return;
        }
        let selected = page(p);
        let standard = matches!((*p).webview.as_deref(), Some(BrowserEngine::WebView2(_)));
        let enabled = (&(*p).adblock_engine).enabled;
        let mut rows = vec!["Site controls".to_string(), "Website permissions".into()];
        rows.push("Advanced filtering".into());
        rows.push("Cookie containers".into());
        rows.push("Secure DNS, HTTPS and grants".into());
        rows.push("Reader, translation and reading list".into());
        rows.push("Notes, highlights and screenshots".into());
        rows.push("Recommend an engine".into());
        rows.push("Website profiles".into());
        rows.push("Passwords and autofill".into());
        rows.push("Extensions".into());
        rows.push("Page add-ons".into());
        rows.push("Encrypted sync".into());
        rows.push("Engine automation".into());
        rows.push("Cookies for this page".into());
        rows.push("Privacy overview".into());
        rows.push("Update preferences".into());
        rows.push("Compatibility center".into());
        rows.push("Import bookmarks".into());
        rows.push("Website app".into());
        rows.push("Developer tools".into());
        rows.push("Local AI".into());
        let action = Self::picker(
            h,
            "Nexora Shields and tools",
            &rows,
            "\u{e83d}",
            &[
                "\u{e72e}", "\u{e774}", "\u{e71c}", "\u{e8b7}", "\u{e72e}", "\u{e736}", "\u{e70b}",
                "\u{e945}", "\u{e77b}",
            ],
            &[2, 5, 7],
        );
        if GetWindowLongPtrW(h,GWLP_USERDATA)!=p as isize||page(p) != selected {
            return;
        }
        match action {
            19=>return migration::import(h,p),
            20=>return webapp::install(h,p),
            22=>return local_ai::menu(h,p,None),
            21=>{
                let Some((id,origin))=selected else{return};
                let n=Self::choose(h,"Developer tools",&["Network timings".into(),"Open Standard DevTools".into()]);
                if GetWindowLongPtrW(h,GWLP_USERDATA)!=p as isize||page(p)!=Some((id,origin)){return}
                if let Some(e)=(*p).webview.clone(){
                    if n==1{let _=e.execute_script_tab(id,include_str!("network.js"));}
                    if n==2&&!matches!(e.as_ref(),BrowserEngine::WebView2(w) if w.devtools(id)){Self::choose(h,"DevTools unavailable for this page",&[]);}
                }
                return
            }
            18=>{
                let cases=(*p).tab_manager.borrow().tabs().iter().filter(|t|!t.is_private).filter_map(|t|{
                    let host=filter_origin(&t.url)?;
                    let status=t.page_issue.unwrap_or(if t.is_loading{"Loading"}else{"No error reported"});
                    let quality=t.playback.map(|(all,bad,_)|format!(" · {bad}/{all} dropped")).unwrap_or_default();
                    let timing=t.page_metrics.map(|(ms,_,_)|format!(" · {ms} ms")).unwrap_or_default();
                    Some((t.id,format!("{} · {} · {status} · {} blocked{quality}{timing}",tools::menu_text(&host),(*p).engine_label(t.id),t.blocked_count)))
                }).collect::<Vec<_>>();
                let rows=cases.iter().map(|(_,name)|name.clone()).collect::<Vec<_>>();
                let n=Self::choose(h,"Compatibility · Select a page to troubleshoot",&rows);
                if GetWindowLongPtrW(h,GWLP_USERDATA)!=p as isize{return}
                if let Some((id,_))=cases.get(n.wrapping_sub(1)){
                    Self::select_tab(h,p,*id);
                    if (*p).tab_manager.borrow().active_tab_id()==Some(*id){Self::site_panel(h,p);}
                }
                return
            }
            17=>{
              let Ok(path)=ApplicationPaths::resolve()else{return};
              let c=NexoraConfig::load_or_default(&path.app_data_dir);
              let n=Self::choose(h,"Updates · Applies after restart",&[format!("Channel · {}",if c.beta_updates{"Beta"}else{"Stable"}),format!("Automatic downloads · {}",if c.manual_updates{"Off"}else{"On"})]);
              if n==1{
                 let x=Self::choose(h,"Beta includes untested previews",&["Stable".into(),"Beta".into()]);
                 if x>0{settings(h,|c|c.beta_updates=x==2);}
              }else if n==2{settings(h,|c|c.manual_updates=!c.manual_updates);}
              return
            }
            16=>{
               let stats=(*p).adblock_engine.get_stats();
               let mut entries=vec!["Review site permissions".into(),
               format!("Ads {} · Trackers {}",stats.blocked_ads,stats.blocked_trackers),
               format!("Telemetry {} · Miners {}",stats.blocked_telemetry,stats.blocked_miners),
               format!("Sites with blocks · {}",(*p).tab_manager.borrow().tabs().iter().filter(|t|!t.is_private&&t.blocked_count>0).filter_map(|t|filter_origin(&t.url)).collect::<std::collections::BTreeSet<_>>().len()),
               format!("Saved exceptions · {}",(*p).filter_exceptions.len()),
               format!("Session exceptions · {}",(*p).temporary_allow.len())];
               entries.extend((*p).filter_exceptions.iter().chain((*p).temporary_allow.iter()).take(15).cloned());
               if Self::choose(h,"Privacy overview · Standard filtering",&entries)==1&&GetWindowLongPtrW(h,GWLP_USERDATA)==p as isize{Self::permission_center(h,p)}
               return
            }
            15=>{
              let Some((id,origin))=selected else{return};
              let Some(BrowserEngine::WebView2(view))=(*p).webview.as_deref()else{Self::choose(h,"Cookie inspection requires Standard",&[]);return};
              let Some(url)=(*p).tab_manager.borrow().get_tab(id).map(|t|t.url.clone())else{return};
              let Some((mgr,items))=view.cookies_for(&url)else{Self::choose(h,"Cookie list unavailable",&[]);return};
              if GetWindowLongPtrW(h,GWLP_USERDATA)!=p as isize||page(p)!=Some((id,origin.clone())){return}
              let labels=items.iter().map(|(name,_)|name.clone()).collect::<Vec<_>>();
              let n=Self::choose(h,&format!("{origin} · {} matching cookies",items.len()),&labels);
              if let Some((name,item))=items.get(n.wrapping_sub(1)){
               if Self::choose(h,&format!("Remove {name}? This can sign you out."),&["Cancel".into(),"Remove".into()])==2&&mgr.DeleteCookie(item).is_err(){Self::choose(h,"Could not remove cookie",&[]);}
              }
              return
            }
            14 => {
                Self::automation(h, p);
                return;
            }
            13 => {
                Self::sync_library(h, p);
                return;
            }
            12 => {
                Self::addons(h, p);
                return;
            }
            11 => {
                use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Profile7;
                use windows::core::Interface;
                if crate::app::application::ephemeral() {
                    Self::choose(h, "Extensions are disabled in temporary profiles", &[]);
                    return;
                }
                if let Some(BrowserEngine::WebView2(view)) = (*p).webview.as_deref() {
                    if let Some(profile) = view
                        .active_profile()
                        .and_then(|v| v.cast::<ICoreWebView2Profile7>().ok())
                    {
                        crate::engine::webview::extensions::menu(h, profile);
                        return;
                    }
                }
                Self::choose(
                    h,
                    "Requires Standard and a compatible WebView2 runtime",
                    &[],
                );
                return;
            }
            10 => {
                use crate::engine::webview::vault;
                use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Profile6;
                use windows::core::Interface;
                if crate::app::application::ephemeral() {
                    Self::choose(
                        h,
                        "Saving credentials is unavailable in guest sessions",
                        &[],
                    );
                    return;
                }
                let Some(BrowserEngine::WebView2(view)) = (*p).webview.as_deref() else {
                    Self::choose(
                        h,
                        "Password management requires Standard. The engine was not changed.",
                        &[],
                    );
                    return;
                };
                let Some(profile) = view
                    .active_profile()
                    .and_then(|v| v.cast::<ICoreWebView2Profile6>().ok())
                else {
                    Self::choose(
                        h,
                        "Password controls require a compatible WebView2 runtime",
                        &[],
                    );
                    return;
                };
                let Some((save, forms)) = vault::flags(&profile) else {
                    return;
                };
                let state = |on| if on { "On" } else { "Off" };
                let choice = Self::choose(
                    h,
                    "Passwords and forms · This profile",
                    &[
                        format!("Offer to save passwords\t{}", state(save)),
                        format!("Form autofill\t{}", state(forms)),
                        "Delete all saved passwords…".into(),
                        "Clear saved form entries…".into(),
                        "How saved logins work".into(),
                        "Generate a password · displays on screen".into(),
                    ],
                );
                let ok = match choice {
                    6 => {
                        if let Some(secret)=vault::generate(){
                            let value=windows::core::HSTRING::from(secret);
                            windows::Win32::UI::WindowsAndMessaging::MessageBoxW(h,&value,w!("Generated password · Not saved"),windows::Win32::UI::WindowsAndMessaging::MB_OK);
                        }else{Self::choose(h,"Randomness unavailable",&[]);}
                        return
                    }
                    1 => profile.SetIsPasswordAutosaveEnabled(!save).is_ok(),
                    2 => profile.SetIsGeneralAutofillEnabled(!forms).is_ok(),
                    3 | 4 => {
                        let prompt = if choice == 3 {
                            "Delete every saved login in this profile?"
                        } else {
                            "Delete all saved form entries in this profile?"
                        };
                        if Self::choose(h, prompt, &["Cancel".into(), "Delete permanently".into()])
                            != 2
                        {
                            return;
                        }
                        vault::clear(&profile, choice == 3)
                    }
                    5 => {
                        Self::choose(h,"Saving off still allows existing login suggestions. Delete saved passwords to remove them.",&[]);
                        return;
                    }
                    _ => return,
                };
                Self::choose(
                    h,
                    if ok {
                        "Profile updated"
                    } else {
                        "Runtime could not apply the change"
                    },
                    &[],
                );
                return;
            }
            2 => return Self::permission_center(h, p),
            3 => {
                if !standard {
                    Self::choose(h, "Request blocking requires Standard", &[]);
                    return;
                }
                let mut list = vec![
                    format!(
                        "Aggressive filtering and tracking prevention\t{}",
                        if (*p).extended_rules { "On" } else { "Off" }
                    ),
                    format!(
                        "Base and custom rules\t{}",
                        (*p).adblock_engine.total_rules()
                    ),
                ];
                if let Some((id, _)) = &selected {
                    if let Some(tab) = (*p).tab_manager.borrow().get_tab(*id) {
                        list.extend(tab.blocked_hosts.iter().rev().cloned());
                    }
                }
                list.insert(1,"Hide common consent banners on this page".into());
                let toggle = Self::choose(h, "Recent blocks · This tab", &list);
                if GetWindowLongPtrW(h,GWLP_USERDATA)!=p as isize||page(p)!=selected{return}
                if toggle==2{
                    if let Some(e)=&(*p).webview{
                        let _=e.execute_script("(()=>{for(const el of document.querySelectorAll('#onetrust-banner-sdk,#onetrust-consent-sdk,#CybotCookiebotDialog,#cookie-law-info-bar,.cc-window'))el.style.setProperty('display','none','important')})()");
                    }
                    return;
                }
                if toggle == 1 {
                    let on = !(*p).extended_rules;
                    if settings(h, |c| c.extended_rules = on) {
                        (*p).extended_rules = on;
                        if let Some(BrowserEngine::WebView2(e))=(*p).webview.as_deref(){
                            use windows::core::Interface;
                            use webview2_com::Microsoft::Web::WebView2::Win32::*;
                            if let Some(profile)=e.active_profile().and_then(|v|v.cast::<ICoreWebView2Profile3>().ok()){
                                let _=profile.SetPreferredTrackingPreventionLevel(if on{COREWEBVIEW2_TRACKING_PREVENTION_LEVEL_STRICT}else{COREWEBVIEW2_TRACKING_PREVENTION_LEVEL_BALANCED});
                            }
                        }
                        Self::choose(
                            h,
                            "Reload to apply. Extra rules may affect site features.",
                            &[],
                        );
                    }
                }
                return;
            }
            4 => {
                let Some((id, _)) = selected else {
                    Self::choose(h, "Open a website to send its address to a container", &[]);
                    return;
                };
                let Some(address) = (*p).tab_manager.borrow().get_tab(id).map(|t| t.url.clone())
                else {
                    return;
                };
                let u = match url::Url::parse(&address) {
                    Ok(v) if v.username().is_empty() && v.password().is_none() => v,
                    _ => return,
                };
                let choice = Self::choose(
                    h,
                    "Send URL only · Separate cookies and history",
                    &[
                        "Work".into(),
                        "Personal".into(),
                        "Temporary · automatic cleanup".into(),
                    ],
                );
                let flag = match choice {
                    1 => "--work",
                    2 => "--personal",
                    3 => "--temporary",
                    _ => return,
                };
                let engine = match (*p).streaming_engine_mode {
                    crate::app::config::StreamingEngineMode::Standard => "standard",
                    crate::app::config::StreamingEngineMode::Ultralight => "ultralight",
                    crate::app::config::StreamingEngineMode::Servo => "servo",
                };
                if std::env::current_exe()
                    .and_then(|exe| {
                        std::process::Command::new(exe)
                            .args([flag, engine, u.as_str()])
                            .spawn()
                    })
                    .is_err()
                {
                    Self::choose(h, "Could not open a container", &[]);
                }
                return;
            }
            5 => {
                let Ok(paths) = ApplicationPaths::resolve() else {
                    return;
                };
                let cfg = NexoraConfig::load_or_default(&paths.app_data_dir);
                let items = vec![
                    format!(
                        "Secure DNS · {} (restart)",
                        match cfg.dns_choice {
                            1 => "Cloudflare",
                            2 => "Google",
                            _ => "System",
                        }
                    ),
                    format!(
                        "HTTPS-only navigation · {}",
                        if (*p).https_only { "On" } else { "Off" }
                    ),
                    format!(
                        "Expire saved grants · {}",
                        match cfg.grant_hours {
                            0 => "Never".into(),
                            n => format!("{n} h"),
                        }
                    ),
                    "Windows network settings".into(),
                ];
                let choice = Self::choose(h, "Standard · Connection and privacy", &items);
                if choice == 4 {
                    let _ = std::process::Command::new("explorer.exe")
                        .arg("ms-settings:network-status")
                        .spawn();
                    return;
                }
                if !standard {
                    Self::choose(h, "These controls require Standard", &[]);
                    return;
                }
                match choice {
                    1 => {
                        let n = Self::choose(
                            h,
                            "DNS over HTTPS · Runtime support varies",
                            &[
                                "Use system policy".into(),
                                "Request Cloudflare".into(),
                                "Request Google".into(),
                            ],
                        );
                        if (1..=3).contains(&n) && settings(h, |c| c.dns_choice = (n - 1) as u8) {
                            Self::choose(h, "Restart Nexora. Encryption is not verified.", &[]);
                        }
                    }
                    2 => {
                        let on = !(*p).https_only;
                        if settings(h, |c| c.https_only = on) {
                            (*p).https_only = on;
                            Self::choose(h, "Applies to new top-level website navigations", &[]);
                        }
                    }
                    3 => {
                        let n = Self::choose(
                            h,
                            "Saved Allow rules · Includes existing grants",
                            &[
                                "Never expire".into(),
                                "1 hour".into(),
                                "24 hours".into(),
                                "7 days".into(),
                                "30 days".into(),
                            ],
                        );
                        if let Some(&hours) = [0u64, 1, 24, 168, 720].get(n.wrapping_sub(1)) {
                            if settings(h, |c| c.grant_hours = hours) {
                                crate::privacy::permissions::set_lifetime(hours);
                                if let Ok(db) = crate::storage::db::shared_db() {
                                    let _ = crate::privacy::PermissionsManager::new(db)
                                        .get_all_permissions();
                                }
                            }
                        }
                    }
                    _ => {}
                }
                return;
            }
            6 => {
                let choice = Self::choose(
                    h,
                    "Reading tools",
                    &[
                        "Toggle reader view".into(),
                        "Translate a public page…".into(),
                        "Reading list".into(),
                    ],
                );
                if choice == 3 {
                    Self::library_menu(h, p, 11);
                    return;
                }
                let Some((id, _)) = selected else {
                    Self::choose(h, "Open a webpage first", &[]);
                    return;
                };
                if page(p) != selected {
                    return;
                }
                if choice == 1 {
                    if let Some(engine) = (*p).webview.clone() {
                        if engine
                            .execute_script_tab(id, include_str!("reader.js"))
                            .is_err()
                        {
                            Self::choose(h, "Reader unavailable for this page", &[]);
                        }
                    }
                } else if choice == 2 {
                    let Some(mut source) = (*p)
                        .tab_manager
                        .borrow()
                        .get_tab(id)
                        .and_then(|t| url::Url::parse(&t.url).ok())
                    else {
                        return;
                    };
                    if !source.username().is_empty()
                        || source.password().is_some()
                        || source.scheme() != "https"
                        || !source
                            .domain()
                            .is_some_and(|d| d.contains('.') && !d.ends_with(".local"))
                    {
                        Self::choose(h, "Translation needs a public HTTPS address", &[]);
                        return;
                    }
                    source.set_fragment(None);
                    source.set_query(None);
                    let languages = [
                        ("English", "en"),
                        ("Hindi", "hi"),
                        ("Spanish", "es"),
                        ("French", "fr"),
                        ("German", "de"),
                        ("Japanese", "ja"),
                        ("Portuguese", "pt"),
                        ("Arabic", "ar"),
                        ("Chinese", "zh-CN"),
                    ];
                    let choices = languages
                        .iter()
                        .map(|(label, _)| label.to_string())
                        .collect::<Vec<_>>();
                    let n = Self::choose(h, "Send host and path to Google Translate?", &choices);
                    if let Some((_, code)) = languages.get(n.wrapping_sub(1)) {
                        if Self::choose(
                            h,
                            &tools::menu_text(source.as_str()),
                            &["Send public URL".into(), "Cancel".into()],
                        ) != 1
                        {
                            return;
                        }
                        if let Ok(mut dest) =
                            url::Url::parse("https://translate.google.com/translate")
                        {
                            dest.query_pairs_mut()
                                .append_pair("sl", "auto")
                                .append_pair("tl", code)
                                .append_pair("u", source.as_str());
                            Self::open_tab_at(h, p, false, dest.to_string());
                        }
                    }
                }
                return;
            }
            7 => {
                match Self::choose(
                    h,
                    "Capture and annotate",
                    &[
                        "Local notes".into(),
                        "Highlight text and comment".into(),
                        "Capture area · Windows Snipping Tool".into(),
                    ],
                ) {
                    1 => Self::library_menu(h, p, 10),
                    2 => {
                        if page(p) != selected {
                            return;
                        }
                        if let (Some((id, _)), Some(engine)) = (selected, (*p).webview.clone()) {
                            if engine
                                .execute_script_tab(id, include_str!("annotations.js"))
                                .is_err()
                            {
                                Self::choose(h, "Page annotations unavailable", &[]);
                            }
                        } else {
                            Self::choose(h, "Open a website first", &[]);
                        }
                    }
                    3 => {
                        if std::process::Command::new("explorer.exe")
                            .arg("ms-screenclip:")
                            .spawn()
                            .is_err()
                        {
                            Self::choose(h, "Use Windows + Shift + S to capture an area", &[]);
                        }
                    }
                    _ => {}
                }
                return;
            }
            8 => {
                let Some((id, _)) = selected else {
                    Self::choose(h, "Open a site for a recommendation", &[]);
                    return;
                };
                let Some((address, issue, playing, frames, blocks)) =
                    (*p).tab_manager.borrow().get_tab(id).map(|t| {
                        (
                            t.url.clone(),
                            t.page_issue,
                            t.media_active || t.is_playing_audio,
                            t.playback,
                            t.blocked_count,
                        )
                    })
                else {
                    return;
                };
                let current = (*p).streaming_engine_mode;
                let stressed = frames.is_some_and(|(total, dropped, _)| {
                    total >= 300 && dropped.saturating_mul(20) >= total
                });
                let video = url::Url::parse(&address)
                    .ok()
                    .and_then(|u| u.host_str().map(|s| s.to_owned()))
                    .is_some_and(|host| {
                        ["youtube.com", "twitch.tv", "vimeo.com", "youtu.be"]
                            .iter()
                            .any(|&suffix| host == suffix || host.ends_with(&format!(".{suffix}")))
                    });
                let failures=(*p).tab_manager.borrow().get_tab(id).map(|t|t.failed_loads).unwrap_or_default();
                let saved=tools::site_key(&address).and_then(|k|(*p).site_modes.get(&k).copied());
                let (target,reason)=automation::recommend(current,&address,issue.is_some()||stressed||failures>=2,playing||video,saved);
                let reason=if failures>=2{format!("{reason} · {failures} failures in this tab")}else{reason.to_owned()};
                let mut list = vec![
                    reason.to_string(),
                    format!("Current renderer · {}", (*p).engine_label(id)),
                ];
                if let Some(msg) = issue {
                    list.push(tools::menu_text(msg))
                }
                if let Some((total, dropped, wait)) = frames {
                    list.push(format!("Dropped {dropped}/{total} · Wait {wait} ms"));
                }
                if blocks > 0 {
                    list.push(format!("{blocks} requests blocked · Check Shields"))
                }
                let handoff=tools::eligible(current,target,false,&address)&&crate::app::application::container().is_none();
                let can_save=issue.is_none()&&failures==0&&crate::app::application::site_mode().is_none()&&crate::app::application::container().is_none()&&tools::site_key(&address).is_some();
                if can_save{list.push("Remember this working engine".into());}
                let save_index=list.len();
                if handoff {
                    list.push(format!("Open URL in separate {} profile", target.display_name()));
                }
                list.push("Website engine settings".into());
                let answer =
                    Self::choose(h, &format!("Suggested · {}", target.display_name()), &list);
                if GetWindowLongPtrW(h,GWLP_USERDATA)!=p as isize{return}
                let same = (*p)
                    .tab_manager
                    .borrow()
                    .get_active_tab()
                    .is_some_and(|t| t.id == id && !t.is_private && t.url == address);
                if !same {
                    return;
                }
                if answer == list.len() {
                    Self::engines(h, p);
                } else if handoff && answer + 1 == list.len() {
                    if !automation::launch(&address,target){Self::choose(h,"Engine unavailable",&[]);}
                }else if can_save&&answer==save_index{
                    if let Some(key)=tools::site_key(&address){
                        if settings(h,|c|{c.site_modes.insert(key.clone(),current);}){(*p).site_modes.insert(key,current);}
                    }
                }
                return;
            }
            9 => {
                let Some((id, key)) = selected else {
                    Self::choose(h, "Open a site to manage its profile", &[]);
                    return;
                };
                let Some((zoom, muted)) = (*p)
                    .tab_manager
                    .borrow()
                    .get_tab(id)
                    .map(|t| (t.zoom_factor, t.is_muted))
                else {
                    return;
                };
                let saved = (*p).website_profiles.get(&key).copied();
                let mut list = vec![
                    format!(
                        "Save current · {:.0}% · {}",
                        zoom * 100.,
                        if muted { "Muted" } else { "Sound on" }
                    ),
                    "Reading · 125% and mute".into(),
                    "Focus · 100% and mute".into(),
                    "Streaming · 100% and keep awake".into(),
                    "Remove profile".into(),
                    "Website engine".into(),
                    "Permissions".into(),
                ];
                if let Some((z, m, a)) = saved {
                    list.push(format!(
                        "Saved {z}% · {} · {}",
                        if m { "Mute" } else { "Sound on" },
                        if a { "Awake" } else { "Normal sleep" }
                    ))
                }
                let n = Self::choose(h, &tools::menu_text(&key), &list);
                if page(p) != Some((id, key.clone())) {
                    return;
                }
                let value = match n {
                    1 => Some(((zoom * 100.).round() as u16, muted, false)),
                    2 => Some((125, true, false)),
                    3 => Some((100, true, false)),
                    4 => Some((100, false, true)),
                    5 => None,
                    6 => return Self::engines(h, p),
                    7 => return Self::permission_center(h, p),
                    _ => return,
                };
                let mut profiles = (*p).website_profiles.clone();
                if let Some(v) = value {
                    profiles.insert(key.clone(), v);
                } else {
                    profiles.remove(&key);
                }
                if settings(h, |cfg| cfg.website_profiles = profiles.clone()) {
                    (*p).website_profiles = profiles;
                    Self::apply_profiles(p);
                    Self::choose(h, "Profile saved · Regular tabs only", &[]);
                }
                return;
            }
            1 => {}
            _ => return,
        }
        let Some((id, origin)) = selected else {
            Self::choose(h, "Open a website to inspect protections", &[]);
            return;
        };
        if !standard {
            Self::choose(
                h,
                "Request blocking requires Standard. No engine was changed.",
                &[],
            );
            return;
        }
        let temporary=(*p).temporary_allow.contains(&origin);
        let excluded = (*p).filter_exceptions.contains(&origin);
        let stats = (*p).adblock_engine.get_stats();
        let count = (*p)
            .tab_manager
            .borrow()
            .get_tab(id)
            .map(|t| format!("{} · Ads {} · Trackers {}",t.blocked_count,t.block_counts[0],t.block_counts[1]))
            .unwrap_or_default();
        let title = format!(
            "{} · {}",
            tools::menu_text(&origin),
            if !enabled {
                "Blocking off globally"
            } else if excluded||temporary {
                "Exception"
            } else {
                "Shields active"
            }
        );
        let rows = vec![
            format!("Blocked in this tab\t{}", count),
            format!(
                "Window · Ads {}\tTrackers {}",
                stats.blocked_ads, stats.blocked_trackers
            ),
            format!(
                "Telemetry {}\tMiners {}",
                stats.blocked_telemetry, stats.blocked_miners
            ),
            if excluded {
                "Remove site exception".into()
            } else {
                "Allow requests for this origin".into()
            },
            "Manage site data and zoom".into(),
            if temporary{"End temporary exception"}else{"Allow until window closes"}.into(),
        ];
        let choice = Self::picker(h, &title, &rows, "\u{e83d}", &[], &[3]);
        if GetWindowLongPtrW(h,GWLP_USERDATA)!=p as isize||page(p).as_ref() != Some(&(id, origin.clone())) {
            return;
        }
        if choice==6{if temporary{(*p).temporary_allow.remove(&origin);}else{(*p).temporary_allow.insert(origin);}return}
        if choice == 5 {
            Self::site_panel(h, p)
        }
        if choice == 4
            && settings(h, |c| {
                if excluded {
                    c.filter_exceptions.remove(&origin);
                } else {
                    c.filter_exceptions.insert(origin.clone());
                }
            })
        {
            if excluded {
                (*p).filter_exceptions.remove(&origin);
            } else {
                (*p).filter_exceptions.insert(origin);
            }
            Self::choose(h, "Saved. Reload the page to apply.", &[]);
        }
    }
}

impl HostWindow {
    pub(super) unsafe fn apply_profiles(p: *mut WindowContext) {
        if (*p).private_window {
            return;
        }
        let Some(engine) = (*p).webview.clone() else {
            return;
        };
        let mut changes = Vec::new();
        {
            let Ok(mut tabs) = (*p).tab_manager.try_borrow_mut() else {
                return;
            };
            for tab in tabs.tabs_mut() {
                if tab.is_private || tab.is_suspended() || tab.is_loading {
                    continue;
                }
                if (*p).website_profiles.is_empty() && tab.profile_origin.is_none() {
                    continue;
                }
                let key = filter_origin(&tab.url);
                let next = key
                    .as_ref()
                    .and_then(|k| (*p).website_profiles.get(k))
                    .copied();
                if tab.profile_origin.as_ref().map(|v| (&v.0, v.1)) == key.as_ref().zip(next) {
                    continue;
                }
                let mut changed = false;
                if let Some((_, (z, m, _), old_z, old_m)) = tab.profile_origin.take() {
                    if tab.is_muted == m {
                        tab.is_muted = old_m
                    }
                    if (tab.zoom_factor - z as f64 / 100.).abs() < 0.001 {
                        tab.set_zoom(old_z)
                    }
                    tab.profile_awake = false;
                    changed = true;
                }
                if let (Some(origin), Some((zoom, mute, awake))) = (key, next) {
                    tab.profile_origin =
                        Some((origin, (zoom, mute, awake), tab.zoom_factor, tab.is_muted));
                    tab.set_zoom(zoom.clamp(25, 500) as f64 / 100.);
                    tab.is_muted = mute;
                    tab.profile_awake = awake;
                    changed = true;
                }
                if changed {
                    changes.push((tab.id, tab.zoom_factor, tab.is_muted));
                }
            }
        }
        for (id, zoom, muted) in changes {
            let _ = engine.set_tab_zoom(id, zoom);
            engine.set_tab_muted(id, muted);
        }
    }
}
pub(super) fn clean(raw: String) -> String {
    if !raw.starts_with("https://") {
        return raw;
    }
    let Some((prefix, query)) = raw.split_once('?') else {
        return raw;
    };
    if prefix.contains('#') {
        return raw;
    }
    let (q, hash) = query.split_at(query.find('#').unwrap_or(query.len()));
    let mut keep = Vec::new();
    for part in q.split('&') {
        let k = part.split('=').next().unwrap_or("").to_ascii_lowercase();
        if matches!(
            k.as_str(),
            "sig" | "signature" | "token" | "x-amz-signature" | "x-goog-signature"
        ) {
            return raw;
        }
        if !k.starts_with("utm_")
            && !matches!(k.as_str(), "fbclid" | "gclid" | "msclkid" | "mc_eid")
        {
            keep.push(part)
        }
    }
    if keep.is_empty() {
        format!("{prefix}{hash}")
    } else {
        format!("{prefix}?{}{hash}", keep.join("&"))
    }
}
#[test]
fn keeps_signed_queries() {
    assert_eq!(
        clean("https://a.test/?gclid=a&x=a%20b#f".into()),
        "https://a.test/?x=a%20b#f"
    );
    let s = "https://a.test/?sig=a&utm_x=z";
    assert_eq!(clean(s.into()), s);
}
