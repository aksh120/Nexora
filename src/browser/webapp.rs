use super::*;
use sha2::{Digest, Sha256};
use windows::core::{Interface, HSTRING};
use windows::Win32::System::Com::{CoCreateInstance, IPersistFile, CLSCTX_INPROC_SERVER};
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, FOLDERID_Startup, IShellLinkW, SHGetKnownFolderPath, ShellLink,
    KF_FLAG_DEFAULT,
};
fn spec(address: &str) -> Option<(String, String, String)> {
    let mut u = url::Url::parse(address).ok()?;
    if u.scheme() != "https" || !u.username().is_empty() || u.password().is_some() {
        return None;
    }
    u.set_query(None);
    u.set_fragment(None);
    let host = u.domain()?.to_owned();
    let key = format!(
        "app-{:016x}",
        u64::from_be_bytes(Sha256::digest(u.as_str().as_bytes())[..8].try_into().ok()?)
    );
    Some((key, host, u.to_string()))
}
pub(super) unsafe fn install(h: HWND, p: *mut WindowContext) {
    if (*p).private_window || crate::app::application::ephemeral() {
        return;
    }
    let Some((key, domain, address)) = (*p)
        .tab_manager
        .borrow()
        .get_active_tab()
        .filter(|t| !t.is_private)
        .and_then(|t| spec(&t.url))
    else {
        HostWindow::choose(h, "Open an HTTPS website first", &[]);
        return;
    };
    let mode = match (*p).streaming_engine_mode {
        crate::app::config::StreamingEngineMode::Ultralight => "ultralight",
        crate::app::config::StreamingEngineMode::Servo => "servo",
        _ => "standard",
    };
    let opt = HostWindow::choose(
        h,
        &format!("{} · Query and fragment removed", domain),
        &[
            "Create isolated desktop app".into(),
            "Open isolated app now".into(),
            "Add isolated app to Windows startup".into(),
            "Open in a new regular window".into(),
        ],
    );
    if GetWindowLongPtrW(h, GWLP_USERDATA) != p as isize || opt == 0 {
        return;
    }
    if opt == 4 {
        let _ = super::private_window::app_window(p, &address);
        return;
    }
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    if opt == 2 {
        if std::process::Command::new(exe)
            .args([
                format!("--profile={key}"),
                mode.into(),
                "--webapp".into(),
                address,
            ])
            .spawn()
            .is_err()
        {
            HostWindow::choose(h, "Could not open app", &[]);
        }
        return;
    }
    if opt == 3
        && HostWindow::choose(
            h,
            "Launch this page every time you sign in to Windows?",
            &["Cancel".into(), "Add to startup".into()],
        ) != 2
    {
        return;
    }
    let startup = opt == 3;
    let result = (|| -> windows::core::Result<()> {
        let known = if startup {
            FOLDERID_Startup
        } else {
            FOLDERID_Desktop
        };
        let root = SHGetKnownFolderPath(&known, KF_FLAG_DEFAULT, None)?;
        let dir = std::path::PathBuf::from(take_folder(root));
        let path = dir.join(format!(
            "Nexora - {} - {}.lnk",
            domain.chars().take(54).collect::<String>(),
            &key[4..12]
        ));
        if path.exists() {
            HostWindow::choose(h, "This app shortcut already exists", &[]);
            return Ok(());
        }
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.SetPath(&HSTRING::from(exe.as_os_str()))?;
        link.SetDescription(&HSTRING::from(domain))?;
        link.SetArguments(&HSTRING::from(format!(
            "--profile={key} {mode} --webapp \"{address}\""
        )))?;
        let mut icon = exe.clone();
        if let Ok(paths) = crate::app::application::ApplicationPaths::resolve() {
            let file = paths.data_dir.join(format!("{key}.ico"));
            if crate::ui::favicon::save_app(h, &address, &file) {
                icon = file
            }
        }
        link.SetIconLocation(&HSTRING::from(icon.as_os_str()), 0)?;
        link.cast::<IPersistFile>()?
            .Save(&HSTRING::from(path.as_os_str()), true)?;
        HostWindow::choose(
            h,
            "Shortcut created. Delete it to stop launching the app.",
            &[],
        );
        Ok(())
    })();
    if result.is_err() {
        HostWindow::choose(h, "Could not create app shortcut", &[]);
    }
}
unsafe fn take_folder(p: windows::core::PWSTR) -> String {
    let out = p.to_string().unwrap_or_default();
    windows::Win32::System::Com::CoTaskMemFree(Some(p.0.cast()));
    out
}
#[test]
fn shortcut_urls() {
    assert!(spec("http://example.org/").is_none());
    assert!(spec("https://user@example.org").is_none());
    let (key, _, u) = spec("https://example.org/docs?secret=x#here").unwrap();
    assert!(crate::app::application::valid_profile(&key));
    assert_eq!(u, "https://example.org/docs")
}
