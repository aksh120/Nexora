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
            "AMOLED Black",
            "Carbon",
            "Arctic",
            "Forest",
            "Amethyst",
        ];
        loop {
            if GetWindowLongPtrW(hwnd, GWLP_USERDATA) != ptr as isize {
                return;
            }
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
                    if a.compact {
                        "Compact"
                    } else if a.comfortable {
                        "Comfortable"
                    } else {
                        "Standard"
                    }
                ),
                "Reset toolbar".into(),
                format!(
                    "Accent color\t{}",
                    a.accent
                        .map(|[r, g, b]| format!("#{r:02X}{g:02X}{b:02X}"))
                        .unwrap_or_else(|| "Theme".into())
                ),
                format!(
                    "Tab corners\t{}",
                    match a.corners {
                        1 => "Square",
                        2 => "Pill",
                        _ => "Rounded",
                    }
                ),
                "Keyboard shortcuts".into(),
                format!("Center address field\t{}",if a.centered{"On"}else{"Off"}),
            ];
            let n = Self::picker(
                hwnd,
                "Customize browser",
                &rows,
                "\u{e790}",
                &[
                    "\u{e790}", "\u{e896}", "\u{e72e}", "\u{e9d9}", "\u{e8ab}", "\u{e7f8}",
                    "\u{e777}", "\u{e790}", "\u{e8a9}", "\u{e765}",
                ],
                &[1, 4, 6, 7, 9],
            );
            if GetWindowLongPtrW(hwnd, GWLP_USERDATA) != ptr as isize {
                return;
            }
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
                11=>a.centered=!a.centered,

                6 => {
                    let choice = Self::choose(
                        hwnd,
                        "Button spacing",
                        &["Compact".into(), "Standard".into(), "Comfortable".into()],
                    );
                    if choice == 0 {
                        continue;
                    }
                    a.compact = choice == 1;
                    a.comfortable = choice == 3;
                }
                8 => {
                    use windows::Win32::Foundation::COLORREF;
                    use windows::Win32::UI::Controls::Dialogs::{
                        ChooseColorW, CC_FULLOPEN, CC_RGBINIT, CHOOSECOLORW,
                    };
                    let choice = Self::choose(
                        hwnd,
                        "Accent color",
                        &["Use theme color".into(), "Choose a color...".into()],
                    );
                    if GetWindowLongPtrW(hwnd, GWLP_USERDATA) != ptr as isize {
                        return;
                    }
                    if choice == 1 {
                        a.accent = None;
                    } else if choice == 2 {
                        let mut swatches = [COLORREF(0xffffff); 16];
                        let [r, g, b] = a.accent.unwrap_or([230, 28, 78]);
                        let mut picker = CHOOSECOLORW {
                            lStructSize: std::mem::size_of::<CHOOSECOLORW>() as u32,
                            hwndOwner: hwnd,
                            rgbResult: COLORREF(u32::from_le_bytes([r, g, b, 0])),
                            lpCustColors: swatches.as_mut_ptr(),
                            Flags: CC_FULLOPEN | CC_RGBINIT,
                            ..Default::default()
                        };
                        let chosen = ChooseColorW(&mut picker).as_bool();
                        if GetWindowLongPtrW(hwnd, GWLP_USERDATA) != ptr as isize {
                            return;
                        }
                        if !chosen {
                            continue;
                        }
                        let [r, g, b, _] = picker.rgbResult.0.to_le_bytes();
                        a.accent = Some([r, g, b]);
                    } else {
                        continue;
                    }
                }
                9 => {
                    let choice = Self::choose(
                        hwnd,
                        "Horizontal tab corners",
                        &["Rounded".into(), "Square".into(), "Pill".into()],
                    );
                    if choice == 0 {
                        continue;
                    }
                    a.corners = (choice - 1) as u8;
                }
                10 => {
                    Self::bindings_menu(hwnd, ptr);
                    return;
                }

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
