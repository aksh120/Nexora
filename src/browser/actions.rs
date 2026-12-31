use super::*;
impl HostWindow {
    pub(super) unsafe fn page_actions(h: HWND, p: *mut WindowContext) {
        let Some((id, url, private, muted)) = (*p)
            .tab_manager
            .borrow()
            .get_active_tab()
            .map(|t| (t.id, t.url.clone(), t.is_private, t.is_muted))
        else {
            return;
        };
        let public = !private && crate::app::application::valid_launch_url(&url);
        let mut rows = vec![
            "Reload page".into(),
            if muted {
                "Unmute tab".into()
            } else {
                "Mute tab".into()
            },
            "Media controls".into(),
            "Picture in picture".into(),
            "Search tabs".into(),
        ];
        if public {
            rows.extend([
                "Save to reading list".to_owned(),
                "Open in split view".into(),
                "Website permissions".into(),
                "Choose website engine".into(),
                "Page add-ons".into(),
            ]);
        }
        let choice = Self::picker(
            h,
            "Page actions",
            &rows,
            "\u{e774}",
            &[
                "\u{e72c}", "\u{e767}", "\u{e768}", "\u{e8a7}", "\u{e721}", "\u{e734}", "\u{e89f}",
                "\u{e72e}", "\u{e950}", "\u{e74c}",
            ],
            &[4, 5, 7],
        );
        if GetWindowLongPtrW(h, GWLP_USERDATA) != p as isize
            || !(*p)
                .tab_manager
                .borrow()
                .get_active_tab()
                .is_some_and(|t| t.id == id && t.url == url)
        {
            return;
        }
        match choice {
            1 => Self::action_reload(h, p),
            2 => Self::mute_id(h, p, id),
            3 => Self::media_controls(h, p),
            4 => {
                if let Some(e) = &(*p).webview {
                    let _ = e.trigger_pip();
                }
            }
            5 => {
                let _ = tools::palette::open(h);
            }
            6 if public => {
                (*p).library.saved.retain(|u| u != &url);
                (*p).library.saved.insert(0, url);
                (*p).library.saved.truncate(50);
                (*p).save_library();
            }
            7 if public => {
                let _ = tools::workspace::split(h, p, &url);
            }
            8 if public => Self::permission_center(h, p),
            9 if public => Self::engines(h, p),
            10 if public => Self::addons(h, p),
            _ => {}
        }
    }
}
