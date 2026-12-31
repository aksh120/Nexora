use super::*;
use std::{collections::HashMap, time::Instant};
use windows::core::{w, HSTRING};
use windows::Win32::UI::WindowsAndMessaging::*;
struct TreeSample {
    renderers: HashMap<u32, String>,
    memory: (usize, usize, usize, Option<usize>),
    cpu: String,
}
struct Monitor {
    sort:Option<usize>,reverse:bool,
    samples:std::collections::VecDeque<[usize;2]>,
    status: HWND,
    filter: HWND,
    colors: Colors,
    brush: HBRUSH,
    edit_brush: HBRUSH,
    request: std::sync::mpsc::SyncSender<Vec<u32>>,
    response: std::sync::mpsc::Receiver<TreeSample>,
    sample: Option<TreeSample>,
    owner: HWND,
    list: HWND,
    info: HWND,
    ids: Vec<usize>,
}
fn percent(old: Option<u64>, new: u64, seconds: f64, cores: usize) -> String {
    match old.and_then(|o| new.checked_sub(o)) {
        Some(delta) if seconds > 0.0 && cores > 0 => format!(
            "{:.1}%",
            (delta as f64 / 1e5 / seconds / cores as f64).min(100.0)
        ),
        _ => "…".into(),
    }
}
#[test]
fn cpu_sample() {
    assert_eq!(percent(Some(100), 5000100, 2., 1), "25.0%");
    assert_eq!(percent(Some(10), 1, 1., 1), "…");
    assert_eq!(percent(Some(0), 20_000_000, 1., 4), "50.0%");
}

