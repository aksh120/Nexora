//! COM operations stay on the window thread. Only public metadata goes to disk.
use super::{DownloadManager, DownloadState};
use std::{cell::RefCell, collections::HashMap, path::PathBuf, rc::Rc};
use webview2_com::{Microsoft::Web::WebView2::Win32::*, *};
use windows::core::{Interface, PWSTR};
use windows::Win32::{Foundation::BOOL, System::WinRT::EventRegistrationToken};

pub struct Transfers {
    pub manager: DownloadManager,
    queue: RefCell<Queue>,
    owners: RefCell<HashMap<u64,usize>>,
    live: RefCell<HashMap<u64, ICoreWebView2DownloadOperation>>,
}

impl Transfers {
    pub fn new() -> Rc<Self> {
        Rc::new(Self {
            queue: Default::default(),
            manager: DownloadManager::load_public(),
            owners: Default::default(),
            live: RefCell::new(HashMap::new()),
        })
    }

    pub fn protects(&self,tab:usize)->bool {self.owners.borrow().values().any(|id|*id==tab)}
    pub fn attach(self: &Rc<Self>, view: &ICoreWebView2, private: bool,tab:usize) {
        // Private transfers use the runtime's private flyout exclusively.
        if private && !cfg!(test) {
            return;
        }
        let Ok(view) = view.cast::<ICoreWebView2_4>() else {
            return;
        };
        let weak = Rc::downgrade(self);
        let start = DownloadStartingEventHandler::create(Box::new(move |_, args| {
            let (Some(owner), Some(args)) = (weak.upgrade(), args) else {
                return Ok(());
            };
            unsafe {
                #[cfg(test)]
                {
                    let mut original = PWSTR::null();
                    args.ResultFilePath(&mut original)?;
                    let original = take_pwstr(original);
                    let name = if private {
                        "private.txt"
                    } else if original.contains("interrupted") {
                        "interrupted.txt"
                    } else {
                        "public.txt"
                    };
                    let path = crate::app::application::test_root().join(name);
                    let file = windows::core::HSTRING::from(path.to_string_lossy().as_ref());
                    args.SetResultFilePath(&file)?;
                    args.SetHandled(true)?;
                }
                if private {
                    return Ok(());
                }
                let op = args.DownloadOperation()?;
                let mut path = PWSTR::null();
                args.ResultFilePath(&mut path)?;
                let path = PathBuf::from(take_pwstr(path));
                let mut total = -1;
                let _ = op.TotalBytesToReceive(&mut total);
                crate::diagnostics::stats::download();
                let mut uri = PWSTR::null();
                let origin = if op.Uri(&mut uri).is_ok() {
                    url::Url::parse(&take_pwstr(uri))
                        .ok()
                        .filter(|u| matches!(u.scheme(), "https" | "http"))
                        .map(|u| u.origin().ascii_serialization())
                        .unwrap_or_default()
                } else {
                    String::new()
                };
                let id = owner.manager.start_download(&origin, path, total);
                owner.owners.borrow_mut().insert(id,tab);
                owner.live.borrow_mut().insert(id, op.clone());
                let changed = Rc::downgrade(&owner);
                let state = StateChangedEventHandler::create(Box::new(move |sender, _| {
                    if let (Some(this), Some(op)) = (changed.upgrade(), sender) {
                        this.sample(id, &op, true);
                    }
                    Ok(())
                }));
                let progress = Rc::downgrade(&owner);
                let bytes = BytesReceivedChangedEventHandler::create(Box::new(move |sender, _| {
                    if let (Some(this), Some(op)) = (progress.upgrade(), sender) {
                        this.sample(id, &op, false);
                    }
                    Ok(())
                }));
                op.add_StateChanged(&state, &mut EventRegistrationToken::default())?;
                op.add_BytesReceivedChanged(&bytes, &mut EventRegistrationToken::default())?;
                owner.sample(id, &op, true);
                owner.schedule();
            }
            Ok(())
        }));
        unsafe {
            if view
                .add_DownloadStarting(&start, &mut EventRegistrationToken::default())
                .is_err()
            {
                log::warn!("Download tracking unavailable");
            }
        }
    }

