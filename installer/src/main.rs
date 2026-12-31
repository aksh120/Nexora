#![windows_subsystem = "windows"]

use std::env;
use std::fs::{self, File};
use std::io::{self, Cursor};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};

use windows::core::{Interface, PCWSTR, PWSTR};
use windows::Win32::Foundation::{BOOL, COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontW, CreatePen, CreateSolidBrush, DeleteObject, DrawTextW, EndPaint,
    FillRect, InvalidateRect, LineTo, MoveToEx, RoundRect, SelectObject,
    SetBkColor, SetBkMode, SetTextColor, TextOutW, DT_CENTER, DT_LEFT, DT_SINGLELINE, DT_VCENTER,
    FW_NORMAL, FW_SEMIBOLD, HBRUSH, HDC, PAINTSTRUCT, PS_SOLID, TRANSPARENT,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
    IPersistFile,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::{
    RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ,
};
use windows::Win32::UI::Controls::{DRAWITEMSTRUCT, ODS_SELECTED};
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
use windows::Win32::UI::Shell::{
    IShellLinkW, SHBrowseForFolderW, SHGetPathFromIDListW, ShellLink, BIF_NEWDIALOGSTYLE,
    BIF_RETURNONLYFSDIRS, BROWSEINFOW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateIconFromResourceEx, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
    DrawIconEx, GetClientRect, GetMessageW, GetSystemMetrics, GetWindowTextW, LoadCursorW,
    LoadIconW, MessageBoxW, PeekMessageW, PostQuitMessage, RegisterClassExW, SendMessageW,
    SetWindowTextW, ShowWindow, TranslateMessage, BS_OWNERDRAW, CS_HREDRAW, CS_VREDRAW, DI_NORMAL,
    ES_AUTOHSCROLL, HCURSOR, HICON, IDC_ARROW, IDI_APPLICATION, LR_DEFAULTCOLOR, MB_ICONERROR,
    MB_OK, MSG, PM_REMOVE, SM_CXSCREEN, SM_CYSCREEN, SW_SHOW, WINDOW_EX_STYLE, WINDOW_STYLE,
    WM_COMMAND, WM_CTLCOLORBTN, WM_CTLCOLOREDIT, WM_CTLCOLORSTATIC, WM_DESTROY, WM_DRAWITEM,
    WM_PAINT, WM_SETFONT,
    WNDCLASSEXW, WS_CHILD, WS_CLIPCHILDREN, WS_MINIMIZEBOX, WS_OVERLAPPED, WS_SYSMENU, WS_TABSTOP,
    WS_VISIBLE,
};

const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const WS_CAPTION: u32 = 0x00C0_0000;

static PAYLOAD_ZIP: &[u8] = include_bytes!("../payload.zip");
static ICON_ICO: &[u8] = include_bytes!("../../assets/branding/icon.ico");

const ID_BTN_PRIMARY: usize = 1001;
const ID_BTN_CANCEL: usize = 1002;
const ID_BTN_BROWSE: usize = 1003;
const ID_CHK_DESKTOP: usize = 1004;
const ID_CHK_START: usize = 1005;
const ID_CHK_LAUNCH: usize = 1006;
const ID_STATUS: usize = 1007;
const ID_PATH_EDIT: usize = 1008;
const ID_BTN_REINSTALL: usize = 1009;

static IS_FINISHED: AtomicBool = AtomicBool::new(false);
static IS_BUSY: AtomicBool = AtomicBool::new(false);
static PROGRESS_PCT: AtomicI32 = AtomicI32::new(0);
static REINSTALL_REQUESTED: AtomicBool = AtomicBool::new(false);

static OPT_DESKTOP: AtomicBool = AtomicBool::new(true);
static OPT_START: AtomicBool = AtomicBool::new(true);
static OPT_LAUNCH: AtomicBool = AtomicBool::new(true);

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn enable_dark_titlebar(hwnd: HWND) {
    unsafe {
        let dark: BOOL = BOOL(1);
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &dark as *const _ as *const _,
            std::mem::size_of::<BOOL>() as u32,
        );
    }
}

fn load_embedded_icon(desired_px: u8) -> Option<HICON> {
    if ICON_ICO.len() < 6 {
        return None;
    }
    let count = u16::from_le_bytes([ICON_ICO[4], ICON_ICO[5]]) as usize;
    if ICON_ICO.len() < 6 + count * 16 || count == 0 {
        return None;
    }
    let mut best: Option<(i32, usize, usize)> = None;
    for i in 0..count {
        let off = 6 + i * 16;
        let w = if ICON_ICO[off] == 0 { 256i32 } else { ICON_ICO[off] as i32 };
        let sz = u32::from_le_bytes(ICON_ICO[off + 8..off + 12].try_into().unwrap()) as usize;
        let img_off = u32::from_le_bytes(ICON_ICO[off + 12..off + 16].try_into().unwrap()) as usize;
        if img_off + sz <= ICON_ICO.len() {
            let diff = (w - desired_px as i32).abs();
            if best.is_none_or(|(bdiff, _, _)| diff < bdiff) {
                best = Some((diff, img_off, sz));
            }
        }
    }
    let (_, img_off, sz) = best?;
    let slice = &ICON_ICO[img_off..img_off + sz];
    unsafe {
        CreateIconFromResourceEx(
            slice,
            true,
            0x0003_0000,
            desired_px as i32,
            desired_px as i32,
            LR_DEFAULTCOLOR,
        )
        .ok()
    }
}

fn get_default_install_dir() -> PathBuf {
    if let Ok(local) = env::var("LOCALAPPDATA") {
        PathBuf::from(local).join("Programs").join("Nexora")
    } else if let Ok(user) = env::var("USERPROFILE") {
        PathBuf::from(user)
            .join("AppData")
            .join("Local")
            .join("Programs")
            .join("Nexora")
    } else {
        PathBuf::from("C:\\Program Files\\Nexora")
    }
}

fn get_desktop_shortcut_path() -> Option<PathBuf> {
    env::var("USERPROFILE")
        .ok()
        .map(|u| PathBuf::from(u).join("Desktop").join("Nexora.lnk"))
}

fn get_start_menu_shortcut_path() -> Option<PathBuf> {
    env::var("APPDATA").ok().map(|appdata| {
        PathBuf::from(appdata)
            .join("Microsoft")
            .join("Windows")
            .join("Start Menu")
            .join("Programs")
            .join("Nexora.lnk")
    })
}

fn run_command_hidden(cmd: &str, args: &[&str]) -> bool {
    let mut command = Command::new(cmd);
    command.args(args);
    command.creation_flags(CREATE_NO_WINDOW);
    command.status().map(|s| s.success()).unwrap_or(false)
}

fn create_shortcut(target: &Path, shortcut_path: &Path, icon_path: &Path, desc: &str) -> bool {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let link_res: windows::core::Result<IShellLinkW> =
            CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER);
        let Ok(link) = link_res else {
            return false;
        };
        let target_w = to_wide(&target.display().to_string());
        let _ = link.SetPath(PCWSTR(target_w.as_ptr()));
        if let Some(parent) = target.parent() {
            let work_w = to_wide(&parent.display().to_string());
            let _ = link.SetWorkingDirectory(PCWSTR(work_w.as_ptr()));
        }
        let desc_w = to_wide(desc);
        let _ = link.SetDescription(PCWSTR(desc_w.as_ptr()));
        let icon_w = to_wide(&icon_path.display().to_string());
        let _ = link.SetIconLocation(PCWSTR(icon_w.as_ptr()), 0);

        if let Ok(pf) = link.cast::<IPersistFile>() {
            let shortcut_w = to_wide(&shortcut_path.display().to_string());
            pf.Save(PCWSTR(shortcut_w.as_ptr()), true).is_ok()
        } else {
            false
        }
    }
}

fn reg_add(root: &str, key: &str, val_name: Option<&str>, val_data: &str) {
    let full_key = format!("{}\\{}", root, key);
    let mut args = vec!["add", &full_key];
    if let Some(name) = val_name {
        args.push("/v");
        args.push(name);
    } else {
        args.push("/ve");
    }
    args.push("/d");
    args.push(val_data);
    args.push("/f");
    run_command_hidden("reg.exe", &args);
}

