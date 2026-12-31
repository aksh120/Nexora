use std::path::PathBuf;
#[cfg(not(test))]
use directories::ProjectDirs;
use crate::app::config::NexoraConfig;
use crate::core::error::{NexoraError, Result};

use crate::app::config::StreamingEngineMode as Mode;
pub fn valid_profile(name: &str) -> bool {
    (1..=24).contains(&name.len())
        && name.as_bytes()[0].is_ascii_alphanumeric()
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && !matches!(
            name,
            "work" | "personal" | "guest" | "temporary" | "default"
        )
}
pub fn named_profile() -> Option<&'static str> {
    static NAME: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    NAME.get_or_init(|| {
        std::env::args().nth(1).and_then(|arg| {
            arg.strip_prefix("--profile=")
                .filter(|n| valid_profile(n))
                .map(str::to_owned)
        })
    })
    .as_deref()
}
pub fn web_app()->bool{named_profile().is_some_and(|s|s.starts_with("app-"))&&std::env::args().nth(3).as_deref()==Some("--webapp")}
pub fn ephemeral() -> bool {
    matches!(container(), Some("Temporary" | "Guest"))
}
#[test]
fn profile_names_are_path_components() {
    for name in [
        "",
        "../a",
        "A",
        "work",
        "guest",
        "x:y",
        "a/b",
        "-g",
        "temporary",
        "default",
        "aaaaaaaaaaaaaaaaaaaaaaaaa",
    ] {
        assert!(!valid_profile(name))
    }
    assert!(valid_profile("studio-12"));
}

pub fn container()->Option<&'static str>{
    match std::env::args().nth(1).as_deref(){
        Some("--guest")=>Some("Guest"),
        Some("--work")=>Some("Work"),
        Some("--personal")=>Some("Personal"),
        Some("--temporary")=>Some("Temporary"),
        _=>named_profile()
    }
}