impl Monitor {
    unsafe fn selected(&self) -> Option<usize> {
        self.ids
            .get(SendMessageW(self.list, LB_GETCURSEL, WPARAM(0), LPARAM(0)).0 as usize)
            .copied()
    }
    unsafe fn refresh(&mut self, ptr: *mut WindowContext) {
        let query = label(self.filter).to_lowercase();
        while let Ok(sample) = self.response.try_recv() {
            if self.samples.len()>=42{self.samples.pop_front();}
            self.samples.push_back([sample.cpu.trim_end_matches('%').parse::<f32>().unwrap_or(0.) as usize,(sample.memory.0+sample.memory.1)>>20]);
            self.sample = Some(sample);
        }
        let mut pids = vec![];
        let (host, child, num, p) = self.sample.as_ref().map(|s| s.memory).unwrap_or_default();
        let total = self.sample.as_ref().map(|s| s.cpu.as_str()).unwrap_or("…");
        let private = p
            .map(|x| format!("{} MiB", x >> 20))
            .unwrap_or("unavailable".into());
        let id = (*ptr).tab_manager.borrow().active_tab_id();
        let tabs = (*ptr).tab_manager.borrow().tabs().to_vec();
        let engine = (*ptr).webview.as_deref();
        let mut rows = Vec::new();
        for tab in tabs
            .iter()
            .filter(|t| t.is_private == (*ptr).private_window)
        {
            let n = tab.id;
            let pid = match engine {
                Some(BrowserEngine::Servo(s)) => s.tab_pid(n),
                Some(BrowserEngine::Ultralight(u)) => u.media.get().and_then(|s| s.tab_pid(n)),
                _ => None,
            };
            let cost = pid
                .map(|pid| {
                    pids.push(pid);
                    self.sample
                        .as_ref()
                        .and_then(|s| s.renderers.get(&pid))
                        .cloned()
                        .unwrap_or_else(|| format!("PID {pid}\t…\t…"))
                })
                .unwrap_or_else(|| {
                    if engine.is_some_and(|e| e.has_tab_view(n)) {
                        "Shared process\tShared\tShared".into()
                    } else {
                        "No process assigned\t—\t—".into()
                    }
                });
            let playing = tab.media_active || tab.is_playing_audio;
            let state = if tab.is_suspended() {
                if engine.is_some_and(|e| e.has_tab_view(n)) {
                    "Sleeping"
                } else {
                    "Discarded"
                }
            } else if id == Some(n) {
                "Active"
            } else if tab.is_pinned {
                "Pinned"
            } else if playing {
                "Playback"
            } else if engine.is_some_and(|e| e.protects_background_work(n)) {
                "Draft or protected work"
            } else {
                "Warm"
            };
            let sound = match (playing, tab.is_muted) {
                (true, true) => "Playing muted",
                (false, true) => "Muted",
                (true, false) => "Playing",
                _ => "",
            };
            let title = menu_text(&tab.title);
            let title = if title.is_empty() {
                "New tab"
            } else {
                title.as_str()
            };
            let network=tab.page_metrics.map(|(_,_,bytes)|format!(" · {} KiB loaded",bytes/1024)).unwrap_or_default();
            let (process, metrics) = cost.split_once('\t').unwrap_or(("", "—\t—"));
            let row = format!(
                "{title}\tTab {n}{network} · {process}\t{state} {sound}\t{}\t{metrics}",
                (*ptr).engine_label(n)
            );
            if row.to_lowercase().contains(&query) || tab.url.to_lowercase().contains(&query) {
                rows.push((n, row));
            }
        }
        if let Some(col)=self.sort{
            rows.sort_by_cached_key(|(_,row)|{
                let value=row.split('\t').nth([0,2,3,4,5][col]).unwrap_or("");
                if col<3{(0,value.to_lowercase())}else{
                    let number=value.trim_end_matches('%').split_whitespace().next().and_then(|n|n.parse::<f32>().ok()).unwrap_or(-1.);
                    ((number*100.)as i64,String::new())
                }
            });
            if self.reverse{rows.reverse()}
        }
        let _ = self.request.try_send(pids);

        let summary=format!("{total}\t{} MiB\t{}\t{:?} mode  ·  {private} private memory  ·  Shared tabs use the same process. Its memory is counted once.", (host+child)>>20,num+1,(*ptr).profile);
        if self.sample.is_some() {
            let _ = SetWindowTextW(self.info, &HSTRING::from(summary));
        }
        let chosen = self.selected().or(id);
        let send = |m, w, l| SendMessageW(self.list, m, WPARAM(w), LPARAM(l)).0;
        let top = send(LB_GETTOPINDEX, 0, 0);
        send(WM_SETREDRAW, 0, 0);
        send(LB_RESETCONTENT, 0, 0);
        self.ids.clear();
        for (n, label) in rows {
            let text = HSTRING::from(label);
            if send(LB_ADDSTRING, 0, text.as_ptr() as isize) >= 0 {
                self.ids.push(n);
            }
        }
        if let Some(i) = self
            .ids
            .iter()
            .position(|n| Some(*n) == chosen)
            .or_else(|| (!self.ids.is_empty()).then_some(0))
        {
            send(LB_SETCURSEL, i, 0);
        }
        send(LB_SETTOPINDEX, top as usize, 0);
        send(WM_SETREDRAW, 1, 0);
        let _ = InvalidateRect(self.list, None, true);
    }
}

