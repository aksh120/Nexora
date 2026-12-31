use super::*;
use crate::app::{
    application::{container, site_mode, ApplicationPaths},
    config::{NexoraConfig, StreamingEngineMode as Mode},
};
type Rules = std::collections::BTreeMap<String, Mode>;

fn origin(url: &str) -> Option<String> {
    let parsed = url::Url::parse(url).ok()?;
    (parsed.scheme() == "https"
        && parsed.host().is_some()
        && parsed.username().is_empty()
        && parsed.password().is_none())
    .then(|| parsed.origin().ascii_serialization())
}
fn route(rules: &Rules, current: Mode, url: &str, blocked: bool) -> Option<Mode> {
    if blocked || rules.is_empty() || url.contains(['?', '#']) {
        return None;
    }
    let mode = *rules.get(&origin(url)?)?;
    super::tools::eligible(current, mode, false, url).then_some(mode)
}
impl HostWindow {
    pub(super) unsafe fn auto_address(h: HWND, p: *mut WindowContext, url: &str) -> bool {
        let private = (*p).private_window
            || (*p)
                .tab_manager
                .borrow()
                .get_active_tab()
                .is_none_or(|t| t.is_private);
        let Some(mode) = route(
            &(*p).auto_routes,
            (*p).streaming_engine_mode,
            url,
            private || container().is_some() || site_mode().is_some(),
        ) else {
            return false;
        };
        if url::Url::parse(url).is_ok_and(|u|u.path_segments().is_some_and(|mut parts|parts.any(|p|p.len()>64||matches!(p,"reset-password"|"auth"|"oauth"|"token"|"invite")))){return false}
        if !launch(url, mode) {
            Self::choose(h, "Engine unavailable. Opening here.", &[]);
            return false;
        }
        true
    }
    pub(super) unsafe fn automation(h: HWND, p: *mut WindowContext) {
        if container().is_some()
            || site_mode().is_some()
            || (*p).private_window
            || (*p)
                .tab_manager
                .borrow()
                .get_active_tab()
                .is_none_or(|t| t.is_private)
        {
            Self::choose(h, "Available in the regular default profile only", &[]);
            return;
        }
        let site = (*p)
            .tab_manager
            .borrow()
            .get_active_tab()
            .and_then(|t| origin(&t.url));
        let Ok(paths) = ApplicationPaths::resolve() else {
            return;
        };
        let mut config = NexoraConfig::load_or_default(&paths.app_data_dir);
        let mut labels = vec![
            site.as_ref()
                .map(|s| format!("Set rule for {s}"))
                .unwrap_or_else(|| "Visit an HTTPS site to create a rule".into()),
            "Engine compatibility".into(),
        ];
        labels.extend(
            config
                .auto_routes
                .iter()
                .map(|(s, m)| format!("Remove · {s} → {}", m.display_name())),
        );
        match Self::choose(
            h,
            "Address bar automation · HTTPS without query or fragment",
            &labels,
        ) {
            0 => return,
            1 => {
                let Some(site) = site else { return };
                let current = (*p).streaming_engine_mode;
                let modes: Vec<_> = [Mode::Standard, Mode::Servo, Mode::Ultralight]
                    .into_iter()
                    .filter(|&mode| super::tools::eligible(current, mode, false, &site))
                    .collect();
                let labels = modes
                    .iter()
                    .map(|m| format!("Always open in {}", m.display_name()))
                    .collect::<Vec<_>>();
                let choice = Self::choose(
                    h,
                    "Send matching addresses to a separate profile? Cookies stay here.",
                    &labels,
                );
                let Some(mode) = modes.get(choice.wrapping_sub(1)) else {
                    return;
                };
                config.auto_routes.insert(site, *mode);
            }
            2 => {
                Self::choose(
                    h,
                    "Compatibility guide",
                    &[
                        "Standard · Site sign-ins, passwords and extensions".into(),
                        "Ultralight · Light pages with Servo for video".into(),
                        "Servo · Independent engine, check complex apps".into(),
                        "All engines · Nexora page add-ons".into(),
                    ],
                );
                return;
            }
            n => {
                let Some(key) = config.auto_routes.keys().nth(n - 3).cloned() else {
                    return;
                };
                config.auto_routes.remove(&key);
            }
        }
        if config.save(&paths.app_data_dir).is_ok() {
            (*p).auto_routes = config.auto_routes;
        } else {
            Self::choose(h, "Could not save engine rules", &[]);
        }
    }
}
pub(super) fn launch(url: &str, mode: Mode) -> bool {
    let arg = match mode {
        Mode::Standard => "--site-standard",
        Mode::Ultralight => "--site-ultralight",
        Mode::Servo => "--site-servo",
    };
    std::env::current_exe()
        .and_then(|exe| std::process::Command::new(exe).arg(arg).arg(url).spawn())
        .is_ok()
}
#[test]
fn typed_addresses_only_match_exact_secure_origins() {
    use Mode::*;
    let mut rules = Rules::new();
    rules.insert("https://example.org".into(), Servo);
    assert_eq!(
        route(&rules, Standard, "https://EXAMPLE.org:443/watch", false),
        Some(Servo)
    );
    for url in [
        "http://example.org",
        "https://sub.example.org",
        "https://example.org:8443",
        "https://example.org/?token=1",
        "https://example.org/#secret",
        "https://a:b@example.org",
    ] {
        assert_eq!(route(&rules, Standard, url, false), None)
    }
    let url = "https://example.org/";
    assert_eq!(route(&rules, Servo, url, false), None);
    assert_eq!(route(&rules, Standard, url, true), None);
    rules.insert("https://example.org".into(), Standard);
    assert_eq!(route(&rules, Ultralight, url, false), None);
}
pub(super) fn recommend(
    current: Mode,
    url: &str,
    failed: bool,
    media: bool,
    saved: Option<Mode>,
) -> (Mode, &'static str) {
    let fallback = if current == Mode::Servo {
        Mode::Standard
    } else {
        Mode::Servo
    };
    if failed {
        return (fallback, "Compatibility or playback issue");
    }
    if let Some(m) =
        saved.filter(|&m| m == current || super::tools::eligible(current, m, false, url))
    {
        return (m, "Your saved website choice");
    }
    if media {
        return (
            if current == Mode::Ultralight {
                Mode::Servo
            } else {
                current
            },
            "Video or audio detected",
        );
    }
    let Ok(u) = url::Url::parse(url) else {
        return (current, "Keep current renderer");
    };
    let host = u.host_str().unwrap_or("");
    let section = u.path_segments().and_then(|mut p| p.next()).unwrap_or("");
    if matches!(
        section,
        "docs" | "article" | "articles" | "blog" | "wiki" | "manual"
    ) || (host.starts_with("docs.") && host != "docs.google.com")
        || host.ends_with(".wikipedia.org")
    {
        return (Mode::Ultralight, "Article or documentation");
    }
    if matches!(section, "app" | "editor" | "dashboard" | "mail")
        || matches!(
            host,
            "discord.com" | "docs.google.com" | "mail.google.com" | "app.slack.com"
        )
    {
        return (
            if current == Mode::Ultralight {
                Mode::Servo
            } else {
                Mode::Standard
            },
            "Interactive application",
        );
    }
    (current, "No compatibility warning")
}
#[test]
fn respects_lightweight_boundary() {
    use Mode::*;
    for address in [
        "https://discord.com",
        "https://s.test/app",
        "https://s.test/docs",
    ] {
        for failed in [true, false] {
            for media in [true, false] {
                assert_ne!(
                    recommend(Ultralight, address, failed, media, Some(Standard)).0,
                    Standard
                )
            }
        }
    }
    assert_eq!(
        recommend(Standard, "https://example.com/docs/a", false, false, None).0,
        Ultralight
    );
    assert_eq!(
        recommend(Servo, "https://example.com/app", false, false, None).0,
        Standard
    );
}