fn reg_add_dword(root: &str, key: &str, val_name: &str, val_data: u32) {
    let full_key = format!("{}\\{}", root, key);
    let data_str = val_data.to_string();
    let args = [
        "add",
        &full_key,
        "/v",
        val_name,
        "/t",
        "REG_DWORD",
        "/d",
        &data_str,
        "/f",
    ];
    run_command_hidden("reg.exe", &args);
}

fn reg_delete(root: &str, key: &str) {
    let full_key = format!("{}\\{}", root, key);
    run_command_hidden("reg.exe", &["delete", &full_key, "/f"]);
}

fn read_hkcu_string(subkey: &str, value_name: &str) -> Option<String> {
    unsafe {
        let sub_w = to_wide(subkey);
        let val_w = to_wide(value_name);
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(sub_w.as_ptr()), 0, KEY_READ, &mut hkey).is_err() {
            return None;
        }
        let mut buf = [0u8; 1024];
        let mut cb = buf.len() as u32;
        let res = RegQueryValueExW(
            hkey,
            PCWSTR(val_w.as_ptr()),
            None,
            None,
            Some(buf.as_mut_ptr()),
            Some(&mut cb),
        );
        let _ = RegCloseKey(hkey);
        if res.is_err() || cb < 2 {
            return None;
        }
        let u16_len = (cb as usize) / 2;
        let words: Vec<u16> = buf[..u16_len * 2]
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .take_while(|&w| w != 0)
            .collect();
        let s = String::from_utf16_lossy(&words).trim().to_string();
        if s.is_empty() { None } else { Some(s) }
    }
}

fn detect_existing_installation() -> Option<(PathBuf, Option<String>)> {
    let uninst_key = "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Nexora";
    let reg_ver = read_hkcu_string(uninst_key, "DisplayVersion");
    if let Some(loc) = read_hkcu_string(uninst_key, "InstallLocation") {
        let p = PathBuf::from(loc);
        if p.join("Nexora.exe").exists() {
            return Some((p, reg_ver));
        }
    }
    let default_dir = get_default_install_dir();
    if default_dir.join("Nexora.exe").exists() {
        return Some((default_dir, reg_ver));
    }
    None
}

fn browse_for_folder(owner: HWND) -> Option<PathBuf> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let title = to_wide("Choose installation folder");
        let mut display_buf = [0u16; 260];
        let bi = BROWSEINFOW {
            hwndOwner: owner,
            pidlRoot: std::ptr::null_mut(),
            pszDisplayName: PWSTR(display_buf.as_mut_ptr()),
            lpszTitle: PCWSTR(title.as_ptr()),
            ulFlags: BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE,
            lpfn: None,
            lParam: LPARAM(0),
            iImage: 0,
        };
        let pidl = SHBrowseForFolderW(&bi);
        if pidl.is_null() {
            return None;
        }
        let mut path_buf = [0u16; 260];
        let ok = SHGetPathFromIDListW(pidl, &mut path_buf).as_bool();
        CoTaskMemFree(Some(pidl as *const _));
        if !ok {
            return None;
        }
        let end = path_buf.iter().position(|&c| c == 0).unwrap_or(path_buf.len());
        let chosen = String::from_utf16_lossy(&path_buf[..end]);
        if chosen.is_empty() {
            None
        } else {
            let p = PathBuf::from(chosen);
            if p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.eq_ignore_ascii_case("Nexora"))
            {
                Some(p)
            } else {
                Some(p.join("Nexora"))
            }
        }
    }
}

// Only the matching installation receives WM_CLOSE. Its normal close handler
// checkpoints the session. A cancelled or slow shutdown aborts the upgrade.
fn close_installation(dir: &Path) -> bool {
    use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
    use windows::Win32::System::Threading::*;
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetClassNameW, GetWindowThreadProcessId, PostMessageW, WM_CLOSE,
    };
    struct Targets {
        exe: PathBuf,
        processes: Vec<HANDLE>,
    }
    // MainWindowHandle misses hidden windows and only addresses one window per process.
    unsafe extern "system" fn close_matching(hwnd: HWND, param: LPARAM) -> BOOL {
        let targets = &mut *(param.0 as *mut Targets);
        let mut class = [0u16; 128];
        let len = GetClassNameW(hwnd, &mut class);
        if len <= 0 || !String::from_utf16_lossy(&class[..len as usize]).starts_with("Nexora") {
            return BOOL(1);
        }
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 || pid == std::process::id() {
            return BOOL(1);
        }
        let Ok(handle) = OpenProcess(
            PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
            false,
            pid,
        ) else {
            return BOOL(1);
        };
        let mut path = vec![0u16; 32768];
        let mut size = path.len() as u32;
        let matches = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(path.as_mut_ptr()),
            &mut size,
        )
        .is_ok()
            && PathBuf::from(String::from_utf16_lossy(&path[..size as usize]))
                .canonicalize()
                .is_ok_and(|p| p == targets.exe);
        if matches {
            let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
            targets.processes.push(handle);
        } else {
            let _ = CloseHandle(handle);
        }
        BOOL(1)
    }
    let exe = dir.join("Nexora.exe");
    if !exe.is_file() {
        return true;
    }
    let Ok(exe) = exe.canonicalize() else {
        return false;
    };
    let mut targets = Targets {
        exe,
        processes: Vec::new(),
    };
    unsafe {
        let mut ok = EnumWindows(
            Some(close_matching),
            LPARAM(&mut targets as *mut Targets as isize),
        )
        .is_ok();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        for process in targets.processes {
            ok &= WaitForSingleObject(
                process,
                deadline
                    .saturating_duration_since(std::time::Instant::now())
                    .as_millis() as u32,
            ) == WAIT_OBJECT_0;
            let _ = CloseHandle(process);
        }
        ok
    }
}

struct Staging(PathBuf);
impl Drop for Staging {
    fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
}

// Keep user files in custom install directories. Back up only replaced files.
fn publish_files(target: &Path, staged: &Path, files: &[PathBuf]) -> Result<(),String> {
    let backup = target.join(".nexora-rollback");
    fs::create_dir(&backup).map_err(|e| format!("Check previous backup {backup:?}: {e}"))?;
    let mut moved = Vec::new();
    let result = (|| -> io::Result<()> {
        for rel in files {
            let out = target.join(rel);
            let previous = backup.join(rel);
            fs::create_dir_all(out.parent().unwrap())?;
            if out.exists() {
                if !out.is_file() { return Err(io::Error::other("Expected a file")); }
                fs::create_dir_all(previous.parent().unwrap())?;
                fs::rename(&out,&previous)?;
            }
            moved.push((out.clone(),previous));
            fs::rename(staged.join(rel),out)?;
        }
        Ok(())
    })();
    if let Err(e) = result {
        let mut restored = true;
        for (out,previous) in moved.into_iter().rev() {
            if out.exists() { restored &= fs::remove_file(&out).is_ok(); }
            if previous.exists() { restored &= fs::rename(previous,out).is_ok(); }
        }
        if !restored { return Err(format!("Restore files from {backup:?}: {e}")); }
        let _ = fs::remove_dir_all(backup);
        return Err(format!("Upgrade rolled back: {e}"));
    }
    fs::remove_dir_all(backup).map_err(|e| format!("Backup cleanup failed: {e}"))
}

#[test]
fn missing_staged_file_rolls_back() {
    let path = env::temp_dir().join(format!("nexora-rollback-{}",std::process::id()));
    fs::create_dir(&path).unwrap();
    let root = Staging(path);
    let stage = root.0.join("stage");
    fs::create_dir(&stage).unwrap();
    fs::write(root.0.join("a"),"original").unwrap();
    fs::write(stage.join("a"),"replacement").unwrap();
    assert!(publish_files(&root.0,&stage,&["a".into(),"b".into()]).is_err());
    assert_eq!(fs::read_to_string(root.0.join("a")).unwrap(),"original");
}