fn tier(total:u64)->(usize,u64){
 match total>>30 {0..=5=>(2,45),6..=11=>(4,90),12..=23=>(6,150),_=>(10,210)}
}
#[test]
fn physical_memory_tiers(){for(gb,count)in[(4,2),(8,4),(16,6),(32,10)]{assert_eq!(tier(gb<<30).0,count)}}
pub(crate) fn budget(profile: Profile) -> (usize, u64) {
    let (_, n, s) = profile.policy(0);
    use crate::performance::MemoryPressureMonitor;
    let Ok(info) = MemoryPressureMonitor::query_system_memory() else { return (n, s) };
    let (n,s)=if profile==Profile::Balanced{tier(info.total_phys_bytes)}else{(n,s)};
    let pressure = Some(MemoryPressureMonitor::new().evaluate_pressure(&info));
    // Leave 1 GiB for other apps. The slot estimate is a soft ceiling.
    let slots = (info.avail_phys_bytes.saturating_sub(1 << 30) / (320 << 20)) as usize;
    let n = n.min(slots.saturating_add(1));
    if pressure.as_ref().is_some_and(|p| p.is_critical()) {
        (n.min(2), s.min(30))
    } else if pressure.is_some_and(|p| p.is_under_pressure()) {
        (n.min(4), s.min(60))
    } else {
        (n, s)
    }
}
unsafe extern "system" fn proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let raw = GetWindowLongPtrW(h, GWLP_USERDATA) as *mut Monitor;
    if msg == WM_MEASUREITEM && w.0 == 4 {
        (*(l.0 as *mut MEASUREITEMSTRUCT)).itemHeight = 51;
        return LRESULT(1);
    }
    if !raw.is_null() {
        match msg {
            WM_LBUTTONUP=>{
                let x=l.0&65535;let y=(l.0>>16)&65535;
                let owner=(*raw).owner;
                let ptr=GetWindowLongPtrW(owner,GWLP_USERDATA) as *mut WindowContext;
                if ptr.is_null(){return LRESULT(0)}
                if (178..206).contains(&y){
                    let key=[325,481,602,699].iter().filter(|&&cut|x>=cut).count();
                    (*raw).reverse=if (*raw).sort==Some(key){!(*raw).reverse}else{key>=3};
                    (*raw).sort=Some(key);
                }else if (572..834).contains(&x)&&(91..169).contains(&y){
                    if let Some(engine)=(*ptr).webview.clone(){
                        let ids=(*ptr).tab_manager.borrow().tabs().iter().filter(|t|!t.is_suspended()&&t.can_be_suspended()&&t.last_accessed.elapsed().as_secs()>=t.idle_grace_secs()).map(|t|t.id).collect::<Vec<_>>();
                        for id in ids{if !engine.protects_background_work(id)&&(*ptr).tab_manager.borrow_mut().suspend_tab(id){engine.suspend_tab_view(id);}}
                        let _=InvalidateRect(owner,None,false);
                    }
                }
                (*raw).refresh(ptr);return LRESULT(0)
            }
            WM_ERASEBKGND => return LRESULT(1),
            WM_PAINT => {
                paint(h, raw);
                return LRESULT(0);
            }
            WM_DRAWITEM => {
                draw(&*(l.0 as *const DRAWITEMSTRUCT), (*raw).colors);
                return LRESULT(1);
            }
            WM_CTLCOLORLISTBOX | WM_CTLCOLOREDIT => {
                let dc = HDC(w.0 as _);
                let c = (*raw).colors;
                SetTextColor(dc, rgb(c.text));
                SetBkColor(dc, rgb(if msg == WM_CTLCOLOREDIT { c.card } else { c.bg }));
                let brush = if msg == WM_CTLCOLOREDIT {
                    (*raw).edit_brush
                } else {
                    (*raw).brush
                };
                return LRESULT(brush.0 as isize);
            }
            WM_COMMAND if w.0 & 65535 == 4 => {
                if w.0 >> 16 == 2 {
                    let _ = PostMessageW(h, WM_COMMAND, WPARAM(1), LPARAM(0));
                }
                controls(h, raw);
                return LRESULT(0);
            }
            _ => {}
        }
        if msg == WM_NCDESTROY {
            SetWindowLongPtrW(h, GWLP_USERDATA, 0);
            let _ = DeleteObject((*raw).brush);
            let _ = DeleteObject((*raw).edit_brush);
            drop(Box::from_raw(raw));
        } else if msg == WM_TIMER || msg == WM_COMMAND {
            let owner = (*raw).owner;
            let ptr = GetWindowLongPtrW(owner, GWLP_USERDATA) as *mut WindowContext;
            if ptr.is_null() {
                return LRESULT(0);
            }
            if msg == WM_TIMER || (w.0 & 65535 == 5 && w.0 >> 16 == 0x300) {
                (*raw).refresh(ptr);
            } else if let Some(id) = (*raw).selected() {
                match w.0 & 65535 {
                    1 => HostWindow::select_tab(owner, ptr, id),
                    2 => HostWindow::mute_id(owner, ptr, id),
                    3 => {
                        if let Some(engine) = (*ptr).webview.as_ref() {
                            let can_sleep =
                                (*ptr).tab_manager.borrow().get_tab(id).is_some_and(|t| {
                                    t.is_private == (*ptr).private_window
                                        && !t.is_pinned
                                        && !t.media_active
                                        && !t.is_playing_audio
                                });
                            if can_sleep
                                && !engine.protects_background_work(id)
                                && (*ptr).tab_manager.borrow_mut().suspend_tab(id)
                            {
                                engine.suspend_tab_view(id);
                                let _ = InvalidateRect(owner, None, false);
                            } else {
                                controls(h, raw);
                                return LRESULT(0);
                            }
                        }
                    }
                    _ => return LRESULT(0),
                }
                if GetWindowLongPtrW(h, GWLP_USERDATA) != raw as isize {
                    return LRESULT(0);
                }
                (*raw).refresh(ptr);
            }
            controls(h, raw);
            return LRESULT(0);
        }
    }
    DefWindowProcW(h, msg, w, l)
}
pub(crate) unsafe fn open(owner: HWND) -> windows::core::Result<HWND> {
    let class = w!("NexoraTasks");
    let instance: HINSTANCE = GetModuleHandleW(None)?.into();
    let wc = WNDCLASSW {
        lpszClassName: class,
        hInstance: instance,
        lpfnWndProc: Some(proc),
        hCursor: LoadCursorW(None, IDC_ARROW)?,
        hbrBackground: HBRUSH(16 as _),
        ..Default::default()
    };
    RegisterClassW(&wc);
    let h = CreateWindowExW(
        WS_EX_TOOLWINDOW,
        class,
        w!("Nexora task manager"),
        WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN,
        CW_USEDEFAULT,
        CW_USEDEFAULT,
        880,
        620,
        owner,
        None,
        instance,
        None,
    )?;
    let child = |class: PCWSTR, text: PCWSTR, x, y, width, height, id, style: WINDOW_STYLE| {
        let c = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class,
            text,
            WS_VISIBLE | WS_CHILD | style,
            x,
            y,
            width,
            height,
            h,
            HMENU(id as _),
            instance,
            None,
        )?;
        use windows::Win32::Graphics::Gdi::{GetStockObject, DEFAULT_GUI_FONT};
        SendMessageW(
            c,
            WM_SETFONT,
            WPARAM(GetStockObject(DEFAULT_GUI_FONT).0 as usize),
            LPARAM(0),
        );
        Ok::<_, windows::core::Error>(c)
    };

    let parent = GetWindowLongPtrW(owner, GWLP_USERDATA) as *mut WindowContext;
    ThemePalette::apply_to_window(h, (*parent).theme.is_dark);
    let c = colors((*parent).theme.is_dark);
    let info = child(w!("STATIC"), w!(""), -100, 0, 0, 0, 9, WINDOW_STYLE(0))?;
    let status = child(w!("STATIC"), w!(""), -100, 0, 0, 0, 8, WINDOW_STYLE(0))?;
    let filter = child(
        w!("EDIT"),
        w!(""),
        557,
        48,
        266,
        20,
        5,
        WS_TABSTOP | WINDOW_STYLE(0x80),
    )?;
    let cue = w!("Search by name, site or status");
    SendMessageW(filter, 0x1501, WPARAM(1), LPARAM(cue.0 as isize));
    // LBS_NOTIFY | LBS_OWNERDRAWFIXED | LBS_HASSTRINGS keeps native selection and text.
    let list = child(
        w!("LISTBOX"),
        w!(""),
        24,
        214,
        810,
        255,
        4,
        WS_VSCROLL | WS_TABSTOP | WINDOW_STYLE(0x51),
    )?;
    for (i, name) in [w!("Switch to tab"), w!("Mute"), w!("Sleep")]
        .into_iter()
        .enumerate()
    {
        child(
            w!("BUTTON"),
            name,
            406 + i as i32 * 146,
            527,
            138,
            38,
            i as i32 + 1,
            WS_TABSTOP | WINDOW_STYLE(11),
        )?;
    }
    // No HWND or browser state crosses threads. Closing the window disconnects the worker.
    let (request, rx) = std::sync::mpsc::sync_channel::<Vec<u32>>(1);
    let (tx, response) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
        let mut previous = None;
        let mut last = Instant::now();
        let mut samples = HashMap::new();
        while let Ok(pids) = rx.recv() {
            let mut renderers = HashMap::new();
            let mut current = HashMap::new();
            for pid in pids {
                if let (Some((ws, p)), Some(u)) =
                    (crate::performance::memory::renderer_mib(pid), ticks(pid))
                {
                    let c = percent(
                        samples.get(&pid).copied(),
                        u,
                        last.elapsed().as_secs_f64(),
                        cores,
                    );
                    current.insert(pid, u);
                    let flag=if p>512||c.trim_end_matches('%').parse::<f32>().unwrap_or_default()>35.{"Heavy · "}else{""};
                    renderers.insert(pid, format!("{flag}PID {pid} · {p} MiB private\t{c}\t{ws} MiB"));
                }
            }
            samples = current;
            let memory = crate::performance::memory::sample_tree_memory();
            let ticks = crate::performance::baseline::get_tree_cpu_ticks();
            let cpu = percent(previous, ticks, last.elapsed().as_secs_f64(), cores);
            previous = Some(ticks);
            last = Instant::now();
            if tx
                .send(TreeSample {
                    memory,
                    cpu,
                    renderers,
                })
                .is_err()
            {
                break;
            }
        }
    });
    let state = Monitor {
        status,
        filter,
        colors: c,
        brush: CreateSolidBrush(rgb(c.bg)),
        edit_brush: CreateSolidBrush(rgb(c.card)),
        request,
        response,
        sample: None,sort:None,reverse:false,samples:Default::default(),
        owner,
        list,
        info,

        ids: vec![],
    };
    SetWindowLongPtrW(h, GWLP_USERDATA, Box::into_raw(Box::new(state)) as isize);
    SendMessageW(h, WM_TIMER, WPARAM(1), LPARAM(0));
    SetTimer(h, 1, 1500, None);
    let _ = ShowWindow(h, SW_SHOW);
    let _ = SetFocus(list);
    Ok(h)
}

