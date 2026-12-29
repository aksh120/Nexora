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
    request: std::sync::mpsc::SyncSender<Vec<u32>>,
    response: std::sync::mpsc::Receiver<TreeSample>,
    sample: Option<TreeSample>,
    owner: HWND,
    list: HWND,
    info: HWND,
    ids: Vec<usize>,
}
fn percent(old: Option<u64>, new: u64, seconds: f64) -> String {
    match old.and_then(|o| new.checked_sub(o)) {
        Some(delta) if seconds > 0.0 => format!("{:.1}%", delta as f64 / 1e5 / seconds),
        _ => "…".into(),
    }
}
#[test]
fn cpu_sample() {
    assert_eq!(percent(Some(100), 5000100, 2.), "25.0%");
    assert_eq!(percent(Some(10), 1, 1.), "…");
}

impl Monitor {
    unsafe fn selected(&self) -> Option<usize> {
        self.ids
            .get(SendMessageW(self.list, LB_GETCURSEL, WPARAM(0), LPARAM(0)).0 as usize)
            .copied()
    }
    unsafe fn refresh(&mut self, ptr: *mut WindowContext) {
        let now = Instant::now();
        while let Ok(sample) = self.response.try_recv() {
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
        for tab in tabs.iter().filter(|t| !t.is_private) {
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
                        .unwrap_or_else(|| format!("PID {pid} · measuring"))
                })
                .unwrap_or_else(|| {
                    if engine.is_some_and(|e| e.has_tab_view(n)) {
                        "Shared cost".into()
                    } else {
                        "No process assigned".into()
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
            let title = menu_text(&tab.title)
                .replace("&&", "&")
                .chars()
                .take(26)
                .collect::<String>();
            rows.push((
                n,
                format!(
                    "#{n}   {}   {state}   {sound}   {cost}   {title}",
                    (*ptr).engine_label(n)
                ),
            ));
        }
        let _ = self.request.try_send(pids);
        let (budget, idle) = budget((*ptr).profile);
        let label=format!("{} processes     CPU {total} (100% per core)     Working set {} MiB     Private {private}\r\n{:?}   •   Warm budget {budget}, idle {idle}s   •   Sample {:.1} ms   •   Rows show working / private memory",num+1,(host+child)>>20,(*ptr).profile,now.elapsed().as_secs_f64()*1000.);
        if self.sample.is_some() {
            let _ = SetWindowTextW(self.info, &HSTRING::from(label));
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
        if let Some(i) = self.ids.iter().position(|n| Some(*n) == chosen) {
            send(LB_SETCURSEL, i, 0);
        }
        send(LB_SETTOPINDEX, top as usize, 0);
        send(WM_SETREDRAW, 1, 0);
        let _ = InvalidateRect(self.list, None, true);
    }
}

pub(crate) fn budget(profile: Profile) -> (usize, u64) {
    let (_, n, s) = profile.policy(0);
    let pressure = crate::performance::pressure::MemoryPressureMonitor::new()
        .current_pressure_level()
        .ok();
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
    if !raw.is_null() {
        if msg == WM_NCDESTROY {
            SetWindowLongPtrW(h, GWLP_USERDATA, 0);
            drop(Box::from_raw(raw));
        } else if msg == WM_TIMER || msg == WM_COMMAND {
            let owner = (*raw).owner;
            let ptr = GetWindowLongPtrW(owner, GWLP_USERDATA) as *mut WindowContext;
            if ptr.is_null() {
                return LRESULT(0);
            }
            if msg == WM_TIMER {
                (*raw).refresh(ptr);
            } else if let Some(id) = (*raw).selected() {
                match w.0 & 65535 {
                    1 => HostWindow::select_tab(owner, ptr, id),
                    2 => HostWindow::mute_id(owner, ptr, id),
                    3 => {
                        if let Some(engine) = (*ptr).webview.as_ref() {
                            let can_sleep =
                                (*ptr).tab_manager.borrow().get_tab(id).is_some_and(|t| {
                                    !t.is_private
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
                                let _ = SetWindowTextW(
                                    h,
                                    w!("Task manager — active or protected tab cannot sleep"),
                                );
                                return LRESULT(0);
                            }
                        }
                    }
                    _ => return LRESULT(0),
                }
                let _ = SetWindowTextW(h, w!("Nexora task manager"));
            }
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
        WS_CAPTION | WS_SYSMENU,
        CW_USEDEFAULT,
        CW_USEDEFAULT,
        880,
        420,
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
    let info = child(
        w!("STATIC"),
        w!("Measuring…"),
        12,
        10,
        834,
        40,
        0,
        WINDOW_STYLE(0),
    )?;
    let list = child(
        w!("LISTBOX"),
        w!(""),
        12,
        54,
        834,
        260,
        4,
        WS_VSCROLL | WS_BORDER | WS_TABSTOP,
    )?;
    for (i, name) in [w!("Switch / wake"), w!("Mute / unmute"), w!("Sleep")]
        .into_iter()
        .enumerate()
    {
        child(
            w!("BUTTON"),
            name,
            12 + i as i32 * 160,
            330,
            150,
            32,
            i as i32 + 1,
            WS_TABSTOP,
        )?;
    }
    // No HWND or browser state crosses threads. Closing the window disconnects the worker.
    let (request, rx) = std::sync::mpsc::sync_channel::<Vec<u32>>(1);
    let (tx, response) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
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
                    let c = percent(samples.get(&pid).copied(), u, last.elapsed().as_secs_f64());
                    current.insert(pid, u);
                    renderers.insert(pid, format!("PID {pid}   {c}   {ws} / {p} MiB"));
                }
            }
            samples = current;
            let memory = crate::performance::memory::sample_tree_memory();
            let ticks = crate::performance::baseline::get_tree_cpu_ticks();
            let cpu = percent(previous, ticks, last.elapsed().as_secs_f64());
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
        request,
        response,
        sample: None,
        owner,
        list,
        info,

        ids: vec![],
    };
    SetWindowLongPtrW(h, GWLP_USERDATA, Box::into_raw(Box::new(state)) as isize);
    SendMessageW(h, WM_TIMER, WPARAM(1), LPARAM(0));
    SetTimer(h, 1, 1500, None);
    let _ = ShowWindow(h, SW_SHOW);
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