fn install_engine(
    target_dir: &Path,
    create_desktop: bool,
    create_start: bool,
    register_windows: bool,
    progress_callback: &mut dyn FnMut(i32, &str),
) -> Result<(), String> {
    progress_callback(5, "Preparing target directory");
    fs::create_dir_all(target_dir)
        .map_err(|e| format!("Failed to create directory {:?}: {}", target_dir, e))?;

    let path = target_dir.join(format!(".nexora-stage-{}",std::process::id()));
    fs::create_dir(&path).map_err(|e| e.to_string())?;
    let stage = Staging(path);
    let mut files = Vec::new();
    let cursor = Cursor::new(PAYLOAD_ZIP);
    let mut archive = zip::ZipArchive::new(cursor)
        .map_err(|e| format!("Failed to open embedded package archive: {}", e))?;

    let total_entries = archive.len().max(1);
    let mut total_extracted_bytes: u64 = 0;

    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| format!("Corrupted archive entry #{}: {}", i, e))?;

        let rel_path = match entry.enclosed_name() {
            Some(p) => p.to_path_buf(),
            None => return Err("Invalid archive path".into()),
        };
        let out_path = stage.0.join(&rel_path);

        if entry.is_dir() {
            fs::create_dir_all(&out_path)
                .map_err(|e| format!("Failed to create folder {:?}: {}", out_path, e))?;
            continue;
        }

        if let Some(parent) = out_path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create parent folder {:?}: {}", parent, e))?;
        }

        let pct = 6 + ((i as f64 / total_entries as f64) * 78.0) as i32;
        if i % 6 == 0 || i + 1 == total_entries {
            progress_callback(
                pct,
                &format!("Extracting {} ({}/{})", rel_path.display(), i + 1, total_entries),
            );
        }

        let mut outfile = File::create(&out_path)
            .map_err(|e| format!("Failed to write {:?}: {}", out_path, e))?;
        let copied = io::copy(&mut entry, &mut outfile)
            .map_err(|e| format!("Failed extracting {:?}: {}", out_path, e))?;
        if copied != entry.size() { return Err("Truncated package".into()); }
        files.push(rel_path);
        total_extracted_bytes = total_extracted_bytes.saturating_add(copied);
    }

    let main_exe = target_dir.join("Nexora.exe");
    for required in ["Nexora.exe","assets/branding/icon.ico","WebView2Loader.dll"] {
        if !stage.0.join(required).is_file() { return Err(format!("Package missing {required}")); }
    }
    fs::copy(env::current_exe().map_err(|e|e.to_string())?, stage.0.join("uninstall.exe")).map_err(|e| e.to_string())?;
    files.push("uninstall.exe".into());
    progress_callback(87, "Closing this copy of Nexora");
    if !close_installation(target_dir) { return Err("Close Nexora and retry.".into()); }
    publish_files(target_dir,&stage.0,&files)?;

    let icon_ico = target_dir.join("assets").join("branding").join("icon.ico");

    if create_desktop {
        progress_callback(91, "Creating desktop shortcut");
        if let Some(desktop_lnk) = get_desktop_shortcut_path() {
            create_shortcut(&main_exe, &desktop_lnk, &icon_ico, "Nexora Desktop Browser");
        }
    }

    if create_start {
        progress_callback(94, "Creating Start Menu shortcut");
        if let Some(start_lnk) = get_start_menu_shortcut_path() {
            create_shortcut(&main_exe, &start_lnk, &icon_ico, "Nexora Desktop Browser");
        }
    }

    if register_windows {
        progress_callback(97, "Registering Windows integration");
        let main_exe_str = main_exe.display().to_string();
        let target_dir_str = target_dir.display().to_string();
        let uninst_str = format!("\"{}\"", target_dir.join("uninstall.exe").display());
        let icon_ref = format!("{},0", main_exe_str);
        let est_kb = ((total_extracted_bytes / 1024).max(4096)) as u32;

        let app_paths = "Software\\Microsoft\\Windows\\CurrentVersion\\App Paths\\Nexora.exe";
        reg_add("HKCU", app_paths, None, &main_exe_str);
        reg_add("HKCU", app_paths, Some("Path"), &target_dir_str);

        let uninst_key = "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Nexora";
        reg_add("HKCU", uninst_key, Some("DisplayName"), "Nexora");
        reg_add("HKCU", uninst_key, Some("DisplayVersion"), APP_VERSION);
        reg_add("HKCU", uninst_key, Some("Publisher"), "Akshat Apoorv");
        reg_add("HKCU", uninst_key, Some("DisplayIcon"), &icon_ref);
        reg_add("HKCU", uninst_key, Some("UninstallString"), &uninst_str);
        reg_add("HKCU", uninst_key, Some("QuietUninstallString"), &format!("{} /S", uninst_str));
        reg_add("HKCU", uninst_key, Some("InstallLocation"), &target_dir_str);
        reg_add("HKCU", uninst_key, Some("HelpLink"), "https://github.com/Nexora/Nexora");
        reg_add("HKCU", uninst_key, Some("URLInfoAbout"), "https://github.com/Nexora/Nexora");
        reg_add_dword("HKCU", uninst_key, "EstimatedSize", est_kb);
        reg_add_dword("HKCU", uninst_key, "NoModify", 1);
        reg_add_dword("HKCU", uninst_key, "NoRepair", 1);

        reg_add("HKCU", "Software\\Classes\\nexora", None, "URL:Nexora Protocol");
        reg_add("HKCU", "Software\\Classes\\nexora", Some("URL Protocol"), "");
        reg_add("HKCU", "Software\\Classes\\nexora\\DefaultIcon", None, &icon_ref);
        reg_add(
            "HKCU",
            "Software\\Classes\\nexora\\shell\\open\\command",
            None,
            &format!("\"{}\" \"%1\"", main_exe_str),
        );
    }

    progress_callback(100, &format!("Installed Nexora {}", APP_VERSION));
    Ok(())
}

fn perform_uninstall(install_dir: &Path, shortcuts: bool, registry: bool, progress_callback: &mut dyn FnMut(i32, &str)) {
    progress_callback(15, "Closing running Nexora processes");
    if shortcuts {
    progress_callback(40, "Removing shortcuts");
    if let Some(desktop_lnk) = get_desktop_shortcut_path() {
        let _ = fs::remove_file(desktop_lnk);
    }
    if let Some(start_lnk) = get_start_menu_shortcut_path() {
        let _ = fs::remove_file(start_lnk);
    }

    }
    if registry {
    progress_callback(68, "Removing Windows registry entries");
    reg_delete("HKCU", "Software\\Microsoft\\Windows\\CurrentVersion\\App Paths\\Nexora.exe");
    reg_delete("HKCU", "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Nexora");
    reg_delete("HKCU", "Software\\Classes\\nexora");

    }
    progress_callback(90, "Scheduling installation folder cleanup");
    // Only remove packaged paths. Never recursively delete a chosen install folder.
    let Ok(mut archive) = zip::ZipArchive::new(Cursor::new(PAYLOAD_ZIP)) else { return };
    for i in 0..archive.len() {
        if let Ok(file) = archive.by_index(i) {
            if let Some(rel) = file.enclosed_name() {
                if !file.is_dir() { let _ = fs::remove_file(install_dir.join(rel)); }
            }
        }
    }
    let script = "Start-Sleep -Seconds 2; Remove-Item -LiteralPath $env:NEXORA_UNINSTALL_FILE -Force -ErrorAction SilentlyContinue";
    let mut cmd = Command::new("powershell");
    cmd.env("NEXORA_UNINSTALL_FILE",install_dir.join("uninstall.exe"));
    cmd.args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-Command", script]);
    cmd.creation_flags(CREATE_NO_WINDOW);
    let _ = cmd.spawn();

    progress_callback(100, "Nexora removed from this device");
}

struct UiTheme {
    h_brush_bg: HBRUSH,
    h_brush_surface: HBRUSH,
    h_brush_surface_hover: HBRUSH,
    h_brush_crimson: HBRUSH,
    h_brush_crimson_hover: HBRUSH,
    h_brush_track: HBRUSH,
    h_font_title: isize,
    h_font_sub: isize,
    h_font_body: isize,
    h_font_bold: isize,
    h_icon: HICON,
}

struct InstallerState {
    ui: UiTheme,
    edit_path: HWND,
    btn_browse: HWND,
    chk_desktop: HWND,
    chk_start: HWND,
    chk_launch: HWND,
    status_label: HWND,
    btn_primary: HWND,
    btn_cancel: HWND,
    installed_dir: Option<PathBuf>,
}

struct UninstallerState {
    ui: UiTheme,
    install_dir: PathBuf,
    installed_ver: Option<String>,
    allow_reinstall: bool,
    status_label: HWND,
    btn_primary: HWND,
    btn_reinstall: HWND,
    btn_cancel: HWND,
}

