use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTOPRIMARY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetDesktopWindow, GetForegroundWindow, GetShellWindow, GetWindowRect, GetWindowThreadProcessId,
};
#[derive(Debug, Clone, Copy, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Limits {
    pub auto_game: bool,
    pub on_battery: bool,
    pub mib: usize,
    pub warm: usize,
}
#[repr(C)]
#[derive(Default)]
struct PowerStatus {
    ac: u8,
    flags: u8,
    percent: u8,
    saver: u8,
    remaining: u32,
    full: u32,
}
#[link(name = "kernel32")]
extern "system" {
    fn GetSystemPowerStatus(status: *mut PowerStatus) -> i32;
}
fn battery() -> Option<bool> {
    let mut status = PowerStatus::default();
    unsafe {
        (GetSystemPowerStatus(&mut status) != 0
            && status.ac == 0
            && status.flags != 255
            && status.flags & 128 == 0).then_some(status.saver==1||status.percent<=20||status.flags&6!=0)
    }
}
fn fullscreen() -> bool {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.0.is_null() || hwnd == GetShellWindow() || hwnd == GetDesktopWindow() {
            return false;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 || pid == std::process::id() {
            return false;
        }
        let mut rect = Default::default();
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as _,
            ..Default::default()
        };
        if GetWindowRect(hwnd, &mut rect).is_err()
            || !GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTOPRIMARY), &mut info)
                .as_bool()
        {
            return false;
        }
        let screen = info.rcMonitor;
        rect.left <= screen.left
            && rect.right >= screen.right
            && rect.top <= screen.top
            && rect.bottom >= screen.bottom
    }
}
static BUSY: AtomicBool = AtomicBool::new(false);
static USAGE: AtomicUsize = AtomicUsize::new(0);
fn sample_mib() -> usize {
    if !BUSY.swap(true, Ordering::AcqRel) {
        if std::thread::Builder::new()
            .name("resource-budget".into())
            .spawn(|| {
                let (host, child, _) = super::memory::get_tree_memory();
                USAGE.store(host.saturating_add(child) >> 20, Ordering::Release);
                BUSY.store(false, Ordering::Release);
            })
            .is_err()
        {
            BUSY.store(false, Ordering::Release);
        }
    }
    USAGE.load(Ordering::Acquire)
}
impl Limits {
    pub fn apply(self, (keep, seconds): (usize, u64), gaming: bool) -> (usize, u64, &'static str) {
        let keep = if self.warm == 0 {
            keep
        } else {
            keep.min(self.warm)
        };
        if gaming || (self.auto_game && fullscreen()) {
            return (1, 30, "Gaming");
        }
        if self.on_battery {
            match battery(){Some(true)=>return(1,seconds.min(30),"Low battery"),Some(false) if self.mib==0||sample_mib()<=self.mib=>return(keep.min(2),seconds.min(60),"On battery"),_=>{}}
        }
        if self.mib > 0 && sample_mib() > self.mib {
            return (1, 30, "Over RAM target");
        }
        (keep, seconds, "Normal")
    }
}
