use super::*;
#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct Bindings {
    pub actions: [usize; 13],
    pub gestures: bool,
}
impl Default for Bindings {
    fn default() -> Self {
        Self {
            actions: [0, 0, 0, 0, 0, 0, 0, 0, 0, 9, 10, 7, 11],
            gestures: false,
        }
    }
}
const COMMANDS: [&str; 22] = [
    "Unassigned",
    "Reopen closed tab",
    "Address bar",
    "Task Manager",
    "Media center",
    "Tab search",
    "Private window",
    "New tab",
    "Tools sidebar",
    "Back",
    "Forward",
    "Reload",
    "Toggle mute",
    "Home",
    "Tab layout",
    "Performance profile",
    "Picture in picture",
    "Page actions",
    "Customize toolbar",
    "Downloads",
    "Bookmarks",
    "History",
];
impl HostWindow {
    pub(super) unsafe fn bindings_menu(h: HWND, p: *mut WindowContext) {
        let Ok(paths) = crate::app::application::ApplicationPaths::resolve() else {
            return;
        };
        loop {
            let mut b = (*p).bindings;
            let mut rows = vec![format!(
                "Toolbar gestures\t{}",
                if b.gestures { "On" } else { "Off" }
            )];
            for (i, cmd) in b.actions.iter().enumerate() {
                let label = if i < 9 {
                    format!("Ctrl+Shift+{}", i + 1)
                } else {
                    ["Drag left", "Drag right", "Drag up", "Drag down"][i - 9].into()
                };
                rows.push(format!(
                    "{label}\t{}",
                    COMMANDS.get(*cmd).unwrap_or(&"Unassigned")
                ));
            }
            rows.push("Restore defaults".into());
            let choice = Self::picker(
                h,
                "Shortcuts and right-button gestures",
                &rows,
                "\u{e765}",
                &["\u{e962}"],
                &[1, 10, 14],
            );
            if GetWindowLongPtrW(h, GWLP_USERDATA) != p as isize {
                return;
            }
            match choice {
                1 => b.gestures = !b.gestures,
                2..=14 => {
                    let action = Self::choose(h, "Choose an action", &COMMANDS.map(String::from));
                    if GetWindowLongPtrW(h, GWLP_USERDATA) != p as isize {
                        return;
                    }
                    if action == 0 {
                        continue;
                    }
                    b.actions[choice - 2] = action - 1;
                }
                15 => b = Bindings::default(),
                _ => return,
            }
            if !(*p).private_window {
                let mut cfg =
                    crate::app::config::NexoraConfig::load_or_default(&paths.app_data_dir);
                cfg.bindings = b;
                if cfg.save(&paths.app_data_dir).is_err() {
                    Self::choose(h, "Cannot save shortcuts", &[]);
                    return;
                }
            }
            (*p).bindings = b;
        }
    }
}
