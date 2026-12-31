use super::*;
use crate::app::{application::ApplicationPaths, config::NexoraConfig};
use windows::Win32::Graphics::Gdi::{DT_CENTER, DT_LEFT, HDC};
#[derive(Debug, Default, Clone, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Library {
    pub enabled: bool,
    pub notes: Vec<String>,
    pub saved: Vec<String>,
    pub apps:Vec<String>,
}
const ACTIONS: &[(&str, &str)] = &[
    ("\u{e711}", "Close sidebar"),
    ("\u{e721}", "Search tabs"),
    ("\u{e9d9}", "Task Manager"),
    ("\u{e896}", "Downloads"),
    ("\u{e948}", "Calculator"),
    ("\u{e787}", "Calendar"),
    ("\u{e734}", "Bookmarks"),
    ("\u{e81c}", "History"),
    ("\u{e8f1}", "Workspaces"),
    ("\u{e768}", "Media sidebar"),
    ("\u{e70b}", "Notes"),
    ("\u{e718}", "Reading list & pins"),
    ("\u{e774}","Web apps"),
];
impl WindowContext {
    pub(super) fn tools_width(&self) -> i32 {
        if self.media_sidebar && !self.private_window && !self.fullscreen.is_fullscreen(){
            return (self.layout.window_width-self.layout.vertical_sidebar_width()-100).clamp(200,282)
        }
        if self.fullscreen.is_fullscreen() || !self.library.enabled {
            return 0;
        }
        if self.layout.window_width - self.layout.vertical_sidebar_width() < 740 {
            44
        } else {
            190
        }
    }
    fn tool_height(&self) -> i32 {
        let n = if self.private_window {
            6
        } else {
            ACTIONS.len() as i32
        };
        ((self.layout.window_height - self.layout.toolbar_y() - 48) / n).clamp(17, 38)
    }
    pub(super) unsafe fn draw_tools(&self, dc: HDC) {
        let w = self.tools_width();
        if w == 0 {
            return;
        }
        let c = surface::colors(self.theme.is_dark);
        let x = self.layout.window_width - w;
        let y = self.layout.toolbar_y() + 40;
        let rh = self.tool_height();
        surface::fill(
            dc,
            surface::rect(x, y, w, self.layout.window_height - y),
            c.bg,
            0,
        );
        surface::fill(
            dc,
            surface::rect(x, y, 1, self.layout.window_height - y),
            c.line,
            0,
        );
        if self.media_sidebar && !self.private_window {return self.draw_media(dc,x,y+4)}
        for (i, (icon, label)) in ACTIONS.iter().enumerate().take(if self.private_window {
            6
        } else {
            ACTIONS.len()
        }) {
            let top = y + 4 + i as i32 * rh;
            if self.rail_hover == Some(i) {
                surface::fill(dc, surface::rect(x + 4, top, w - 8, rh - 1), c.selected, 6)
            }
            surface::text(
                dc,
                surface::rect(x + 5, top, 34, rh),
                icon,
                c.accent,
                14,
                0,
                DT_CENTER,
            );
            if w > 50 {
                surface::text(
                    dc,
                    surface::rect(x + 40, top, w - 46, rh),
                    label,
                    c.text,
                    14,
                    400,
                    DT_LEFT,
                )
            }
        }
    }
    pub(super) fn tool_at(&self, x: i32, y: i32) -> Option<usize> {
        let top = self.layout.toolbar_y() + 44;
        if self.tools_width() == 0 || x < self.layout.window_width - self.tools_width() || y < top {
            return None;
        }
        if self.media_sidebar && !self.private_window {
            return self.media_hits.borrow().iter().find(|(_,r)|x>=r.left && x<r.right && y>=r.top && y<r.bottom).map(|(key,_)|*key);
        }
        let i = ((y - top) / self.tool_height()) as usize;
        (i < if self.private_window {
            6
        } else {
            ACTIONS.len()
        })
        .then_some(i)
    }
    pub(super) fn save_library(&self) {
        if self.private_window {
            return;
        }
        if let Ok(paths) = ApplicationPaths::resolve() {
            let mut cfg = NexoraConfig::load_or_default(&paths.app_data_dir);
            cfg.library = self.library.clone();
            let _ = cfg.save(&paths.app_data_dir);
        }
    }
}
impl HostWindow {
    pub(super) unsafe fn toggle_tools(h: HWND, p: *mut WindowContext) {
        if (*p).media_sidebar {return Self::toggle_media_sidebar(h,p)}
        (*p).library.enabled = !(*p).library.enabled;
        (*p).save_library();
        (*p).relayout(h, false);
    }
    pub(super) unsafe fn rail_input(h: HWND, p: *mut WindowContext, s: &str) -> bool {
        if let Some(ans)=crate::navigation::smart::answer(s){Self::choose(h,&format!("Result · {ans}"),&[]);return true}
        if let Some(q)=s.strip_prefix(":history "){local_ai::menu(h,p,Some(q));return true}
        if let Some(name)=s.strip_prefix(":profile "){
            Self::launch_profile(h,p,name.trim());
            return true
        }
        if let Some(text) = s.strip_prefix(":note ") {
            if !(*p).private_window && !text.trim().is_empty() {
                (*p).library
                    .notes
                    .insert(0, text.trim().chars().take(300).collect());
                (*p).library.notes.truncate(50);
                (*p).save_library();
            }
        } else if let Some(expr) = s.strip_prefix(":calc ") {
            let mut tokens = expr.split_whitespace();
            let result = (|| {
                let a = tokens.next()?.parse::<f64>().ok()?;
                let op = tokens.next()?;
                let b = tokens.next()?.parse::<f64>().ok()?;
                let v = match op {
                    "+" => a + b,
                    "-" => a - b,
                    "*" => a * b,
                    "/" if b != 0.0 => a / b,
                    _ => return None,
                };
                (tokens.next().is_none() && v.is_finite()).then_some(v)
            })();
            Self::choose(
                h,
                &result
                    .map(|n| format!("Result · {n}"))
                    .unwrap_or_else(|| "Use two numbers and +, -, * or / with spaces".into()),
                &[],
            );
        } else {
            return false;
        }
        if let Some(c) = &(*p).chrome {
            if let Some(t) = (*p).tab_manager.borrow().get_active_tab() {
                c.set_omnibox_text(&t.url)
            }
        }
        true
    }
    pub(super) unsafe fn rail_action(h: HWND, p: *mut WindowContext, n: usize) {
        if (*p).media_sidebar && !(*p).private_window {return Self::media_action(h,p,n)}
        Self::library_menu(h,p,n);
    }
    pub(super) unsafe fn library_menu(h:HWND,p:*mut WindowContext,n:usize){
        let input = |s: &str| {
            if let Some(c) = &(*p).chrome {
                let _ = SetFocus(c.hwnd_omnibox);
                c.set_omnibox_text(s);
                SendMessageW(c.hwnd_omnibox, EM_SETSEL, WPARAM(6), LPARAM(-1));
            }
        };
        match n {
            0 => Self::toggle_tools(h, p),
            1 => {
                let _ = tools::palette::open(h);
            }
            2 => Self::tasks(h, p),
            3 => Self::open_tab_at(h, p, (*p).private_window, "nexora://downloads".into()),
            4 => input(":calc 12 * 8"),
            5 => {
                let today = windows::Win32::System::SystemInformation::GetLocalTime();
                let year = today.wYear;
                let month = today.wMonth;
                let days = match month {
                    2 if year % 400 == 0 || year % 4 == 0 && year % 100 != 0 => 29,
                    2 => 28,
                    4 | 6 | 9 | 11 => 30,
                    _ => 31,
                };
                let first = (today.wDayOfWeek + 35 - (today.wDay - 1)) % 7;
                let mut grid = String::from("Su  Mo  Tu  We  Th  Fr  Sa\n");
                grid.push_str(&"    ".repeat(first as usize));
                for day in 1..=days {
                    grid.push_str(&format!("{day:>2}  "));
                    if (first + day) % 7 == 0 {
                        grid.push('\n')
                    }
                }
                use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_OK};
                MessageBoxW(
                    h,
                    &windows::core::HSTRING::from(grid),
                    &windows::core::HSTRING::from(format!(
                        "Today · {year}-{month:02}-{:02}",
                        today.wDay
                    )),
                    MB_OK,
                );
            }
            6 | 7 => {
                let Ok(db) = crate::storage::db::shared_db() else {
                    return;
                };
                let urls: Vec<String> = if n == 6 {
                    crate::storage::BookmarkManager::new(db)
                        .get_all()
                        .unwrap_or_default()
                        .into_iter()
                        .filter(|b| !b.is_folder)
                        .map(|b| b.url)
                        .collect()
                } else {
                    crate::storage::history::HistoryManager::new(db)
                        .get_recent(20)
                        .unwrap_or_default()
                        .into_iter()
                        .map(|b| b.url)
                        .collect()
                };
                let mut labels = vec![if n == 6 {
                    "All bookmarks".into()
                } else {
                    "All history".into()
                }];
                labels.extend(urls.iter().take(20).map(|s| tools::menu_text(s)));
                let index = Self::choose(h, ACTIONS[n].1, &labels);
                if index == 1 {
                    Self::open_tab_at(
                        h,
                        p,
                        false,
                        if n == 6 {
                            "nexora://bookmarks"
                        } else {
                            "nexora://history"
                        }
                        .into(),
                    )
                } else if let Some(url) = urls
                    .get(index.wrapping_sub(2))
                    .filter(|s| crate::app::application::valid_launch_url(s))
                {
                    Self::open_tab_at(h, p, false, url.clone())
                }
            }
            8 => Self::workspaces(h, p),
            9 => Self::toggle_media_sidebar(h, p),
            12 if !(*p).private_window=>{
                let mut sites=["https://web.whatsapp.com/","https://discord.com/app","https://open.spotify.com/","https://web.telegram.org/","https://mail.google.com/","https://calendar.google.com/"].map(String::from).to_vec();
                sites.extend((*p).library.apps.clone());
                let mut rows=vec!["Pin current address".to_string()];
                rows.extend(sites.iter().map(|s|s.chars().take(66).collect::<String>()));
                let choice=Self::choose(h,"Sidebar web apps",&rows);
                if GetWindowLongPtrW(h,GWLP_USERDATA)!=p as isize{return}
                if choice==1{
                    let address=(*p).tab_manager.borrow().get_active_tab().filter(|t|!t.is_private).map(|t|t.url.clone());
                    if let Some(url)=address.filter(|s|crate::app::application::valid_launch_url(s)&&url::Url::parse(s).is_ok_and(|u|u.username().is_empty()&&u.password().is_none())){
                        (*p).library.apps.retain(|v|v!=&url);
                        (*p).library.apps.insert(0,url);
                        (*p).library.apps.truncate(20);(*p).save_library();
                    }
                }else if let Some(site)=sites.get(choice.wrapping_sub(2)).filter(|s|crate::app::application::valid_launch_url(s)){
                    let mut opts=vec!["Open in tab".into(),"Open beside current page".into()];
                    if choice>=8{opts.push("Unpin".into())}
                    let open=Self::choose(h,"Open web app",&opts);
                    if GetWindowLongPtrW(h,GWLP_USERDATA)!=p as isize{return}
                    match open{
                     1=>Self::open_tab_at(h,p,false,site.clone()),
                     2=>{let _=tools::workspace::split(h,p,site);},
                     3=>{(*p).library.apps.retain(|s|s!=site);(*p).save_library();},
                     _=>{}
                    }
                }
            }
            10 | 11 => {
                let notes = n == 10;
                let mut items = vec![if notes {
                    "Add a note".into()
                } else {
                    "Save current page".into()
                }];
                let list = if notes {
                    (*p).library.notes.clone()
                } else {
                    (*p).library.saved.clone()
                };
                items.extend(list.iter().map(|s| tools::menu_text(s)));
                let k = Self::choose(h, ACTIONS[n].1, &items);
                if k == 1 {
                    if notes {
                        input(":note ");
                        return;
                    }
                    let url = (*p)
                        .tab_manager
                        .borrow()
                        .get_active_tab()
                        .map(|t| t.url.clone())
                        .unwrap_or_default();
                    if crate::app::application::valid_launch_url(&url) {
                        (*p).library.saved.retain(|s| s != &url);
                        (*p).library.saved.insert(0, url);
                        (*p).library.saved.truncate(50);
                    }
                } else if let Some(item) = list.get(k.wrapping_sub(2)) {
                    match Self::choose(
                        h,
                        item,
                        &[
                            if notes { "Copy to new note" } else { "Open" }.into(),
                            "Remove".into(),
                        ],
                    ) {
                        1 if !notes && crate::app::application::valid_launch_url(item) => {
                            Self::open_tab_at(h, p, false, item.clone());
                            return;
                        }
                        1 if notes => {
                            input(&format!(":note {item}"));
                            return;
                        }
                        2 => {
                            let v = if notes {
                                &mut (*p).library.notes
                            } else {
                                &mut (*p).library.saved
                            };
                            v.retain(|s| s != item);
                        }
                        _ => return,
                    }
                }
                (*p).save_library();
            }
            _ => {}
        }
    }
}

