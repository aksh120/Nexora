use super::*;
use crate::app::application::{self, ApplicationPaths};
impl HostWindow {
    pub(super) unsafe fn launch_profile(h: HWND, p: *mut WindowContext, name: &str) {
        if (*p).private_window {
            return;
        }
        let mut cmd = match std::env::current_exe() {
            Ok(exe) => std::process::Command::new(exe),
            Err(_) => return,
        };
        let arg = match name {
            "Guest" => "--guest".to_owned(),
            "Personal" => "--personal".into(),
            "Work" => "--work".into(),
            _ if application::valid_profile(name) => format!("--profile={name}"),
            _ => {
                Self::choose(h,"Use 1–24 lowercase letters, digits or hyphens. Start with a letter or digit. Built-in names are reserved.",&[]);
                return;
            }
        };
        use crate::app::config::StreamingEngineMode::*;
        let mode = match (*p).streaming_engine_mode {
            Standard => "standard",
            Ultralight => "ultralight",
            Servo => "servo",
        };
        if cmd.args([arg.as_str(), mode]).spawn().is_err() {
            Self::choose(h, "Could not start profile", &[]);
        }
    }
    pub(super) unsafe fn profiles_menu(h: HWND, p: *mut WindowContext) {
        if (*p).private_window {
            return;
        }
        let current = application::container().unwrap_or("Default");
        let mut rows = vec![
            "New profile…".into(),
            "Guest".into(),
            "Work".into(),
            "Personal".into(),
        ];
        if let Ok(paths) = ApplicationPaths::resolve() {
            let mut root = paths.app_data_dir;
            if application::ephemeral() {
                root.pop();
            }
            if application::container().is_some() || application::site_mode().is_some() {
                root.pop();
            }
            if let Ok(files) = root.read_dir() {
                let mut names: Vec<_> = files
                    .flatten()
                    .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
                    .filter_map(|e| {
                        e.file_name()
                            .to_str()?
                            .strip_prefix("Container-")
                            .filter(|s| application::valid_profile(s))
                            .map(str::to_string)
                    })
                    .collect();
                names.sort();
                rows.extend(names);
            }
        }
        let n = Self::picker(
            h,
            &format!("Profiles · {current}"),
            &rows,
            "\u{e77b}",
            &["\u{e710}", "\u{e72e}"],
            &[2],
        );
        if n == 1 {
            if let Some(chrome) = &(*p).chrome {
                let _ = SetFocus(chrome.hwnd_omnibox);
                chrome.set_omnibox_text(":profile ");
                SendMessageW(chrome.hwnd_omnibox, EM_SETSEL, WPARAM(9), LPARAM(9));
            }
        } else if let Some(name) = rows.get(n.wrapping_sub(1)) {
            if name == current {
                return;
            }
            if name == "Guest"
                && Self::choose(
                    h,
                    "Temporary session · Downloaded files remain",
                    &["Open guest window".into(), "Cancel".into()],
                ) != 1
            {
                return;
            }
            Self::launch_profile(h, p, name);
        }
    }
}