static mut INSTALLER_STATE: Option<InstallerState> = None;
static mut UNINSTALLER_STATE: Option<UninstallerState> = None;

fn read_edit_text(hwnd: HWND) -> String {
    let mut buf = [0u16; 520];
    let len = unsafe { GetWindowTextW(hwnd, &mut buf) } as usize;
    String::from_utf16_lossy(&buf[..len]).trim().to_string()
}

fn draw_rounded_box(hdc: HDC, rc: RECT, fill: HBRUSH, border_color: COLORREF, radius: i32) {
    unsafe {
        let pen = CreatePen(PS_SOLID, 1, border_color);
        let old_pen = SelectObject(hdc, windows::Win32::Graphics::Gdi::HGDIOBJ(pen.0 as *mut _));
        let old_brush = SelectObject(hdc, windows::Win32::Graphics::Gdi::HGDIOBJ(fill.0 as *mut _));
        let _ = RoundRect(hdc, rc.left, rc.top, rc.right, rc.bottom, radius, radius);
        SelectObject(hdc, old_brush);
        SelectObject(hdc, old_pen);
        let _ = DeleteObject(windows::Win32::Graphics::Gdi::HGDIOBJ(pen.0 as *mut _));
    }
}

fn draw_progress_bar(hdc: HDC, track: RECT, ui: &UiTheme) {
    let pct = PROGRESS_PCT.load(Ordering::Relaxed).clamp(0, 100);
    draw_rounded_box(hdc, track, ui.h_brush_track, COLORREF(0x0026262C), 6);
    if pct > 0 {
        let fill_w = (((track.right - track.left) as f64) * (pct as f64 / 100.0)).round() as i32;
        let fill_rc = RECT {
            left: track.left,
            top: track.top,
            right: (track.left + fill_w.max(8)).min(track.right),
            bottom: track.bottom,
        };
        draw_rounded_box(hdc, fill_rc, ui.h_brush_crimson, COLORREF(0x00481DE1), 6);
    }
}

fn draw_custom_checkbox(hdc: HDC, rc: RECT, checked: bool, label: &str, ui: &UiTheme) {
    unsafe {
        FillRect(hdc, &rc, ui.h_brush_bg);
        let box_rc = RECT {
            left: rc.left,
            top: rc.top + ((rc.bottom - rc.top) - 16) / 2,
            right: rc.left + 16,
            bottom: rc.top + ((rc.bottom - rc.top) - 16) / 2 + 16,
        };
        if checked {
            draw_rounded_box(hdc, box_rc, ui.h_brush_crimson, COLORREF(0x00481DE1), 4);
            let check_pen = CreatePen(PS_SOLID, 2, COLORREF(0x00FFFFFF));
            let old_pen = SelectObject(hdc, windows::Win32::Graphics::Gdi::HGDIOBJ(check_pen.0 as *mut _));
            let _ = MoveToEx(hdc, box_rc.left + 4, box_rc.top + 8, None);
            let _ = LineTo(hdc, box_rc.left + 7, box_rc.top + 11);
            let _ = LineTo(hdc, box_rc.left + 12, box_rc.top + 5);
            SelectObject(hdc, old_pen);
            let _ = DeleteObject(windows::Win32::Graphics::Gdi::HGDIOBJ(check_pen.0 as *mut _));
        } else {
            draw_rounded_box(hdc, box_rc, ui.h_brush_surface, COLORREF(0x003F3F46), 4);
        }

        SelectObject(hdc, windows::Win32::Graphics::Gdi::HGDIOBJ(ui.h_font_body as *mut _));
        SetBkMode(hdc, TRANSPARENT);
        SetTextColor(hdc, COLORREF(0x00E4E4E7));
        let mut lbl_w = to_wide(label);
        let len = lbl_w.len() - 1;
        let mut tr = RECT {
            left: rc.left + 26,
            top: rc.top,
            right: rc.right,
            bottom: rc.bottom,
        };
        let _ = DrawTextW(hdc, &mut lbl_w[..len], &mut tr, DT_LEFT | DT_VCENTER | DT_SINGLELINE);
    }
}