impl WindowContext {
    fn media_capacity(&self) -> usize {
        ((self.layout.window_height - self.layout.toolbar_y() - 128) / 76).max(1) as usize
    }
    fn media_rows(&self) -> Vec<(usize, String, bool, bool, bool)> {
        let Ok(tabs) = self.tab_manager.try_borrow() else {
            return Vec::new();
        };
        let active = tabs.get_active_tab().map(|t| t.id);
        let mut rows: Vec<_> = tabs
            .tabs()
            .iter()
            .filter(|t| !t.is_private && !t.is_suspended() && !t.url.starts_with("nexora://"))
            .map(|t| {
                (
                    t.id,
                    t.title.chars().take(60).collect::<String>(),
                    t.media_active || t.is_playing_audio,
                    t.is_muted,
                    Some(t.id) == active,
                )
            })
            .collect();
        rows.sort_by_key(|r| !r.2);
        rows
    }
    fn media_buttons(&self) -> Vec<(usize, i32, i32, i32, String)> {
        let rows = self.media_rows();
        let count = self.media_capacity();
        let pages = rows.len().div_ceil(count).max(1);
        let page = self.media_page.min(pages - 1);
        let w = self.tools_width();
        let mut buttons = vec![
            (100, 6, 0, w - 68, format!("Media   {}/{}", page + 1, pages)),
            (101, w - 62, 0, 56, "Close".into()),
            (102, 6, 36, w / 3 - 6, "Prev".into()),
            (103, w / 3, 36, w / 3, "Next".into()),
            (104, w * 2 / 3, 36, w / 3 - 6, "Center".into()),
        ];
        if rows.is_empty() {
            buttons.push((100, 6, 76, w - 12, "No open web tabs".into()))
        }
        for (i, (id, title, playing, muted, active)) in
            rows.into_iter().skip(page * count).take(count).enumerate()
        {
            let y = 74 + i as i32 * 76;
            let key = 200 + id * 8;
            buttons.push((
                key,
                6,
                y,
                w - 12,
                format!(
                    "{}{}{}",
                    if active { "• " } else { "" },
                    if playing { "▶ " } else { "" },
                    title
                ),
            ));
            for (j, label) in [
                "Play",
                "Pause",
                if muted { "Unmute" } else { "Mute" },
                "Tools",
            ]
            .iter()
            .enumerate()
            {
                buttons.push((
                    key + j + 1,
                    4 + j as i32 * ((w - 8) / 4),
                    y + 33,
                    (w - 8) / 4 - 1,
                    label.to_string(),
                ));
            }
        }
        buttons
    }
    unsafe fn draw_media(&self, dc: HDC, x: i32, y: i32) {
        let c = surface::colors(self.theme.is_dark);
        let mut hitboxes = self.media_hits.borrow_mut();
        hitboxes.clear();
        for (key, left, top, w, text) in self.media_buttons() {
            let rect = surface::rect(x + left, y + top, w, 31);
            hitboxes.push((key, rect));
            if self.rail_hover == Some(key) {
                surface::fill(dc, rect, c.selected, 5)
            }
            let title = key == 100 || (key >= 200 && key % 8 == 0);
            surface::text(
                dc,
                rect,
                &text,
                if title { c.text } else { c.accent },
                if title { 14 } else { 12 },
                if title { 600 } else { 400 },
                if title { DT_LEFT } else { DT_CENTER },
            );
        }
    }
}
impl HostWindow {
    pub(super) unsafe fn toggle_media_sidebar(h: HWND, p: *mut WindowContext) {
        if (*p).private_window {
            return;
        }
        (*p).media_sidebar = !(*p).media_sidebar;
        (*p).media_page = 0;
        (*p).media_hits.borrow_mut().clear();
        (*p).rail_hover = None;
        if (*p).media_sidebar {
            let _ = SetTimer(h, 1004, 1500, None);
        } else {
            let _ = KillTimer(h, 1004);
        }
        (*p).relayout(h, false);
    }
    unsafe fn media_action(h: HWND, p: *mut WindowContext, n: usize) {
        match n {
            101 => Self::toggle_media_sidebar(h, p),
            102 | 103 => {
                let last = (*p)
                    .media_rows()
                    .len()
                    .div_ceil((*p).media_capacity())
                    .saturating_sub(1);
                let page = (*p).media_page.min(last);
                (*p).media_page = if n == 102 {
                    page.saturating_sub(1)
                } else {
                    (page + 1).min(last)
                };
                let _ = InvalidateRect(h, None, false);
            }
            104 => Self::media_controls(h, p),
            200.. => {
                let id = (n - 200) / 8;
                if !(*p).media_rows().iter().any(|row| row.0 == id) {
                    return;
                }
                match n % 8 {
                    0 => Self::select_tab(h, p, id),
                    3 => Self::mute_id(h, p, id),
                    action => {
                        let Some(engine) = (*p).webview.clone() else {
                            return;
                        };
                        if action == 4 {
                            if (*p).private_window||(*p).tab_manager.borrow().get_tab(id).is_none_or(|t|t.is_private){return}
                            Self::select_tab(h, p, id);
                            let _ = engine.execute_script_tab(id, include_str!("media_center.js"));
                        } else {
                            let cmd = if action == 1 { "play" } else { "pause" };
                            let script =
                                format!("({})('{}');", include_str!("media_control.js"), cmd);
                            let _ = engine.execute_script_tab(id, &script);
                        }
                    }
                }
            }
            _ => {}
        }
    }
}
