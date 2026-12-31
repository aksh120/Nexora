use super::*;
#[derive(Debug, Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct Bindings {
    pub actions: [usize; 13],
    pub gestures: bool,
}
impl Default for Bindings {
    fn default() -> Self {
        Self {
            actions: [0, 0, 0, 0, 0, 0, 0, 0, 0, 9, 10, 11, 7],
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
            rows.push("Draw a circle · Reopen closed tab".into());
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
pub(super) fn circle(points: &[(i32, i32)]) -> bool {
    if points.len() < 9 {
        return false;
    }
    let (mut left, mut top) = points[0];
    let (mut right, mut bottom) = (left, top);
    for &(x, y) in points {
        left = left.min(x);
        right = right.max(x);
        top = top.min(y);
        bottom = bottom.max(y)
    }
    let w = right - left;
    let h = bottom - top;
    if w.min(h) < 40 || w.max(h) > w.min(h) * 2 {
        return false;
    }
    let end = points[points.len() - 1];
    if (points[0].0 - end.0).abs().max((points[0].1 - end.1).abs()) > w.min(h) / 2 {
        return false;
    }
    let area: i64 = points
        .iter()
        .zip(points.iter().cycle().skip(1))
        .map(|(&(x, y), &(xx, yy))| x as i64 * yy as i64 - y as i64 * xx as i64)
        .sum();
    let bbox = w as i64 * h as i64;
    area.abs() > bbox && area.abs() < bbox * 2
}
#[test]
fn loop_vs_line() {
    let shape = [
        (10, 0),
        (40, 0),
        (60, 20),
        (60, 40),
        (40, 60),
        (20, 60),
        (0, 40),
        (0, 20),
        (10, 0),
    ];
    assert!(circle(&shape));
    assert!(!circle(&[(12, 0); 12]));
    assert!(!circle(&[(0, 0), (60, 0)]))
}