    unsafe fn sample(&self, id: u64, op: &ICoreWebView2DownloadOperation, changed: bool) {
        let (mut received, mut total) = (0, -1);
        let _ = op.BytesReceived(&mut received);
        let _ = op.TotalBytesToReceive(&mut total);
        self.manager.update_progress(id, received, total);
        if !changed {
            return;
        }
        let mut state = COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS;
        if op.State(&mut state).is_err() {
            return;
        }
        let mut reason = COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_NONE;
        let mut resume = BOOL(0);
        let _ = op.InterruptReason(&mut reason);
        let _ = op.CanResume(&mut resume);
        let mut path = PWSTR::null();
        let path = op
            .ResultFilePath(&mut path)
            .ok()
            .map(|_| PathBuf::from(take_pwstr(path)));
        let status = match state {
            COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED => DownloadState::Completed,
            COREWEBVIEW2_DOWNLOAD_STATE_INTERRUPTED => match reason {
                COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_USER_CANCELED => DownloadState::Cancelled,
                COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_USER_PAUSED => DownloadState::Paused,
                _ => DownloadState::Failed,
            },
            _ => DownloadState::InProgress,
        };
        let error = if status == DownloadState::Failed {
            Some(match reason {
                COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_FILE_ACCESS_DENIED => "Access denied".into(),
                COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_FILE_NO_SPACE => "Disk full".into(),
                COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_NETWORK_DISCONNECTED => {
                    "Disconnected".into()
                }
                _ => format!("Transfer interrupted (WebView2 {})", reason.0),
            })
        } else {
            None
        };
        let resumable =
            resume.as_bool() && matches!(status, DownloadState::Paused | DownloadState::Failed);
        self.manager
            .record_state(id, status, path, error, resumable);
        if !resumable && status != DownloadState::InProgress {
            self.live.borrow_mut().remove(&id);
            self.owners.borrow_mut().remove(&id);
        }
    }

    pub fn action(&self, id: u64, command: &str) {
        if self.control(command) {
            return;
        }
        self.queue.borrow_mut().auto.remove(&id);
        self.queue.borrow_mut().baseline.remove(&id);
        let op = self.live.borrow().get(&id).cloned();
        if let Some(op) = op {
            unsafe {
                let mut resume = BOOL(0);
                let _ = op.CanResume(&mut resume);
                let _ = match command {
                    "pause" => op.Pause(),
                    "resume" if resume.as_bool() => op.Resume(),
                    "cancel" => op.Cancel(),
                    _ => return,
                };
            }
        }
    }
}
#[derive(Default)]
struct Queue {
    parallel: usize,
    rate: i64,
    auto: std::collections::HashSet<u64>,
    baseline: HashMap<u64, (std::time::Instant, i64)>,
}
impl Transfers {
    pub fn policy(&self) -> (usize, i64) {
        let q = self.queue.borrow();
        (q.parallel, q.rate)
    }
    fn control(&self, cmd: &str) -> bool {
        let mut q = self.queue.borrow_mut();
        match cmd {
            "slots1" => q.parallel = 1,
            "slots2" => q.parallel = 2,
            "slots4" => q.parallel = 4,
            "slots0" => q.parallel = 0,
            "rate0" => q.rate = 0,
            "rate1" => q.rate = 1,
            "rate5" => q.rate = 5,
            "rate10" => q.rate = 10,
            _ => return false,
        }
        q.baseline.clear();
        drop(q);
        self.schedule();
        true
    }
    pub fn schedule(&self) {
        if self.live.borrow().is_empty() {
            return;
        }
        let mut q = self.queue.borrow_mut();
        if q.parallel == 0 && q.rate == 0 && q.auto.is_empty() {
            return;
        }
        let mut actions = vec![];
        let mut used = 0;
        let now = std::time::Instant::now();
        let mut items = self.manager.get_all();
        items.sort_by_key(|i| i.id);
        let rate = q.rate;
        for item in items {
            let id = item.id;
            if !self.live.borrow().contains_key(&id) {
                q.auto.remove(&id);
                q.baseline.remove(&id);
                continue;
            }
            let active = item.state == DownloadState::InProgress;
            if !active && !q.auto.contains(&id) {
                continue;
            }
            let waiting = q.parallel > 0 && used >= q.parallel;
            if !waiting {
                used += 1
            }
            let start = *q.baseline.entry(id).or_insert((now, item.received_bytes));
            let delay = rate > 0
                && (item.received_bytes - start.1) as f64
                    > rate as f64 * 1048576. * (now.duration_since(start.0).as_secs_f64() + 1.);
            if waiting || delay {
                if active && q.auto.insert(id) {
                    actions.push((id, false))
                }
            } else if !active && item.resumable && q.auto.remove(&id) {
                actions.push((id, true))
            }
        }
        drop(q);
        for (id, resume) in actions {
            let op = self.live.borrow().get(&id).cloned();
            if let Some(op) = op {
                unsafe {
                    if (if resume { op.Resume() } else { op.Pause() }).is_err() {
                        self.queue.borrow_mut().auto.remove(&id);
                    }
                }
            }
        }
    }
}
