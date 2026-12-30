use super::*;
impl HostWindow {
    pub(super) unsafe fn customize(hwnd: HWND, ptr: *mut WindowContext) {
        let Ok(paths) = crate::app::application::ApplicationPaths::resolve() else {
            return;
        };
        let themes = [
            "Follow Settings",
            "Nexora Original",
            "Midnight",
            "OLED Black",
            "Carbon",
            "Arctic",
            "Forest",
            "Amethyst",
        ];
        loop {
            let mut a = (*ptr).layout.appearance;
            let state = |slot: i32| {
                if a.hidden & (1u8 << slot) == 0 {
                    "Shown"
                } else {
                    "Hidden"
                }
            };
            let rows = [
                format!(
                    "Toolbar theme\t{}",
                    themes.get(a.palette as usize).unwrap_or(&"Default")
                ),
                format!("Downloads\t{}", state(3)),
                format!("Private window\t{}", state(2)),
                format!("Task Manager\t{}", state(1)),
                "Reverse button order".into(),
                format!(
                    "Button spacing\t{}",
                    if a.compact { "Compact" } else { "Regular" }
                ),
                "Reset toolbar".into(),
            ];
            let n = Self::picker(
                hwnd,
                "Customize browser",
                &rows,
                "\u{e790}",
                &[
                    "\u{e790}", "\u{e896}", "\u{e72e}", "\u{e9d9}", "\u{e8ab}", "\u{e7f8}",
                    "\u{e777}",
                ],
                &[1, 4, 6],
            );
            match n {
                1 => {
                    let choice = Self::choose(hwnd, "Toolbar theme", &themes.map(String::from));
                    if choice == 0 {
                        continue;
                    }
                    a.palette = (choice - 1) as u8;
                }
                2..=4 => a.hidden ^= 1 << (4 - n),
                5 => a.reverse = !a.reverse,
                6 => a.compact = !a.compact,
                7 => a = Default::default(),
                _ => return,
            }
            if GetWindowLongPtrW(hwnd, GWLP_USERDATA) != ptr as isize {
                return;
            }
            let mut cfg = crate::app::config::NexoraConfig::load_or_default(&paths.app_data_dir);
            cfg.appearance = a;
            if !(*ptr).private_window && cfg.save(&paths.app_data_dir).is_err() {
                Self::choose(hwnd, "Unable to save toolbar", &[]);
                return;
            }
            let base = if crate::ui::design_system::DesignTokens::is_dark_for_theme(cfg.theme) {
                ThemePalette::dark()
            } else {
                ThemePalette::light()
            };
            (*ptr).layout.appearance = a;
            (*ptr).apply_theme(hwnd, a.apply(base));
            (*ptr).relayout(hwnd, false);
        }
    }
}