fn draw_button(hdc: HDC, rc: RECT, is_primary: bool, is_pressed: bool, text: &str, ui: &UiTheme) {
    unsafe {
        FillRect(hdc, &rc, ui.h_brush_bg);
        if is_primary {
            let brush = if is_pressed { ui.h_brush_crimson_hover } else { ui.h_brush_crimson };
            draw_rounded_box(hdc, rc, brush, COLORREF(0x00481DE1), 6);
            SelectObject(hdc, windows::Win32::Graphics::Gdi::HGDIOBJ(ui.h_font_bold as *mut _));
            SetTextColor(hdc, COLORREF(0x00FAFAFA));
        } else {
            let brush = if is_pressed { ui.h_brush_surface_hover } else { ui.h_brush_surface };
            draw_rounded_box(hdc, rc, brush, COLORREF(0x0032323A), 6);
            SelectObject(hdc, windows::Win32::Graphics::Gdi::HGDIOBJ(ui.h_font_body as *mut _));
            SetTextColor(hdc, COLORREF(0x00E4E4E7));
        }
        SetBkMode(hdc, TRANSPARENT);
        let mut w = to_wide(text);
        let len = w.len() - 1;
        let mut tr = rc;
        let _ = DrawTextW(hdc, &mut w[..len], &mut tr, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
    }
}

fn create_theme(h_instance: HINSTANCE) -> UiTheme {
    unsafe {
        let h_brush_bg = CreateSolidBrush(COLORREF(0x00141111));       // #111114
        let h_brush_surface = CreateSolidBrush(COLORREF(0x001B1717));  // #17171B
        let h_brush_surface_hover = CreateSolidBrush(COLORREF(0x00242020));
        let h_brush_crimson = CreateSolidBrush(COLORREF(0x00481DE1));  // #E11D48
        let h_brush_crimson_hover = CreateSolidBrush(COLORREF(0x003C12BE));
        let h_brush_track = CreateSolidBrush(COLORREF(0x00221C1C));    // #1C1C22

        let font_title = CreateFontW(-20, 0, 0, 0, FW_SEMIBOLD.0 as i32, 0, 0, 0, 0, 0, 0, 5, 0, PCWSTR(to_wide("Segoe UI").as_ptr()));
        let font_sub = CreateFontW(-12, 0, 0, 0, FW_NORMAL.0 as i32, 0, 0, 0, 0, 0, 0, 5, 0, PCWSTR(to_wide("Segoe UI").as_ptr()));
        let font_body = CreateFontW(-13, 0, 0, 0, FW_NORMAL.0 as i32, 0, 0, 0, 0, 0, 0, 5, 0, PCWSTR(to_wide("Segoe UI").as_ptr()));
        let font_bold = CreateFontW(-13, 0, 0, 0, FW_SEMIBOLD.0 as i32, 0, 0, 0, 0, 0, 0, 5, 0, PCWSTR(to_wide("Segoe UI").as_ptr()));

        let h_icon = load_embedded_icon(48)
            .or_else(|| LoadIconW(h_instance, PCWSTR(1 as *const u16)).ok())
            .unwrap_or_else(|| LoadIconW(HINSTANCE(std::ptr::null_mut()), IDI_APPLICATION).unwrap_or_default());

        UiTheme {
            h_brush_bg,
            h_brush_surface,
            h_brush_surface_hover,
            h_brush_crimson,
            h_brush_crimson_hover,
            h_brush_track,
            h_font_title: font_title.0 as isize,
            h_font_sub: font_sub.0 as isize,
            h_font_body: font_body.0 as isize,
            h_font_bold: font_bold.0 as isize,
            h_icon,
        }
    }
}

fn destroy_theme(ui: &UiTheme) {
    unsafe {
        let _ = DeleteObject(windows::Win32::Graphics::Gdi::HGDIOBJ(ui.h_brush_bg.0 as *mut _));
        let _ = DeleteObject(windows::Win32::Graphics::Gdi::HGDIOBJ(ui.h_brush_surface.0 as *mut _));
        let _ = DeleteObject(windows::Win32::Graphics::Gdi::HGDIOBJ(ui.h_brush_surface_hover.0 as *mut _));
        let _ = DeleteObject(windows::Win32::Graphics::Gdi::HGDIOBJ(ui.h_brush_crimson.0 as *mut _));
        let _ = DeleteObject(windows::Win32::Graphics::Gdi::HGDIOBJ(ui.h_brush_crimson_hover.0 as *mut _));
        let _ = DeleteObject(windows::Win32::Graphics::Gdi::HGDIOBJ(ui.h_brush_track.0 as *mut _));
        let _ = DeleteObject(windows::Win32::Graphics::Gdi::HGDIOBJ(ui.h_font_title as *mut _));
        let _ = DeleteObject(windows::Win32::Graphics::Gdi::HGDIOBJ(ui.h_font_sub as *mut _));
        let _ = DeleteObject(windows::Win32::Graphics::Gdi::HGDIOBJ(ui.h_font_body as *mut _));
        let _ = DeleteObject(windows::Win32::Graphics::Gdi::HGDIOBJ(ui.h_font_bold as *mut _));
    }
}

unsafe extern "system" fn installer_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            if let Some(ref st) = INSTALLER_STATE {
                let mut rect = RECT::default();
                let _ = GetClientRect(hwnd, &mut rect);
                FillRect(hdc, &rect, st.ui.h_brush_bg);

                if !st.ui.h_icon.is_invalid() {
                    let _ = DrawIconEx(hdc, 28, 24, st.ui.h_icon, 44, 44, 0, HBRUSH(std::ptr::null_mut()), DI_NORMAL);
                }

                SetBkMode(hdc, TRANSPARENT);
                SelectObject(hdc, windows::Win32::Graphics::Gdi::HGDIOBJ(st.ui.h_font_title as *mut _));
                SetTextColor(hdc, COLORREF(0x00FAFAFA));
                let title_w = to_wide("Nexora");
                let _ = TextOutW(hdc, 84, 22, &title_w[..title_w.len() - 1]);

                SelectObject(hdc, windows::Win32::Graphics::Gdi::HGDIOBJ(st.ui.h_font_sub as *mut _));
                SetTextColor(hdc, COLORREF(0x00988E8E));
                let meta_w = to_wide(&format!("Version {} · Windows x64", APP_VERSION));
                let _ = TextOutW(hdc, 84, 48, &meta_w[..meta_w.len() - 1]);

                // Top hairline
                let pen = CreatePen(PS_SOLID, 1, COLORREF(0x002A2424));
                let old_pen = SelectObject(hdc, windows::Win32::Graphics::Gdi::HGDIOBJ(pen.0 as *mut _));
                let _ = MoveToEx(hdc, 28, 84, None);
                let _ = LineTo(hdc, 532, 84);

                // Quiet bundled runtime summary bar
                draw_rounded_box(
                    hdc,
                    RECT { left: 28, top: 100, right: 532, bottom: 144 },
                    st.ui.h_brush_surface,
                    COLORREF(0x002C2626),
                    8,
                );
                SelectObject(hdc, windows::Win32::Graphics::Gdi::HGDIOBJ(st.ui.h_font_bold as *mut _));
                SetTextColor(hdc, COLORREF(0x00E7E4E4));
                let eng_w = to_wide("Core Browser · Ultralight WebKit · Servo Rust");
                let _ = TextOutW(hdc, 40, 114, &eng_w[..eng_w.len() - 1]);

                SelectObject(hdc, windows::Win32::Graphics::Gdi::HGDIOBJ(st.ui.h_font_sub as *mut _));
                SetTextColor(hdc, COLORREF(0x00988E8E));
                let sz_w = to_wide("~362 MB on disk");
                let _ = TextOutW(hdc, 428, 115, &sz_w[..sz_w.len() - 1]);

                // Install location label & dark input frame
                SelectObject(hdc, windows::Win32::Graphics::Gdi::HGDIOBJ(st.ui.h_font_bold as *mut _));
                SetTextColor(hdc, COLORREF(0x00D8D4D4));
                let loc_w = to_wide("Install location");
                let _ = TextOutW(hdc, 28, 160, &loc_w[..loc_w.len() - 1]);

                draw_rounded_box(
                    hdc,
                    RECT { left: 28, top: 184, right: 432, bottom: 216 },
                    st.ui.h_brush_surface,
                    COLORREF(0x00322C2C),
                    6,
                );

                // Progress bar
                draw_progress_bar(hdc, RECT { left: 28, top: 344, right: 532, bottom: 350 }, &st.ui);

                // Footer hairline
                let _ = MoveToEx(hdc, 28, 384, None);
                let _ = LineTo(hdc, 532, 384);
                SelectObject(hdc, old_pen);
                let _ = DeleteObject(windows::Win32::Graphics::Gdi::HGDIOBJ(pen.0 as *mut _));
            }
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }

        WM_CTLCOLORSTATIC => {
            let hdc = HDC(wparam.0 as *mut _);
            SetBkMode(hdc, TRANSPARENT);
            SetTextColor(hdc, COLORREF(0x00988E8E));
            if let Some(ref st) = INSTALLER_STATE {
                LRESULT(st.ui.h_brush_bg.0 as isize)
            } else {
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
        }

        WM_CTLCOLOREDIT => {
            let hdc = HDC(wparam.0 as *mut _);
            SetBkColor(hdc, COLORREF(0x001B1717));
            SetTextColor(hdc, COLORREF(0x00FAFAFA));
            if let Some(ref st) = INSTALLER_STATE {
                LRESULT(st.ui.h_brush_surface.0 as isize)
            } else {
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
        }

        WM_CTLCOLORBTN => {
            if let Some(ref st) = INSTALLER_STATE {
                LRESULT(st.ui.h_brush_bg.0 as isize)
            } else {
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
        }

        WM_DRAWITEM => {
            let dis = &*(lparam.0 as *const DRAWITEMSTRUCT);
            let hdc = dis.hDC;
            let is_pressed = (dis.itemState.0 & ODS_SELECTED.0) != 0;
            if let Some(ref st) = INSTALLER_STATE {
                match dis.CtlID as usize {
                    ID_BTN_PRIMARY => {
                        let txt = if IS_FINISHED.load(Ordering::SeqCst) {
                            "Finish"
                        } else if IS_BUSY.load(Ordering::SeqCst) {
                            "Installing..."
                        } else {
                            "Install"
                        };
                        draw_button(hdc, dis.rcItem, true, is_pressed, txt, &st.ui);
                        return LRESULT(1);
                    }
                    ID_BTN_CANCEL => {
                        draw_button(hdc, dis.rcItem, false, is_pressed, "Cancel", &st.ui);
                        return LRESULT(1);
                    }
                    ID_BTN_BROWSE => {
                        draw_button(hdc, dis.rcItem, false, is_pressed, "Browse", &st.ui);
                        return LRESULT(1);
                    }
                    ID_CHK_DESKTOP => {
                        draw_custom_checkbox(hdc, dis.rcItem, OPT_DESKTOP.load(Ordering::Relaxed), "Create desktop shortcut", &st.ui);
                        return LRESULT(1);
                    }
                    ID_CHK_START => {
                        draw_custom_checkbox(hdc, dis.rcItem, OPT_START.load(Ordering::Relaxed), "Create Start Menu shortcut", &st.ui);
                        return LRESULT(1);
                    }
                    ID_CHK_LAUNCH => {
                        draw_custom_checkbox(hdc, dis.rcItem, OPT_LAUNCH.load(Ordering::Relaxed), "Launch Nexora after setup", &st.ui);
                        return LRESULT(1);
                    }
                    _ => {}
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }

        WM_COMMAND => {
            let id = (wparam.0 & 0xFFFF) as usize;
            match id {
                ID_CHK_DESKTOP if !IS_BUSY.load(Ordering::SeqCst) => {
                    OPT_DESKTOP.fetch_xor(true, Ordering::Relaxed);
                    if let Some(ref st) = INSTALLER_STATE {
                        let _ = InvalidateRect(st.chk_desktop, None, false);
                    }
                }
                ID_CHK_START if !IS_BUSY.load(Ordering::SeqCst) => {
                    OPT_START.fetch_xor(true, Ordering::Relaxed);
                    if let Some(ref st) = INSTALLER_STATE {
                        let _ = InvalidateRect(st.chk_start, None, false);
                    }
                }
                ID_CHK_LAUNCH if !IS_BUSY.load(Ordering::SeqCst) => {
                    OPT_LAUNCH.fetch_xor(true, Ordering::Relaxed);
                    if let Some(ref st) = INSTALLER_STATE {
                        let _ = InvalidateRect(st.chk_launch, None, false);
                    }
                }
                ID_BTN_CANCEL if !IS_BUSY.load(Ordering::SeqCst) => {
                    let _ = DestroyWindow(hwnd);
                }
                ID_BTN_BROWSE if !IS_BUSY.load(Ordering::SeqCst) => {
                    if let Some(ref st) = INSTALLER_STATE {
                        if let Some(chosen) = browse_for_folder(hwnd) {
                            let w = to_wide(&chosen.display().to_string());
                            let _ = SetWindowTextW(st.edit_path, PCWSTR(w.as_ptr()));
                        }
                    }
                }
                ID_BTN_PRIMARY => {
                    if IS_FINISHED.load(Ordering::SeqCst) {
                        if let Some(ref st) = INSTALLER_STATE {
                            if OPT_LAUNCH.load(Ordering::Relaxed) {
                                let dir = st.installed_dir.clone().unwrap_or_else(get_default_install_dir);
                                let _ = Command::new(dir.join("Nexora.exe")).spawn();
                            }
                        }
                        let _ = DestroyWindow(hwnd);
                        return LRESULT(0);
                    }

                    if let Some(ref mut st) = INSTALLER_STATE {
                        IS_BUSY.store(true, Ordering::SeqCst);
                        let _ = EnableWindow(st.btn_primary, BOOL(0));
                        let _ = EnableWindow(st.btn_cancel, BOOL(0));
                        let _ = EnableWindow(st.btn_browse, BOOL(0));
                        let _ = EnableWindow(st.edit_path, BOOL(0));

                        let raw_dir = read_edit_text(st.edit_path);
                        let target_dir = if raw_dir.is_empty() {
                            get_default_install_dir()
                        } else {
                            PathBuf::from(raw_dir)
                        };
                        let status_hwnd = st.status_label;
                        let progress_rc = RECT { left: 28, top: 342, right: 532, bottom: 352 };

                        let mut cb = |pct: i32, text: &str| {
                            PROGRESS_PCT.store(pct, Ordering::Relaxed);
                            let w = to_wide(text);
                            let _ = SetWindowTextW(status_hwnd, PCWSTR(w.as_ptr()));
                            let _ = InvalidateRect(hwnd, Some(&progress_rc), false);
                            let mut m = MSG::default();
                            while PeekMessageW(&mut m, HWND(std::ptr::null_mut()), 0, 0, PM_REMOVE).as_bool() {
                                let _ = TranslateMessage(&m);
                                DispatchMessageW(&m);
                            }
                        };

                        match install_engine(
                            &target_dir,
                            OPT_DESKTOP.load(Ordering::Relaxed),
                            OPT_START.load(Ordering::Relaxed),
                            true,
                            &mut cb,
                        ) {
                            Ok(()) => {
                                IS_BUSY.store(false, Ordering::SeqCst);
                                IS_FINISHED.store(true, Ordering::SeqCst);
                                st.installed_dir = Some(target_dir);
                                let _ = EnableWindow(st.btn_primary, BOOL(1));
                                let _ = InvalidateRect(st.btn_primary, None, false);
                            }
                            Err(e) => {
                                IS_BUSY.store(false, Ordering::SeqCst);
                                let title = to_wide("Installation failed");
                                let err_w = to_wide(&e);
                                MessageBoxW(hwnd, PCWSTR(err_w.as_ptr()), PCWSTR(title.as_ptr()), MB_OK | MB_ICONERROR);
                                let _ = EnableWindow(st.btn_primary, BOOL(1));
                                let _ = EnableWindow(st.btn_cancel, BOOL(1));
                                let _ = EnableWindow(st.btn_browse, BOOL(1));
                                let _ = EnableWindow(st.edit_path, BOOL(1));
                            }
                        }
                    }
                }
                _ => {}
            }
            LRESULT(0)
        }

        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }

        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe extern "system" fn uninstaller_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            if let Some(ref st) = UNINSTALLER_STATE {
                let mut rect = RECT::default();
                let _ = GetClientRect(hwnd, &mut rect);
                FillRect(hdc, &rect, st.ui.h_brush_bg);

                if !st.ui.h_icon.is_invalid() {
                    let _ = DrawIconEx(hdc, 28, 24, st.ui.h_icon, 44, 44, 0, HBRUSH(std::ptr::null_mut()), DI_NORMAL);
                }

                SetBkMode(hdc, TRANSPARENT);
                SelectObject(hdc, windows::Win32::Graphics::Gdi::HGDIOBJ(st.ui.h_font_title as *mut _));
                SetTextColor(hdc, COLORREF(0x00FAFAFA));
                let heading = if st.allow_reinstall { "Nexora is installed" } else { "Uninstall Nexora" };
                let title_w = to_wide(heading);
                let _ = TextOutW(hdc, 84, 22, &title_w[..title_w.len() - 1]);

                SelectObject(hdc, windows::Win32::Graphics::Gdi::HGDIOBJ(st.ui.h_font_sub as *mut _));
                SetTextColor(hdc, COLORREF(0x00988E8E));
                let ver_display = st.installed_ver.as_deref().unwrap_or(APP_VERSION);
                let meta_w = to_wide(&format!("Installed version {} · Windows x64", ver_display));
                let _ = TextOutW(hdc, 84, 48, &meta_w[..meta_w.len() - 1]);

                let pen = CreatePen(PS_SOLID, 1, COLORREF(0x002A2424));
                let old_pen = SelectObject(hdc, windows::Win32::Graphics::Gdi::HGDIOBJ(pen.0 as *mut _));
                let _ = MoveToEx(hdc, 28, 84, None);
                let _ = LineTo(hdc, 472, 84);

                draw_rounded_box(
                    hdc,
                    RECT { left: 28, top: 100, right: 472, bottom: 164 },
                    st.ui.h_brush_surface,
                    COLORREF(0x002C2626),
                    8,
                );
                SelectObject(hdc, windows::Win32::Graphics::Gdi::HGDIOBJ(st.ui.h_font_body as *mut _));
                SetTextColor(hdc, COLORREF(0x00E4E4E7));
                let line1 = to_wide("Removes Nexora, bundled engines, shortcuts, and registry entries");
                let _ = TextOutW(hdc, 40, 114, &line1[..line1.len() - 1]);

                SelectObject(hdc, windows::Win32::Graphics::Gdi::HGDIOBJ(st.ui.h_font_sub as *mut _));
                SetTextColor(hdc, COLORREF(0x00988E8E));
                let line2 = to_wide(&st.install_dir.display().to_string());
                let _ = TextOutW(hdc, 40, 136, &line2[..line2.len() - 1]);

                draw_progress_bar(hdc, RECT { left: 28, top: 184, right: 472, bottom: 190 }, &st.ui);

                let _ = MoveToEx(hdc, 28, 224, None);
                let _ = LineTo(hdc, 472, 224);
                SelectObject(hdc, old_pen);
                let _ = DeleteObject(windows::Win32::Graphics::Gdi::HGDIOBJ(pen.0 as *mut _));
            }
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }

        WM_CTLCOLORSTATIC => {
            let hdc = HDC(wparam.0 as *mut _);
            SetBkMode(hdc, TRANSPARENT);
            SetTextColor(hdc, COLORREF(0x00988E8E));
            if let Some(ref st) = UNINSTALLER_STATE {
                LRESULT(st.ui.h_brush_bg.0 as isize)
            } else {
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
        }

        WM_CTLCOLORBTN => {
            if let Some(ref st) = UNINSTALLER_STATE {
                LRESULT(st.ui.h_brush_bg.0 as isize)
            } else {
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
        }

        WM_DRAWITEM => {
            let dis = &*(lparam.0 as *const DRAWITEMSTRUCT);
            let hdc = dis.hDC;
            let is_pressed = (dis.itemState.0 & ODS_SELECTED.0) != 0;
            if let Some(ref st) = UNINSTALLER_STATE {
                match dis.CtlID as usize {
                    ID_BTN_PRIMARY => {
                        let txt = if IS_FINISHED.load(Ordering::SeqCst) {
                            "Close"
                        } else if IS_BUSY.load(Ordering::SeqCst) {
                            "Removing..."
                        } else {
                            "Uninstall"
                        };
                        draw_button(hdc, dis.rcItem, true, is_pressed, txt, &st.ui);
                        return LRESULT(1);
                    }
                    ID_BTN_REINSTALL => {
                        draw_button(hdc, dis.rcItem, false, is_pressed, "Reinstall", &st.ui);
                        return LRESULT(1);
                    }
                    ID_BTN_CANCEL => {
                        draw_button(hdc, dis.rcItem, false, is_pressed, "Cancel", &st.ui);
                        return LRESULT(1);
                    }
                    _ => {}
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }

        WM_COMMAND => {
            let id = (wparam.0 & 0xFFFF) as usize;
            if id == ID_BTN_CANCEL && !IS_BUSY.load(Ordering::SeqCst) {
                let _ = DestroyWindow(hwnd);
            } else if id == ID_BTN_REINSTALL && !IS_BUSY.load(Ordering::SeqCst) {
                REINSTALL_REQUESTED.store(true, Ordering::SeqCst);
                let _ = DestroyWindow(hwnd);
            } else if id == ID_BTN_PRIMARY {
                if IS_FINISHED.load(Ordering::SeqCst) {
                    let _ = DestroyWindow(hwnd);
                    return LRESULT(0);
                }
                if let Some(ref st) = UNINSTALLER_STATE {
                    IS_BUSY.store(true, Ordering::SeqCst);
                    let _ = EnableWindow(st.btn_primary, BOOL(0));
                    let _ = EnableWindow(st.btn_cancel, BOOL(0));
                    if !st.btn_reinstall.0.is_null() {
                        let _ = EnableWindow(st.btn_reinstall, BOOL(0));
                    }
                    let status_hwnd = st.status_label;
                    let progress_rc = RECT { left: 28, top: 182, right: 472, bottom: 192 };
                    let mut cb = |pct: i32, text: &str| {
                        PROGRESS_PCT.store(pct, Ordering::Relaxed);
                        let w = to_wide(text);
                        let _ = SetWindowTextW(status_hwnd, PCWSTR(w.as_ptr()));
                        let _ = InvalidateRect(hwnd, Some(&progress_rc), false);
                        let mut m = MSG::default();
                        while PeekMessageW(&mut m, HWND(std::ptr::null_mut()), 0, 0, PM_REMOVE).as_bool() {
                            let _ = TranslateMessage(&m);
                            DispatchMessageW(&m);
                        }
                    };
                    if !close_installation(&st.install_dir) {
                        cb(0,"Close Nexora and retry");
                        IS_BUSY.store(false, Ordering::SeqCst);
                        let _ = EnableWindow(st.btn_primary, BOOL(1));
                        let _ = EnableWindow(st.btn_cancel, BOOL(1));
                        return LRESULT(0);
                    }
                    perform_uninstall(&st.install_dir, true, true, &mut cb);
                    IS_BUSY.store(false, Ordering::SeqCst);
                    IS_FINISHED.store(true, Ordering::SeqCst);
                    let _ = EnableWindow(st.btn_primary, BOOL(1));
                    let _ = InvalidateRect(st.btn_primary, None, false);
                }
            }
            LRESULT(0)
        }

        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }

        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn run_installer_gui(initial_dir: Option<PathBuf>) {
    IS_FINISHED.store(false, Ordering::SeqCst);
    IS_BUSY.store(false, Ordering::SeqCst);
    PROGRESS_PCT.store(0, Ordering::SeqCst);
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let h_instance = GetModuleHandleW(PCWSTR(std::ptr::null())).unwrap_or_default();
        let ui = create_theme(h_instance.into());
        let h_icon_sm = load_embedded_icon(16).unwrap_or(ui.h_icon);
        let h_cursor = LoadCursorW(HINSTANCE(std::ptr::null_mut()), IDC_ARROW).unwrap_or(HCURSOR(std::ptr::null_mut()));
        let class_name = to_wide("NexoraSetupWindowClass");

        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(installer_wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: h_instance.into(),
            hIcon: ui.h_icon,
            hCursor: h_cursor,
            hbrBackground: ui.h_brush_bg,
            lpszMenuName: PCWSTR(std::ptr::null()),
            lpszClassName: PCWSTR(class_name.as_ptr()),
            hIconSm: h_icon_sm,
        };
        RegisterClassExW(&wc);

        let win_w = 576;
        let win_h = 478;
        let x = (GetSystemMetrics(SM_CXSCREEN) - win_w) / 2;
        let y = (GetSystemMetrics(SM_CYSCREEN) - win_h) / 2;

        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            PCWSTR(class_name.as_ptr()),
            PCWSTR(to_wide(&format!("Nexora Setup {}", APP_VERSION)).as_ptr()),
            WINDOW_STYLE(WS_OVERLAPPED.0 | WS_CAPTION | WS_SYSMENU.0 | WS_MINIMIZEBOX.0 | WS_CLIPCHILDREN.0),
            x,
            y,
            win_w,
            win_h,
            HWND(std::ptr::null_mut()),
            windows::Win32::UI::WindowsAndMessaging::HMENU(std::ptr::null_mut()),
            h_instance,
            None,
        ).unwrap();
        enable_dark_titlebar(hwnd);

        let default_dir_wide = to_wide(
            &initial_dir
                .unwrap_or_else(get_default_install_dir)
                .display()
                .to_string(),
        );
        let edit_path = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            PCWSTR(to_wide("EDIT").as_ptr()),
            PCWSTR(default_dir_wide.as_ptr()),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(ES_AUTOHSCROLL as u32),
            38,
            191,
            386,
            18,
            hwnd,
            windows::Win32::UI::WindowsAndMessaging::HMENU(ID_PATH_EDIT as *mut _),
            h_instance,
            None,
        ).unwrap();
        SendMessageW(edit_path, WM_SETFONT, WPARAM(ui.h_font_body as usize), LPARAM(1));

        let btn_browse = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            PCWSTR(to_wide("BUTTON").as_ptr()),
            PCWSTR(to_wide("Browse").as_ptr()),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(BS_OWNERDRAW as u32),
            440,
            184,
            92,
            32,
            hwnd,
            windows::Win32::UI::WindowsAndMessaging::HMENU(ID_BTN_BROWSE as *mut _),
            h_instance,
            None,
        ).unwrap();

        let chk_desktop = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            PCWSTR(to_wide("BUTTON").as_ptr()),
            PCWSTR::null(),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(BS_OWNERDRAW as u32),
            28,
            232,
            360,
            28,
            hwnd,
            windows::Win32::UI::WindowsAndMessaging::HMENU(ID_CHK_DESKTOP as *mut _),
            h_instance,
            None,
        ).unwrap();

        let chk_start = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            PCWSTR(to_wide("BUTTON").as_ptr()),
            PCWSTR::null(),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(BS_OWNERDRAW as u32),
            28,
            264,
            360,
            28,
            hwnd,
            windows::Win32::UI::WindowsAndMessaging::HMENU(ID_CHK_START as *mut _),
            h_instance,
            None,
        ).unwrap();

        let chk_launch = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            PCWSTR(to_wide("BUTTON").as_ptr()),
            PCWSTR::null(),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(BS_OWNERDRAW as u32),
            28,
            296,
            360,
            28,
            hwnd,
            windows::Win32::UI::WindowsAndMessaging::HMENU(ID_CHK_LAUNCH as *mut _),
            h_instance,
            None,
        ).unwrap();

        let status_label = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            PCWSTR(to_wide("STATIC").as_ptr()),
            PCWSTR(to_wide("Ready to install").as_ptr()),
            WS_CHILD | WS_VISIBLE,
            28,
            358,
            504,
            18,
            hwnd,
            windows::Win32::UI::WindowsAndMessaging::HMENU(ID_STATUS as *mut _),
            h_instance,
            None,
        ).unwrap();
        SendMessageW(status_label, WM_SETFONT, WPARAM(ui.h_font_sub as usize), LPARAM(1));

        let btn_cancel = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            PCWSTR(to_wide("BUTTON").as_ptr()),
            PCWSTR::null(),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(BS_OWNERDRAW as u32),
            324,
            396,
            84,
            36,
            hwnd,
            windows::Win32::UI::WindowsAndMessaging::HMENU(ID_BTN_CANCEL as *mut _),
            h_instance,
            None,
        ).unwrap();

        let btn_primary = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            PCWSTR(to_wide("BUTTON").as_ptr()),
            PCWSTR::null(),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(BS_OWNERDRAW as u32),
            416,
            396,
            116,
            36,
            hwnd,
            windows::Win32::UI::WindowsAndMessaging::HMENU(ID_BTN_PRIMARY as *mut _),
            h_instance,
            None,
        ).unwrap();

        INSTALLER_STATE = Some(InstallerState {
            ui,
            edit_path,
            btn_browse,
            chk_desktop,
            chk_start,
            chk_launch,
            status_label,
            btn_primary,
            btn_cancel,
            installed_dir: None,
        });

        let _ = ShowWindow(hwnd, SW_SHOW);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, HWND(std::ptr::null_mut()), 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        if let Some(ref st) = INSTALLER_STATE {
            destroy_theme(&st.ui);
        }
    }
}

