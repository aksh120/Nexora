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

impl HostWindow {
    pub(super) unsafe fn tab_layout(h: HWND, p: *mut WindowContext) {
        use crate::ui::TabOrientation::*;
        let n = Self::choose(
            h,
            "Tab layout",
            &[
                "Horizontal",
                "Vertical · compact",
                "Vertical · regular",
                "Vertical · wide",
                "Auto-hide vertical tabs",
                "Group similar sites into islands",
                "Dissolve site islands",
            ]
            .map(String::from),
        );
        if n == 0 {
            return;
        }
        if n >= 6 {
            (*p).tab_manager.borrow_mut().islands(n == 6);
            (*p).layout.vertical_offset = 0;
            (*p).invalidate_chrome(h);
            return;
        }
        (*p).layout.vertical_offset = 0;
        (*p).layout.orientation = if n == 1 {
            Horizontal
        } else {
            Vertical { collapsed: n == 5 }
        };
        (*p).layout.appearance.auto_hide = n == 5;
        (*p).layout.appearance.rail_width = match n {
            2 => 180,
            4 => 320,
            _ => 240,
        };
        if !(*p).private_window {
            if let Ok(paths) = crate::app::application::ApplicationPaths::resolve() {
                let mut cfg =
                    crate::app::config::NexoraConfig::load_or_default(&paths.app_data_dir);
                cfg.vertical_tabs = n != 1;
                cfg.vertical_tabs_collapsed = n == 5;
                cfg.appearance = (*p).layout.appearance;
                let _ = cfg.save(&paths.app_data_dir);
            }
        }
        (*p).relayout(h, true);
    }
}
