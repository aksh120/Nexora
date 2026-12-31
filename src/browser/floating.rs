use super::*;
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::UI::WindowsAndMessaging::*;
pub(super) struct Floating {
    placement: WINDOWPLACEMENT,
    top: bool,
}
fn bounds(r: RECT) -> (i32, i32, i32, i32) {
    let w = 560.min(r.right - r.left);
    let h = 400.min(r.bottom - r.top);
    (
        (r.right - w - 16).max(r.left),
        (r.bottom - h - 16).max(r.top),
        w,
        h,
    )
}
impl HostWindow {
    pub(super) unsafe fn picture(h: HWND, p: *mut WindowContext) {
        if let Some(old) = (*p).floating.take() {
            let _ = SetWindowPos(
                h,
                if old.top {
                    HWND_TOPMOST
                } else {
                    HWND_NOTOPMOST
                },
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
            let _ = SetWindowPlacement(h, &old.placement);
            return;
        }
        if (*p).fullscreen.is_fullscreen() {
            Self::choose(h, "Exit fullscreen first", &[]);
            return;
        }
        let choice = Self::choose(
            h,
            "Picture in picture",
            &[
                "Float video · supported players".into(),
                "Float this window · includes embedded players".into(),
            ],
        );
        if GetWindowLongPtrW(h, GWLP_USERDATA) != p as isize {
            return;
        }
        if choice == 1 {
            if let Some(e) = &(*p).webview {
                let _ = e.trigger_pip();
            }
            return;
        }
        if choice != 2 {
            return;
        }
        let mut placement = WINDOWPLACEMENT {
            length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
            ..Default::default()
        };
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetWindowPlacement(h, &mut placement).is_err()
            || !GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut info).as_bool()
        {
            return;
        }
        let top = GetWindowLongPtrW(h, GWL_EXSTYLE) & WS_EX_TOPMOST.0 as isize != 0;
        let (x, y, w, height) = bounds(info.rcWork);
        if IsZoomed(h).as_bool() {
            let _ = ShowWindow(h, SW_RESTORE);
        }
        if SetWindowPos(h, HWND_TOPMOST, x, y, w, height, SWP_NOACTIVATE).is_ok() {
            (*p).floating = Some(Floating { placement, top });
        } else {
            let _ = SetWindowPlacement(h, &placement);
        }
    }
}
#[test]
fn stays_on_monitor() {
    assert_eq!(
        bounds(RECT {
            left: -900,
            top: 0,
            right: 0,
            bottom: 600
        }),
        (-576, 184, 560, 400)
    );
    assert_eq!(
        bounds(RECT {
            left: 10,
            top: 0,
            right: 510,
            bottom: 300
        }),
        (10, 0, 500, 300)
    );
}
