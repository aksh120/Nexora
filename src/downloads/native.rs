//! COM operations stay on the window thread. Only public metadata goes to disk.
use super::{DownloadManager,DownloadState};
use std::{cell::RefCell,collections::HashMap,path::PathBuf,rc::Rc};
use webview2_com::{Microsoft::Web::WebView2::Win32::*,*};
use windows::core::{Interface,PWSTR};
use windows::Win32::{Foundation::BOOL,System::WinRT::EventRegistrationToken};

pub struct Transfers {
    pub manager: DownloadManager,
    live: RefCell<HashMap<u64,ICoreWebView2DownloadOperation>>,
}

impl Transfers {
    pub fn new() -> Rc<Self> {
        Rc::new(Self { manager: DownloadManager::load_public(), live: RefCell::new(HashMap::new()) })
    }

    pub fn attach(self:&Rc<Self>, view:&ICoreWebView2, private:bool) {
        // Private transfers use the runtime's private flyout exclusively.
        if private && !cfg!(test) { return; }
        let Ok(view) = view.cast::<ICoreWebView2_4>() else { return; };
        let weak = Rc::downgrade(self);
        let start = DownloadStartingEventHandler::create(Box::new(move |_,args| {
            let (Some(owner),Some(args)) = (weak.upgrade(),args) else { return Ok(()) };
            unsafe {
                #[cfg(test)]
                {
                    let mut original = PWSTR::null();
                    args.ResultFilePath(&mut original)?;
                    let original = take_pwstr(original);
                    let name = if private { "private.txt" } else if original.contains("interrupted") { "interrupted.txt" } else { "public.txt" };
                    let path = crate::app::application::test_root().join(name);
                    let file = windows::core::HSTRING::from(path.to_string_lossy().as_ref());
                    args.SetResultFilePath(&file)?;
                    args.SetHandled(true)?;
                }
                if private {return Ok(());}
                let op = args.DownloadOperation()?;
                let mut path = PWSTR::null();
                args.ResultFilePath(&mut path)?;
                let path = PathBuf::from(take_pwstr(path));
                let mut total = -1;
                let _ = op.TotalBytesToReceive(&mut total);
                crate::diagnostics::stats::download();
                let mut uri=PWSTR::null();
                let origin=if op.Uri(&mut uri).is_ok(){
                    url::Url::parse(&take_pwstr(uri)).ok()
                        .filter(|u|matches!(u.scheme(),"https"|"http"))
                        .map(|u|u.origin().ascii_serialization()).unwrap_or_default()
                }else{String::new()};
                let id=owner.manager.start_download(&origin,path,total);
                owner.live.borrow_mut().insert(id,op.clone());
                let changed = Rc::downgrade(&owner);
                let state = StateChangedEventHandler::create(Box::new(move |sender,_| {
                    if let (Some(this),Some(op)) = (changed.upgrade(),sender) { this.sample(id,&op,true); }
                    Ok(())
                }));
                let progress = Rc::downgrade(&owner);
                let bytes = BytesReceivedChangedEventHandler::create(Box::new(move |sender,_| {
                    if let (Some(this),Some(op)) = (progress.upgrade(),sender) { this.sample(id,&op,false); }
                    Ok(())
                }));
                op.add_StateChanged(&state,&mut EventRegistrationToken::default())?;
                op.add_BytesReceivedChanged(&bytes,&mut EventRegistrationToken::default())?;
                owner.sample(id,&op,true);
            }
            Ok(())
        }));
        unsafe {
            if view.add_DownloadStarting(&start,&mut EventRegistrationToken::default()).is_err() {
                log::warn!("Download tracking unavailable");
            }
        }
    }

    unsafe fn sample(&self,id:u64,op:&ICoreWebView2DownloadOperation,changed:bool) {
        let (mut received,mut total) = (0,-1);
        let _ = op.BytesReceived(&mut received);
        let _ = op.TotalBytesToReceive(&mut total);
        self.manager.update_progress(id,received,total);
        if !changed { return; }
        let mut state = COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS;
        if op.State(&mut state).is_err() { return; }
        let mut reason = COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_NONE;
        let mut resume = BOOL(0);
        let _ = op.InterruptReason(&mut reason);
        let _ = op.CanResume(&mut resume);
        let mut path = PWSTR::null();
        let path = op.ResultFilePath(&mut path).ok().map(|_|PathBuf::from(take_pwstr(path)));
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
                COREWEBVIEW2_DOWNLOAD_INTERRUPT_REASON_NETWORK_DISCONNECTED => "Disconnected".into(),
                _ => format!("Transfer interrupted (WebView2 {})",reason.0),
            })
        } else { None };
        let resumable = resume.as_bool() && matches!(status,DownloadState::Paused|DownloadState::Failed);
        self.manager.record_state(id,status,path,error,resumable);
        if !resumable && status != DownloadState::InProgress { self.live.borrow_mut().remove(&id); }
    }

    pub fn action(&self,id:u64,command:&str) {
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
