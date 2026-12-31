use super::*;
use crate::app::application::ApplicationPaths;

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Addon {
    version: u8,
    name: String,
    origin: String,
    #[serde(default)]
    hide: Vec<String>,
    #[serde(default)]
    reading_size: Option<u8>,
    #[serde(default)]
    reduce_motion: bool,
    #[serde(default)]
    underline_links: bool,
}
fn selector(s: &str) -> bool {
    let token = s
        .strip_prefix('.')
        .or_else(|| s.strip_prefix('#'))
        .unwrap_or(s);
    !token.is_empty()
        && token.len() <= 64
        && token
            .bytes()
            .next()
            .is_some_and(|b| b.is_ascii_alphabetic())
        && token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
}
impl Addon {
    fn parse(raw: &str, origin: &str) -> Option<Self> {
        if raw.len() > 16384 {
            return None;
        }
        let a: Self = serde_json::from_str(raw).ok()?;
        if a.version != 1
            || a.origin != origin
            || tools::filter_origin(origin).as_deref() != Some(origin)
            || a.name.is_empty()
            || a.name.len() > 64
            || a.hide.len() > 24
            || !a.hide.iter().all(|s| selector(s))
            || a.reading_size
                .is_some_and(|size| !(12..=40).contains(&size))
        {
            return None;
        }
        Some(a)
    }
    pub(crate) fn script(&self) -> String {
        let mut css = String::new();
        if !self.hide.is_empty() {
            css.push_str(&self.hide.join(","));
            css.push_str("{display:none!important}")
        }
        if let Some(n) = self.reading_size {
            css.push_str(&format!(
                "article p,main p,p{{font-size:{n}px!important;line-height:1.65!important}}"
            ))
        }
        if self.reduce_motion {
            css.push_str("*,*::before,*::after{animation:none!important;transition:none!important;scroll-behavior:auto!important}")
        }
        if self.underline_links {
            css.push_str("a[href]{text-decoration:underline!important}")
        }
        let origin = serde_json::to_string(&self.origin).unwrap();
        let style = serde_json::to_string(&css).unwrap();
        format!(
            r#"(()=>{{if(window!==top||location.origin!=={origin})return;
 const id='nx-page-addon';const old=document.getElementById(id);
 if(old && old.tagName!=='STYLE')return;
 if(old)old.remove();
 if(!{style})return;
 const el=document.createElement('style');el.id=id;el.textContent={style};document.documentElement.appendChild(el);
 }})();"#
        )
    }
}
pub(crate) fn reading(origin: &str) -> Addon {
    Addon {
        version: 1,
        name: "Comfort reading".into(),
        origin: origin.into(),
        hide: vec![],
        reading_size: Some(21),
        reduce_motion: true,
        underline_links: true,
    }
}
impl HostWindow {
    pub(super) unsafe fn addons(h: HWND, p: *mut WindowContext) {
        let Some((id, origin)) = (*p)
            .tab_manager
            .borrow()
            .get_active_tab()
            .filter(|t| !t.is_private)
            .and_then(|t| Some((t.id, tools::filter_origin(&t.url)?)))
        else {
            Self::choose(h, "Open a website to use page add-ons", &[]);
            return;
        };
        let mut items = vec![
            reading(&origin),
            Addon {
                name: "Reduce motion".into(),
                reading_size: None,
                underline_links: false,
                ..reading(&origin)
            },
        ];
        let Ok(paths) = ApplicationPaths::resolve() else {
            return;
        };
        let dir = paths.app_data_dir.join("Addons");
        if !crate::app::application::ephemeral() {
            let _ = std::fs::create_dir_all(&dir);
            if let Ok(files) = dir.read_dir() {
                for f in files.flatten().take(128) {
                    if f.path().extension().is_none_or(|s| s != "json")
                        || !f.file_type().is_ok_and(|t| t.is_file())
                        || !f.metadata().is_ok_and(|m| m.len() <= 16384)
                    {
                        continue;
                    }
                    if let Ok(raw) = std::fs::read_to_string(f.path()) {
                        if let Some(a) = Addon::parse(&raw, &origin) {
                            items.push(a)
                        }
                    }
                }
            }
        }
        let mut rows = vec!["Restore site styles".into(), "Open add-on folder".into()];
        rows.extend(items.iter().map(|i| tools::menu_text(&i.name)));
        let n = Self::choose(
            h,
            &format!("Page add-ons · {}", tools::menu_text(&origin)),
            &rows,
        );
        let script = match n {
            1 => Addon {
                reading_size: None,
                reduce_motion: false,
                underline_links: false,
                ..reading(&origin)
            }
            .script(),
            2 => {
                if !crate::app::application::ephemeral() {
                    let _ = std::process::Command::new("explorer.exe").arg(dir).spawn();
                }
                return;
            }
            _ => {
                let Some(a) = items.get(n.wrapping_sub(3)) else {
                    return;
                };
                a.script()
            }
        };
        if let Some(engine) = (*p).webview.clone() {
            if engine.execute_script_tab(id, &script).is_err() {
                Self::choose(h, "Page not ready", &[]);
            }
        }
    }
}
#[test]
fn manifests_reject_code_and_mismatched_sites() {
    let origin = "https://example.org";
    let good = r#"{"version":1,"name":"Focus","origin":"https://example.org","hide":[".banner"]}"#;
    assert!(Addon::parse(good, origin).is_some());
    assert!(Addon::parse(good, "https://test.example.org").is_none());
    assert!(Addon::parse(&good.replace(".banner", "a{background:url(x)}"), origin).is_none());
    assert!(Addon::parse(&good.replace("hide", "script"), origin).is_none());
}