fn ticks(pid: u32) -> Option<u64> {
    use windows::Win32::Foundation::{CloseHandle, FILETIME};
    use windows::Win32::System::Threading::{
        GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    let mut result = None;
    unsafe {
        if let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
            let [mut start, mut end, mut kernel, mut user] = [FILETIME::default(); 4];
            if GetProcessTimes(handle, &mut start, &mut end, &mut kernel, &mut user).is_ok() {
                let ticks =
                    |v: FILETIME| ((v.dwHighDateTime as u64) << 32) | v.dwLowDateTime as u64;
                result = Some(ticks(kernel) + ticks(user));
            }
            let _ = CloseHandle(handle);
        }
    }
    result
}

use super::super::surface::{colors, fill, rect, rgb, text, Colors};
use windows::Win32::Graphics::Gdi::{DeleteObject, DT_CENTER, DT_LEFT, DT_RIGHT};
use windows::Win32::UI::Controls::{
    DRAWITEMSTRUCT, MEASUREITEMSTRUCT, ODS_DISABLED, ODS_FOCUS, ODS_SELECTED, ODT_BUTTON,
    ODT_LISTBOX,
};
use windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow;

unsafe fn label(h: HWND) -> String {
    let mut data = [0u16; 512];
    let n = GetWindowTextW(h, &mut data);
    String::from_utf16_lossy(&data[..n as usize])
}
unsafe fn paint(h: HWND, raw: *mut Monitor) {
    let mut ps = PAINTSTRUCT::default();
    let dc = BeginPaint(h, &mut ps);
    let c = (*raw).colors;
    fill(dc, ps.rcPaint, c.bg, 0);
    text(
        dc,
        rect(24, 13, 320, 34),
        "Task manager",
        c.text,
        23,
        600,
        DT_LEFT,
    );
    text(
        dc,
        rect(24, 48, 460, 20),
        "Click headings to sort or Processes to sleep idle tabs.",
        c.muted,
        14,
        400,
        DT_LEFT,
    );
    text(
        dc,
        rect(505, 17, 330, 22),
        "Search tabs",
        c.muted,
        13,
        600,
        DT_RIGHT,
    );
    fill(dc, rect(547, 41, 288, 32), c.card, 7);
    let summary = label((*raw).info);
    let values = summary.split('\t').collect::<Vec<_>>();
    for (i, (name, icon)) in [
        ("CPU usage", "\u{e9d9}"),
        ("Memory in use", "\u{e950}"),
        ("Processes", "\u{e8fd}"),
    ]
    .iter()
    .enumerate()
    {
        let x = 24 + i as i32 * 274;
        fill(dc, rect(x, 91, 262, 78), c.card, 10);
        if i<2{
            let series=&(*raw).samples;
            let max=if i==0{100}else{series.iter().map(|p|p[i]).max().unwrap_or(1).max(1)};
            for(j,item)in series.iter().enumerate(){
                let height=(item[i]*25/max).clamp(1,25) as i32;
                fill(dc,rect(x+156+j as i32*2,156-height,1,height),c.accent,0);
            }
        }
        text(
            dc,
            rect(x + 14, 100, 205, 20),
            name,
            c.muted,
            13,
            500,
            DT_LEFT,
        );
        text(
            dc,
            rect(x + 209, 101, 39, 42),
            icon,
            c.accent,
            20,
            0,
            DT_CENTER,
        );
        text(
            dc,
            rect(x + 14, 122, 215, 34),
            values.get(i).unwrap_or(&"…"),
            c.text,
            22,
            600,
            DT_LEFT,
        );
    }
    for (x, w, title) in [
        (36, 264, "TAB"),
        (325, 144, "STATUS"),
        (481, 112, "ENGINE"),
        (602, 90, "CPU"),
        (699, 126, "MEMORY"),
    ] {
        text(
            dc,
            rect(x, 178, w, 28),
            title,
            c.muted,
            12,
            600,
            if x > 600 { DT_RIGHT } else { DT_LEFT },
        );
    }
    fill(dc, rect(24, 208, 810, 1), c.line, 0);
    text(
        dc,
        rect(24, 480, 810, 22),
        values.get(3).unwrap_or(&"Calculating browser totals…"),
        c.muted,
        13,
        400,
        DT_LEFT,
    );
    fill(dc, rect(24, 512, 810, 1), c.line, 0);
    let help = label((*raw).status);
    text(dc, rect(24, 527, 376, 38), &help, c.muted, 13, 400, DT_LEFT);
    let _ = EndPaint(h, &ps);
}
unsafe fn draw(d: &DRAWITEMSTRUCT, c: Colors) {
    let dc = d.hDC;
    let r = d.rcItem;
    let y = r.top;
    let hot = d.itemState.0 & ODS_SELECTED.0 != 0;
    fill(dc, r, c.bg, 0);
    if d.CtlType == ODT_BUTTON {
        let disabled = d.itemState.0 & ODS_DISABLED.0 != 0;
        let primary = d.CtlID == 1 && !disabled;
        let focused = d.itemState.0 & ODS_FOCUS.0 != 0;
        if focused {
            fill(dc, r, c.accent, 9)
        }
        fill(
            dc,
            rect(2, 2, r.right - 4, r.bottom - 4),
            if hot {
                c.selected
            } else if primary {
                0x345cc8
            } else {
                c.card
            },
            7,
        );
        text(
            dc,
            r,
            &label(d.hwndItem),
            if disabled {
                c.muted
            } else if primary && !hot {
                0xffffff
            } else {
                c.text
            },
            14,
            600,
            DT_CENTER,
        );
        return;
    }
    if d.CtlType != ODT_LISTBOX || d.itemID == u32::MAX {
        return;
    }
    let len = SendMessageW(
        d.hwndItem,
        LB_GETTEXTLEN,
        WPARAM(d.itemID as usize),
        LPARAM(0),
    )
    .0;
    if !(0..=4096).contains(&len) {
        return;
    }
    let mut buf = vec![0u16; len as usize + 1];
    SendMessageW(
        d.hwndItem,
        LB_GETTEXT,
        WPARAM(d.itemID as usize),
        LPARAM(buf.as_mut_ptr() as isize),
    );
    let data = String::from_utf16_lossy(&buf[..len as usize]);
    let row = data.split('\t').collect::<Vec<_>>();
    if row.len() != 6 {
        return;
    }
    if hot {
        fill(dc, rect(0, y + 1, r.right, 49), c.selected, 7);
        fill(dc, rect(0, y + 10, 3, 31), c.accent, 2)
    }
    text(
        dc,
        rect(12, y + 4, 274, 24),
        row[0],
        c.text,
        15,
        600,
        DT_LEFT,
    );
    text(
        dc,
        rect(12, y + 26, 274, 20),
        row[1],
        c.muted,
        12,
        400,
        DT_LEFT,
    );
    text(
        dc,
        rect(301, y, 150, 51),
        row[2],
        if row[2].starts_with("Active") {
            c.accent
        } else {
            c.text
        },
        14,
        500,
        DT_LEFT,
    );
    text(dc, rect(457, y, 116, 51), row[3], c.muted, 13, 400, DT_LEFT);
    text(dc, rect(578, y, 90, 51), row[4], c.text, 14, 400, DT_RIGHT);
    text(
        dc,
        rect(675, y, r.right - 686, 51),
        row[5],
        c.text,
        14,
        400,
        DT_RIGHT,
    );
}
unsafe fn controls(h: HWND, raw: *mut Monitor) {
    let ptr = GetWindowLongPtrW((*raw).owner, GWLP_USERDATA) as *mut WindowContext;
    if ptr.is_null() {
        return;
    }
    let selected = (*raw)
        .selected()
        .and_then(|id| (*ptr).tab_manager.borrow().get_tab(id).cloned());
    let sleeping = selected.as_ref().is_some_and(|t| t.is_suspended());
    let muted = selected.as_ref().is_some_and(|t| t.is_muted);
    let can_sleep = selected.as_ref().is_some_and(|t| {
        t.can_be_suspended()
            && !sleeping
            && (*ptr)
                .webview
                .as_ref()
                .is_some_and(|e| !e.protects_background_work(t.id))
    });
    let hint = match selected.as_ref() {
        None => "No matching tabs in this window.",
        Some(t) if t.is_active() => "The active tab stays awake.",
        Some(_) if sleeping => "Switch to this tab to wake it.",
        Some(_) if !can_sleep => "This tab is pinned, busy or protected.",
        _ => "Sleeping frees resources until you return.",
    };
    let _ = SetWindowTextW((*raw).status, &HSTRING::from(hint));
    for (id, caption, enabled) in [
        (
            1,
            if sleeping {
                "Wake tab"
            } else {
                "Switch to tab"
            },
            selected.is_some(),
        ),
        (
            2,
            if muted { "Unmute" } else { "Mute" },
            selected.is_some() && !sleeping,
        ),
        (3, "Sleep", can_sleep),
    ] {
        if let Ok(btn) = GetDlgItem(h, id) {
            if label(btn) != caption {
                let _ = SetWindowTextW(btn, &HSTRING::from(caption));
            }
            let _ = EnableWindow(btn, enabled);
        }
    }
    let _ = InvalidateRect(h, None, false);
}