fn temporary_id()->&'static str{
    static ID:std::sync::OnceLock<String>=std::sync::OnceLock::new();
    ID.get_or_init(||format!("session-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos()))
}

// Only remove generated session directories from the dedicated temporary profile root.
fn clean_sessions(parent:&std::path::Path,all:bool){
    use std::os::windows::fs::MetadataExt;
    if parent.symlink_metadata().map_or(true,|m|m.file_attributes()&0x400!=0){return}
    let Ok(entries)=parent.read_dir() else{return};
    for entry in entries.flatten(){
        let name=entry.file_name();
        let Some(s)=name.to_str() else{continue};
        let Some((pid,time))=s.strip_prefix("session-").and_then(|v|v.split_once('-')) else{continue};
        if pid.parse::<u32>().is_err() || time.parse::<u128>().is_err() || (all == (s==temporary_id())){continue}
        if entry.path().symlink_metadata().is_ok_and(|m|m.is_dir() && m.file_attributes()&0x400==0){
            let _=std::fs::remove_dir_all(entry.path());
        }
    }
}

pub fn site_mode() -> Option<Mode> {
    match std::env::args().nth(1).as_deref() {
        Some("--site-standard") => Some(Mode::Standard),
        Some("--site-ultralight") => Some(Mode::Ultralight),
        Some("--site-servo") => Some(Mode::Servo),
        _ => None
    }
}

pub fn window_class() -> windows::core::PCWSTR {
    use windows::core::w;
    if let Some(name)=named_profile(){
        static CLASS:std::sync::OnceLock<Vec<u16>>=std::sync::OnceLock::new();
        return windows::core::PCWSTR(CLASS.get_or_init(||format!("NexoraProfile-{name}").encode_utf16().chain([0]).collect()).as_ptr())
    }
    match container(){
        Some("Guest")=>return w!("NexoraGuestWindow"),
        Some("Work")=>return w!("NexoraWorkContainer"),
        Some("Personal")=>return w!("NexoraPersonalContainer"),
        Some("Temporary")=>return w!("NexoraTemporaryContainer"),
        _=>{}
    }
    match site_mode() {
        None => w!("NexoraBrowserHostWindowClass"),
        Some(Mode::Standard) => w!("NexoraStandardSiteWindow"),
        Some(Mode::Ultralight) => w!("NexoraUltralightSiteWindow"),
        Some(Mode::Servo) => w!("NexoraServoSiteWindow"),
    }
}

pub struct ApplicationPaths {
    pub app_data_dir: PathBuf,
    pub data_dir: PathBuf,
    pub logs_dir: PathBuf,
    pub engine_data_dir: PathBuf,
}

impl ApplicationPaths {
    pub fn resolve() -> Result<Self> {
        #[cfg(not(test))]
        let (app_data_dir, engine_data_dir) = {
            let dirs = ProjectDirs::from("com", "Nexora", "Nexora")
                .ok_or_else(|| NexoraError::Other("Failed to determine system application directories".into()))?;
            if std::env::args().any(|a| a.starts_with("--benchmark-baseline=") || a.starts_with("--verify-acceptance=")) {
                let root = std::env::temp_dir().join(format!("nexora-bench-{}", std::process::id()));
                (root.join("config"), root.join("EngineData"))
            } else {
                (dirs.config_dir().to_owned(), dirs.data_local_dir().join("EngineData"))
            }
        };
        // Engine and settings tests navigate, save preferences and reset defaults.
        #[cfg(test)]
        let (app_data_dir, engine_data_dir) = {
            let root = test_root();
            (root.join("config"), root.join("EngineData"))
        };
        let (app_data_dir,engine_data_dir) = if let Some(mode) = site_mode() {
            let profile = format!("Site-{mode:?}");
            (app_data_dir.join(&profile),engine_data_dir.join(profile))
        } else { (app_data_dir,engine_data_dir) };
        let (app_data_dir,engine_data_dir)=if let Some(name)=container(){
            let folder=format!("Container-{name}");
            let mut a=app_data_dir.join(&folder);
            let mut b=engine_data_dir.join(&folder);
            if ephemeral(){
                a.push(temporary_id());b.push(temporary_id());
            }
            (a,b)
        }else{(app_data_dir,engine_data_dir)};
        let data_dir = app_data_dir.join("Data");
        let logs_dir = app_data_dir.join("Logs");

        std::fs::create_dir_all(&app_data_dir)?;
        std::fs::create_dir_all(&data_dir)?;
        std::fs::create_dir_all(&logs_dir)?;
        std::fs::create_dir_all(&engine_data_dir)?;

        Ok(Self {
            app_data_dir,
            data_dir,
            logs_dir,
            engine_data_dir,
        })
    }
}

pub struct Application {
    pub paths: ApplicationPaths,
    pub config: NexoraConfig,
    _single_instance_handle: Option<windows::Win32::Foundation::HANDLE>,
}

#[test]
fn launch_accepts_only_http_documents() {
    assert!(valid_launch_url("https://example.org/?x=1"));
    for url in ["file:///a", "javascript:alert(1)", "https://example.org/\n", "nexora://settings"] {
        assert!(!valid_launch_url(url));
    }
}

pub fn launch_url() -> Option<String> {
    std::env::args().skip(1).find(|s| valid_launch_url(s))
}

pub fn valid_launch_url(s: &str) -> bool {
    s.len() <= 8192 && (s.starts_with("https://") || s.starts_with("http://"))
        && !s.chars().any(char::is_control)
}

#[repr(C)]
pub struct LaunchData { pub kind: usize, pub len: u32, pub data: *const u8 }

fn forward_launch() {
    use windows::Win32::UI::WindowsAndMessaging::*;
    use windows::Win32::Foundation::{WPARAM, LPARAM};
    for _ in 0..50 {
        unsafe {
            if let Ok(hwnd) = FindWindowW(window_class(), None) {
                if IsIconic(hwnd).as_bool() { let _ = ShowWindowAsync(hwnd, SW_RESTORE); }
                let _ = SetForegroundWindow(hwnd);
                if let Some(url) = launch_url() {
                    let payload = LaunchData { kind: 0x4e58, len: url.len() as u32, data: url.as_ptr() };
                    let mut result = 0;
                    let _ = SendMessageTimeoutW(hwnd, 0x004a, WPARAM(0), LPARAM(&payload as *const _ as isize),
                        SMTO_ABORTIFHUNG, 1000, Some(&mut result));
                    if result == 0 { std::thread::sleep(std::time::Duration::from_millis(100)); continue; }
                }
                break;
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

impl Application {
    pub fn init() -> Result<Self> {
        if std::env::args().nth(1).is_some_and(|a|a.starts_with("--profile=")) && named_profile().is_none(){
            return Err(NexoraError::Other("Invalid browser profile name".into()))
        }
        let single_instance_handle = Self::acquire_single_instance_lock()?;
        let paths = ApplicationPaths::resolve()?;

        if ephemeral(){
            for path in [&paths.app_data_dir,&paths.engine_data_dir]{
                if let Some(parent)=path.parent(){clean_sessions(parent,true)}
                std::fs::create_dir_all(path)?;
            }
            std::fs::create_dir_all(&paths.data_dir)?;
            std::fs::create_dir_all(&paths.logs_dir)?;
        }
        // Initialize core logging
        crate::core::logging::NexoraLogger::init(&paths.logs_dir, if std::env::var_os("NEXORA_DEBUG").is_some() { log::LevelFilter::Debug } else { log::LevelFilter::Warn })?;

        log::info!("Application directories initialized successfully:");
        log::info!("  AppData Dir:    {:?}", paths.app_data_dir);
        log::info!("  Data Dir:       {:?}", paths.data_dir);
        log::info!("  Logs Dir:       {:?}", paths.logs_dir);
        log::info!("  EngineData Dir: {:?}", paths.engine_data_dir);

        // Set explicit AppUserModelID so Windows Taskbar pins, jump lists, and grouping
        // strictly associate with Nexora and show the official Nexora icon without duplication.
        #[cfg(windows)]
        unsafe {
            use windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;
            let app_id = windows::core::w!("Nexora.Browser.App.1");
            if let Err(e) = SetCurrentProcessExplicitAppUserModelID(app_id) {
                log::warn!("Could not set explicit AppUserModelID: {}", e);
            } else {
                log::info!("Explicit AppUserModelID 'Nexora.Browser.App.1' applied.");
            }
        }

        // Set Per-Monitor V2 DPI Awareness for crisp UI scaling on Windows 10 & 11
        #[cfg(windows)]
        unsafe {
            use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
            if let Err(err) = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) {
                log::warn!("Could not set PerMonitorV2 DPI awareness (may have inherited): {}", err);
            } else {
                log::info!("Per-Monitor V2 DPI awareness successfully applied.");
            }
        }



        if web_app(){if let Some(name)=named_profile(){unsafe{let _=windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID(&windows::core::HSTRING::from(format!("Nexora.Web.{name}")));}}}
        // Load configuration
        let mut config = NexoraConfig::load_or_default(&paths.app_data_dir);
        crate::privacy::permissions::set_lifetime(config.grant_hours);
        crate::diagnostics::stats::enable(config.local_statistics);
        if let Some(mode) = site_mode() {config.streaming_engine_mode = mode;}
        if container().is_some(){
            config.streaming_engine_mode=match std::env::args().nth(2).as_deref(){
                Some("ultralight")=>Mode::Ultralight,Some("servo")=>Mode::Servo,_=>Mode::Standard
            };
        }

        Ok(Self {
            paths,
            config,
            _single_instance_handle: Some(single_instance_handle),
        })
    }

    fn acquire_single_instance_lock() -> Result<windows::Win32::Foundation::HANDLE> {
        #[cfg(windows)]
        {
            use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
            use windows::Win32::System::Threading::CreateMutexW;

            unsafe {
                let name = windows::core::HSTRING::from(format!("Local\\NexoraBrowserSingleInstanceMutex{}",container().map(str::to_owned).or_else(||site_mode().map(|m|format!("{m:?}"))).unwrap_or_default()));
                let mutex_name = windows::core::PCWSTR(name.as_ptr());
                let handle = CreateMutexW(None, true, mutex_name)
                    .map_err(|e| NexoraError::Win32(format!("Failed to create single-instance mutex: {}", e)))?;

                if GetLastError() == ERROR_ALREADY_EXISTS {
                    use windows::Win32::Foundation::{WAIT_OBJECT_0, WAIT_ABANDONED};
                    use windows::Win32::System::Threading::WaitForSingleObject;
                    let timeout = if std::env::args().any(|a| a == "--restart") { 15000 } else { 0 };
                    if !matches!(WaitForSingleObject(handle, timeout), WAIT_OBJECT_0 | WAIT_ABANDONED) {
                        let _ = windows::Win32::Foundation::CloseHandle(handle);
                        forward_launch();
                        std::process::exit(0);
                    }
                } else {
                    log::info!("Single-instance mutex successfully acquired.");
                }

                Ok(handle)
            }
        }
        #[cfg(not(windows))]
        {
            Ok(windows::Win32::Foundation::HANDLE(std::ptr::null_mut()))
        }
    }
}

impl Drop for Application {
    fn drop(&mut self) {
        if ephemeral(){
            for path in [&self.paths.app_data_dir,&self.paths.engine_data_dir]{
                if let Some(parent)=path.parent(){clean_sessions(parent,false)}
            }
        }
        log::info!("Nexora Application is shutting down cleanly.");
        if let Some(handle) = self._single_instance_handle.take() {
            #[cfg(windows)]
            unsafe {
                use windows::Win32::Foundation::CloseHandle;
                let _ = windows::Win32::System::Threading::ReleaseMutex(handle);
                let _ = CloseHandle(handle);
            }
        }
    }
}

#[cfg(test)]
pub(crate) fn test_root()->PathBuf{
    static ROOT:std::sync::OnceLock<PathBuf>=std::sync::OnceLock::new();
    ROOT.get_or_init(||std::env::temp_dir().join(format!("nexora-tests-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()))).clone()
}
