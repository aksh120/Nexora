use std::{
    collections::HashMap,
    sync::{
        mpsc::{sync_channel, SyncSender},
        Mutex, OnceLock,
    },
};
use webview2_com::{Microsoft::Web::WebView2::Win32::*, *};
use windows::core::{Interface, PWSTR};
use windows::Win32::{
    Foundation::HWND,
    Graphics::Gdi::{InvalidateRect, HDC},
    UI::WindowsAndMessaging::*,
};
type Key = (isize, String);
type Pixels = [u8; 1024];
type Cache = HashMap<Key, Option<Pixels>>;
type Job = (Key, Option<Vec<u8>>);
fn cache() -> &'static Mutex<Cache> {
    static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
    CACHE.get_or_init(Default::default)
}
fn origin(url: &str) -> Option<String> {
    let u = url::Url::parse(url).ok()?;
    (matches!(u.scheme(), "https" | "http") && u.host().is_some())
        .then(|| u.origin().ascii_serialization())
}
fn decode(bytes: &[u8]) -> Option<Pixels> {
    if bytes.len() > 262144 {
        return None;
    }
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    if !matches!(
        reader.format(),
        Some(image::ImageFormat::Ico | image::ImageFormat::Png)
    ) {
        return None;
    }
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(1024);
    limits.max_image_height = Some(1024);
    limits.max_alloc = Some(8 * 1024 * 1024);
    reader.limits(limits);
    let img = reader
        .decode()
        .ok()?
        .resize_exact(16, 16, image::imageops::FilterType::Triangle)
        .to_rgba8();
    let mut data = [0; 1024];
    for (dst, p) in data.chunks_exact_mut(4).zip(img.pixels()) {
        let [r, g, b, a] = p.0;
        let scale = |c: u8| ((c as u16 * a as u16 + 127) / 255) as u8;
        dst.copy_from_slice(&[scale(b), scale(g), scale(r), a]);
    }
    Some(data)
}
fn fetch(site: &str) -> Option<Vec<u8>> {
    if !site.starts_with("https://") {
        return None;
    }
    use std::os::windows::process::CommandExt;
    let exe = std::path::PathBuf::from(std::env::var_os("SystemRoot")?)
        .join("System32")
        .join("curl.exe");
    let out = std::process::Command::new(exe)
        .creation_flags(0x08000000)
        .args([
            "-q",
            "--silent",
            "--fail",
            "--globoff",
            "--proto",
            "=https",
            "--max-time",
            "4",
            "--max-filesize",
            "262144",
            &format!("{site}/favicon.ico"),
        ])
        .output()
        .ok()?;
    out.status.success().then_some(out.stdout)
}
fn jobs() -> &'static SyncSender<Job> {
    static JOBS: OnceLock<SyncSender<Job>> = OnceLock::new();
    JOBS.get_or_init(|| {
        let (tx, rx) = sync_channel::<Job>(32);
        std::thread::spawn(move || {
            for (key, bytes) in rx {
                let Some(pixels) = bytes.or_else(|| fetch(&key.1)).and_then(|b| decode(&b)) else {
                    continue;
                };
                let hwnd = HWND(key.0 as _);
                if let Some(slot) = cache().lock().unwrap().get_mut(&key) {
                    *slot = Some(pixels);
                    unsafe {
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                }
            }
        });
        tx
    })
}
fn enqueue(key: Key, bytes: Option<Vec<u8>>) {
    let mut c = cache().lock().unwrap();
    if c.len() >= 256 && !c.contains_key(&key) {
        if let Some(old) = c.keys().next().cloned() {
            c.remove(&old);
        }
    }
    if jobs().try_send((key.clone(), bytes)).is_ok() {
        c.entry(key).or_insert(None);
    }
}
pub fn clear(hwnd: HWND) {
    cache()
        .lock()
        .unwrap()
        .retain(|key, _| key.0 != hwnd.0 as isize);
}
pub unsafe fn attach(page: &ICoreWebView2, hwnd: HWND) {
    let Ok(api) = page.cast::<ICoreWebView2_15>() else {
        return;
    };
    let changed = FaviconChangedEventHandler::create(Box::new(move |page, _| {
        let Some(page) = page else { return Ok(()) };
        let mut uri = PWSTR::null();
        page.Source(&mut uri)?;
        let Some(site) = origin(&take_pwstr(uri)) else {
            return Ok(());
        };
        let callback = GetFaviconCompletedHandler::create(Box::new(move |status, stream| {
            if let (Ok(()), Some(stream)) = (status, stream) {
                let mut data = vec![0u8; 262145];
                let mut n = 0;
                if stream
                    .Read(data.as_mut_ptr().cast(), data.len() as u32, Some(&mut n))
                    .is_ok()
                    && n > 0
                    && n <= 262144
                {
                    data.truncate(n as usize);
                    enqueue((hwnd.0 as isize, site.clone()), Some(data));
                }
            }
            Ok(())
        }));
        page.cast::<ICoreWebView2_15>()?
            .GetFavicon(COREWEBVIEW2_FAVICON_IMAGE_FORMAT_PNG, &callback)
    }));
    let _ = api.add_FaviconChanged(&changed, &mut Default::default());
}
pub unsafe fn draw(
    hwnd: HWND,
    dc: HDC,
    tab: &crate::tabs::Tab,
    x: i32,
    y: i32,
    active: bool,
) -> bool {
    let Some(site) = origin(&tab.url) else {
        return false;
    };
    let key = (hwnd.0 as isize, site);
    let cached = cache().lock().unwrap().get(&key).copied();
    if cached.is_none()
        && active
        && !tab.is_private
        && !tab.is_suspended()
        && key.1.starts_with("https://")
    {
        let p = GetWindowLongPtrW(hwnd, GWLP_USERDATA)
            as *const crate::browser::host_window::WindowContext;
        if !p.is_null()
            && !(*p).private_window
            && (*p).streaming_engine_mode != crate::app::config::StreamingEngineMode::Standard
        {
            enqueue(key, None);
        }
    }
    paint(cached, dc, x, y)
}
pub unsafe fn cached(hwnd: HWND, dc: HDC, url: &str, x: i32, y: i32) -> bool {
    let Some(site) = origin(url) else {
        return false;
    };
    let entry = cache()
        .lock()
        .unwrap()
        .get(&(hwnd.0 as isize, site))
        .copied();
    paint(entry, dc, x, y)
}
unsafe fn paint(cached: Option<Option<Pixels>>, dc: HDC, x: i32, y: i32) -> bool {
    let Some(Some(pixels)) = cached else {
        return false;
    };
    let Ok(icon) = CreateIcon(None, 16, 16, 1, 32, [0u8; 32].as_ptr(), pixels.as_ptr()) else {
        return false;
    };
    let ok = DrawIconEx(dc, x, y, icon, 16, 16, 0, None, DI_NORMAL).is_ok();
    let _ = DestroyIcon(icon);
    ok
}
#[test]
fn favicon_validation() {
    assert!(decode(include_bytes!("../../assets/branding/icon_256.png")).is_some());
    assert!(decode(include_bytes!("../../assets/branding/icon.ico")).is_some());
    assert!(decode(b"<html>").is_none());
    assert_eq!(
        origin("https://example.org/path?q=1").unwrap(),
        "https://example.org"
    );
    assert!(origin("nexora://home").is_none());
}

#[cfg(test)]
pub(crate) fn loaded(hwnd: HWND, url: &str) -> bool {
    cache()
        .lock()
        .unwrap()
        .get(&(hwnd.0 as isize, origin(url).unwrap()))
        .is_some_and(Option::is_some)
}
pub(crate) fn save_app(hwnd: HWND, address: &str, path: &std::path::Path) -> bool {
    let Some(origin) = origin(address) else {
        return false;
    };
    let Some(Some(data)) = cache()
        .lock()
        .ok()
        .and_then(|map| map.get(&(hwnd.0 as isize, origin)).copied())
    else {
        return false;
    };
    let mut rgba = data;
    for p in rgba.chunks_exact_mut(4) {
        p.swap(0, 2);
    }
    let Some(image) = image::RgbaImage::from_raw(16, 16, rgba.to_vec()) else {
        return false;
    };
    image
        .save_with_format(path, image::ImageFormat::Ico)
        .is_ok()
}