fn run_uninstaller_gui(install_dir: PathBuf, installed_ver: Option<String>, allow_reinstall: bool) -> bool {
    IS_FINISHED.store(false, Ordering::SeqCst);
    IS_BUSY.store(false, Ordering::SeqCst);
    PROGRESS_PCT.store(0, Ordering::SeqCst);
    REINSTALL_REQUESTED.store(false, Ordering::SeqCst);
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let h_instance = GetModuleHandleW(PCWSTR(std::ptr::null())).unwrap_or_default();
        let ui = create_theme(h_instance.into());
        let h_icon_sm = load_embedded_icon(16).unwrap_or(ui.h_icon);
        let h_cursor = LoadCursorW(HINSTANCE(std::ptr::null_mut()), IDC_ARROW).unwrap_or(HCURSOR(std::ptr::null_mut()));
        let class_name = to_wide("NexoraUninstallWindowClass");

        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(uninstaller_wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: h_instance.into(),
            hIcon: ui.h_icon,
            hCursor: h_cursor,
            hbrBackground: ui.h_brush_bg,
            lpszMenuName: PCWSTR(std::ptr::null()),
            lpszClassName: PCWSTR(class_name.as_ptr()),
            hIconSm: h_icon_sm,
        };
        RegisterClassExW(&wc);

        let win_w = 516;
        let win_h = 318;
        let x = (GetSystemMetrics(SM_CXSCREEN) - win_w) / 2;
        let y = (GetSystemMetrics(SM_CYSCREEN) - win_h) / 2;

        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            PCWSTR(class_name.as_ptr()),
            PCWSTR(to_wide("Uninstall Nexora").as_ptr()),
            WINDOW_STYLE(WS_OVERLAPPED.0 | WS_CAPTION | WS_SYSMENU.0 | WS_MINIMIZEBOX.0 | WS_CLIPCHILDREN.0),
            x,
            y,
            win_w,
            win_h,
            HWND(std::ptr::null_mut()),
            windows::Win32::UI::WindowsAndMessaging::HMENU(std::ptr::null_mut()),
            h_instance,
            None,
        ).unwrap();
        enable_dark_titlebar(hwnd);

        let status_label = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            PCWSTR(to_wide("STATIC").as_ptr()),
            PCWSTR(to_wide("Ready to uninstall").as_ptr()),
            WS_CHILD | WS_VISIBLE,
            28,
            198,
            444,
            18,
            hwnd,
            windows::Win32::UI::WindowsAndMessaging::HMENU(ID_STATUS as *mut _),
            h_instance,
            None,
        ).unwrap();
        SendMessageW(status_label, WM_SETFONT, WPARAM(ui.h_font_sub as usize), LPARAM(1));

        let btn_reinstall = if allow_reinstall {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                PCWSTR(to_wide("BUTTON").as_ptr()),
                PCWSTR::null(),
                WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(BS_OWNERDRAW as u32),
                168,
                236,
                88,
                36,
                hwnd,
                windows::Win32::UI::WindowsAndMessaging::HMENU(ID_BTN_REINSTALL as *mut _),
                h_instance,
                None,
            ).unwrap()
        } else {
            HWND::default()
        };

        let btn_cancel = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            PCWSTR(to_wide("BUTTON").as_ptr()),
            PCWSTR::null(),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(BS_OWNERDRAW as u32),
            264,
            236,
            84,
            36,
            hwnd,
            windows::Win32::UI::WindowsAndMessaging::HMENU(ID_BTN_CANCEL as *mut _),
            h_instance,
            None,
        ).unwrap();

        let btn_primary = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            PCWSTR(to_wide("BUTTON").as_ptr()),
            PCWSTR::null(),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(BS_OWNERDRAW as u32),
            356,
            236,
            116,
            36,
            hwnd,
            windows::Win32::UI::WindowsAndMessaging::HMENU(ID_BTN_PRIMARY as *mut _),
            h_instance,
            None,
        ).unwrap();

        UNINSTALLER_STATE = Some(UninstallerState {
            ui,
            install_dir,
            installed_ver,
            allow_reinstall,
            status_label,
            btn_primary,
            btn_reinstall,
            btn_cancel,
        });

        let _ = ShowWindow(hwnd, SW_SHOW);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, HWND(std::ptr::null_mut()), 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        if let Some(ref st) = UNINSTALLER_STATE {
            destroy_theme(&st.ui);
        }
        REINSTALL_REQUESTED.load(Ordering::SeqCst)
    }
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let current_exe_name = env::current_exe()
        .ok()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()))
        .unwrap_or_default();

    let is_uninstall = current_exe_name.contains("uninstall")
        || args.iter().any(|a| a == "--uninstall" || a == "/uninstall");

    let is_silent = args
        .iter()
        .any(|a| a == "/S" || a == "-s" || a == "--silent" || a == "/silent");

    let explicit_dir = args
        .iter()
        .find(|a| a.starts_with("--dir="))
        .map(|a| PathBuf::from(a.trim_start_matches("--dir=")));

    let no_shortcuts = args.iter().any(|a| a == "--no-shortcuts");
    let no_reg = args.iter().any(|a| a == "--no-reg");

    if is_uninstall {
        let dir = explicit_dir.unwrap_or_else(|| {
            env::current_exe()
                .ok()
                .and_then(|p| p.parent().map(|d| d.to_path_buf()))
                .unwrap_or_else(get_default_install_dir)
        });
        if is_silent {
            let mut silent_cb = |pct: i32, text: &str| {
                println!("[{:>3}%] {}", pct, text);
            };
            perform_uninstall(&dir, !no_shortcuts, !no_reg, &mut silent_cb);
        } else {
            let _ = run_uninstaller_gui(dir, None, false);
        }
        return;
    }

    if is_silent {
        let update = args.iter().any(|s|s=="--relaunch-after-update");
        let target_dir = explicit_dir.unwrap_or_else(get_default_install_dir);
        if update && (!target_dir.join("Nexora.exe").is_file() || !target_dir.join("uninstall.exe").is_file()) {
            std::process::exit(1);
        }
        let mut silent_cb = |pct: i32, text: &str| {
            println!("[{:>3}%] {}", pct, text);
        };
        if let Err(e) = install_engine(&target_dir, !no_shortcuts, !no_shortcuts, !no_reg, &mut silent_cb) {
            eprintln!("Installation error: {}", e);
            if update {
                let msg=to_wide(&format!("Nexora could not update. {e}"));
                unsafe { MessageBoxW(None,PCWSTR(msg.as_ptr()),windows::core::w!("Nexora update"),MB_OK|MB_ICONERROR); }
            }
            std::process::exit(1);
        }
        if update {
            let mut browser = Command::new(target_dir.join("Nexora.exe"));
            if let Some(profile)=args.iter().find(|arg|arg.starts_with("--profile=")) {
                browser.arg(profile);
            }
            if browser.current_dir(&target_dir).arg("--restart").spawn().is_err() {
                unsafe { MessageBoxW(None,windows::core::w!("Update installed. Open Nexora from the Start menu."),windows::core::w!("Nexora update"),MB_OK|MB_ICONERROR); }
            }
        }
        return;
    }

    if let Some((existing_dir, existing_ver)) = detect_existing_installation() {
        let reinstall = run_uninstaller_gui(existing_dir.clone(), existing_ver, true);
        if reinstall {
            run_installer_gui(Some(existing_dir));
        }
    } else {
        run_installer_gui(None);
    }
}
