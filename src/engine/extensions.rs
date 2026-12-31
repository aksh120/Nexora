use super::*;
use crate::browser::HostWindow;
type Profile = ICoreWebView2Profile7;
type Extension = ICoreWebView2BrowserExtension;
fn manifest(dir: &Path) -> Option<(String, String)> {
    let file = dir.join("manifest.json");
    if !dir.symlink_metadata().ok()?.is_dir() || file.symlink_metadata().ok()?.len() > 512 * 1024 {
        return None;
    }
    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(file).ok()?).ok()?;
    if v["manifest_version"].as_u64() != Some(3) {
        return None;
    }
    let name = v["name"]
        .as_str()?
        .chars()
        .filter(|c| c.is_ascii_graphic() || *c == ' ')
        .take(48)
        .collect::<String>();
    if name.trim().is_empty() || v["version"].as_str()?.is_empty() {
        return None;
    }
    let access = [
        "permissions",
        "host_permissions",
        "optional_permissions",
        "optional_host_permissions",
    ]
    .iter()
    .flat_map(|&k| v[k].as_array().into_iter().flatten())
    .filter_map(|x| x.as_str())
    .take(30)
    .collect::<Vec<_>>()
    .join(", ");
    let patterns=v["content_scripts"].as_array().into_iter().flatten()
        .flat_map(|script|script["matches"].as_array().into_iter().flatten())
        .filter_map(|p|p.as_str()).collect::<Vec<_>>();
    let all=patterns.iter().any(|p|matches!(*p,"<all_urls>"|"*://*/*"|"https://*/*"))||access.contains("<all_urls>")||access.contains("://*/*");
    let features=["nativeMessaging","proxy","debugger","management","identity"].iter().copied().filter(|k|access.contains(*k)).collect::<Vec<_>>().join(", ");
    let mut summary=format!("{}{}\n{}\nScripts · {}",if all{"Broad page access · "}else{""},if v["background"]["service_worker"].is_string(){"Worker"}else{"No worker"},access,patterns.join(", "));
    if !features.is_empty(){summary=format!("Check runtime support for {features}\n{summary}")}
    Some((name, summary.chars().filter(|c|!c.is_control()||*c=='\n').take(1200).collect()))
}
unsafe fn list(p: &Profile) -> Option<Vec<Extension>> {
    let (tx, rx) = channel();
    let done =
        ProfileGetBrowserExtensionsCompletedHandler::create(Box::new(move |status, data| {
            let _ = tx.send(if status.is_ok() { data } else { None });
            Ok(())
        }));
    p.GetBrowserExtensions(&done).ok()?;
    let data = wait_with_pump(rx).ok()??;
    let mut count = 0;
    data.Count(&mut count).ok()?;
    Some(
        (0..count)
            .filter_map(|i| data.GetValueAtIndex(i).ok())
            .collect(),
    )
}
unsafe fn add(p: &Profile, path: &Path) -> Option<Extension> {
    let (tx, rx) = channel();
    let done = ProfileAddBrowserExtensionCompletedHandler::create(Box::new(move |status, data| {
        let _ = tx.send(if status.is_ok() { data } else { None });
        Ok(())
    }));
    let path = windows::core::HSTRING::from(path.to_str()?);
    p.AddBrowserExtension(PCWSTR(path.as_ptr()), &done).ok()?;
    wait_with_pump(rx).ok()?
}
unsafe fn change(e: &Extension, on: Option<bool>) -> bool {
    let (tx, rx) = channel();
    let result = if let Some(flag) = on {
        let done = BrowserExtensionEnableCompletedHandler::create(Box::new(move |r| {
            let _ = tx.send(r.is_ok());
            Ok(())
        }));
        e.Enable(flag, &done)
    } else {
        let done = BrowserExtensionRemoveCompletedHandler::create(Box::new(move |r| {
            let _ = tx.send(r.is_ok());
            Ok(())
        }));
        e.Remove(&done)
    };
    result.is_ok() && wait_with_pump(rx).unwrap_or(false)
}
unsafe fn enabled(e: &Extension) -> bool {
    let mut flag = BOOL(0);
    e.IsEnabled(&mut flag).is_ok() && flag.as_bool()
}
pub(crate) unsafe fn menu(h: HWND, profile: Profile) {
    let Ok(paths) = crate::app::application::ApplicationPaths::resolve() else {
        return;
    };
    let root = paths.app_data_dir.join("Extensions");
    let _ = std::fs::create_dir_all(&root);
    let Some(extensions) = list(&profile) else {
        HostWindow::choose(h, "Extension service unavailable", &[]);
        return;
    };
    let mut rows = vec![
        "Open unpacked extension folder".into(),
        "Install from folder…".into(),
    ];
    for ext in &extensions {
        let mut name = PWSTR::null();
        let label = if ext.Name(&mut name).is_ok() {
            take_pwstr(name)
        } else {
            "Extension".into()
        };
        rows.push(format!(
            "{}\t{}",
            crate::browser::host_window::tools::menu_text(&label),
            if enabled(ext) { "Enabled" } else { "Disabled" }
        ));
    }
    let n = HostWindow::choose(h, "Standard · Profile extensions", &rows);
    let ok = match n {
        1 => {
            let _ = std::process::Command::new("explorer.exe")
                .arg(&root)
                .spawn();
            return;
        }
        2 => {
            let entries: Vec<_> = std::fs::read_dir(&root)
                .into_iter()
                .flatten()
                .flatten()
                .filter_map(|f| {
                    let path = f.path();
                    let (name, access) = manifest(&path)?;
                    Some((path, name, access))
                })
                .collect();
            if entries.is_empty() {
                HostWindow::choose(
                    h,
                    "Put each trusted Manifest V3 extension in its own subfolder",
                    &[],
                );
                return;
            }
            let names = entries
                .iter()
                .map(|(d, n, _)| {
                    format!(
                        "{} · {}",
                        n,
                        d.file_name().unwrap_or_default().to_string_lossy()
                    )
                })
                .collect::<Vec<_>>();
            let choice = HostWindow::choose(h, "Choose a trusted unpacked extension", &names);
            let Some((path, name, access)) = entries.get(choice.wrapping_sub(1)) else {
                return;
            };
            let warning=format!("{name}\n{}\n\nRequested access (partial) · {}\n\nExtensions can read or change site data. Review the full manifest and trust the source before installation. Install?",path.display(),access);
            use windows::Win32::UI::WindowsAndMessaging::*;
            if MessageBoxW(
                h,
                &windows::core::HSTRING::from(warning),
                windows::core::w!("Extension access"),
                MB_YESNO | MB_DEFBUTTON2 | MB_ICONWARNING,
            ) != IDYES
            {
                return;
            }
            add(&profile, path).is_some()
        }
        _ => {
            let Some(e) = extensions.get(n.wrapping_sub(3)) else {
                return;
            };
            let on = enabled(e);
            match HostWindow::choose(
                h,
                "Manage extension",
                &[
                    if on {
                        "Disable".into()
                    } else {
                        "Enable".into()
                    },
                    "Remove…".into(),
                ],
            ) {
                1 => change(e, Some(!on)),
                2 if HostWindow::choose(
                    h,
                    "Remove from this profile?",
                    &["Cancel".into(), "Remove".into()],
                ) == 2 =>
                {
                    change(e, None)
                }
                _ => return,
            }
        }
    };
    HostWindow::choose(
        h,
        if ok {
            "Updated. Reload open pages."
        } else {
            "Runtime rejected the operation. Check compatibility."
        },
        &[],
    );
}
#[cfg(test)]
pub(crate) unsafe fn exercise(engine: &WebViewEngine) {
    let p = engine.active_profile().unwrap().cast::<Profile>().unwrap();
    let path = crate::app::application::test_root().join("test-extension");
    std::fs::create_dir_all(&path).unwrap();
    std::fs::write(
        path.join("manifest.json"),
        r#"{"name":"Nexora fixture","version":"1.0","manifest_version":3}"#,
    )
    .unwrap();
    assert!(manifest(&path).is_some());
    let present = || {
        list(&p).unwrap().iter().any(|x| {
            let mut name = PWSTR::null();
            x.Name(&mut name).unwrap();
            let label = take_pwstr(name);

            label == "Nexora fixture"
        })
    };
    assert!(!present());
    let e = add(&p, &path).unwrap();
    let mut name = PWSTR::null();
    e.Name(&mut name).unwrap();
    assert_eq!(take_pwstr(name), "Nexora fixture");
    assert!((0..20).any(|_| {
        crate::performance::baseline::pump_messages_for(std::time::Duration::from_millis(100));
        present()
    }));
    assert!(change(&e, Some(false)));
    assert!(!enabled(&e));
    assert!(change(&e, Some(true)));
    assert!(enabled(&e));
    assert!(change(&e, None));
    assert!((0..20).any(|_| {
        crate::performance::baseline::pump_messages_for(std::time::Duration::from_millis(100));
        !present()
    }));
}
