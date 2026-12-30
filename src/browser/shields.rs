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
        let rows = vec!["Site controls".to_string(), "Website permissions".into()];
        // feature rows
        let action = Self::picker(
            h,
            "Nexora Shields and tools",
            &rows,
            "\u{e83d}",
            &["\u{e72e}", "\u{e774}"],
            &[2],
        );
        if page(p) != selected {
            return;
        }
        match action {
            2 => return Self::permission_center(h, p),
            // feature actions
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
        let excluded = (*p).filter_exceptions.contains(&origin);
        let stats = (*p).adblock_engine.get_stats();
        let count = (*p)
            .tab_manager
            .borrow()
            .get_tab(id)
            .map(|t| t.blocked_count)
            .unwrap_or_default();
        let title = format!(
            "{} · {}",
            tools::menu_text(&origin),
            if !enabled {
                "Blocking off globally"
            } else if excluded {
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
        ];
        let choice = Self::picker(h, &title, &rows, "\u{e83d}", &[], &[3]);
        if page(p).as_ref() != Some(&(id, origin.clone())) {
            return;
        }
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
