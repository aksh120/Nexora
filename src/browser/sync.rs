use super::*;
use crate::app::application::ApplicationPaths;
use aes_gcm::{
    aead::{rand_core::RngCore, AeadInPlace, OsRng},
    Aes256Gcm, KeyInit,
};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
const HEADER: &[u8] = b"NexoraSync1";
const MAX: u64 = 4 * 1024 * 1024;
#[derive(Default, serde::Serialize, serde::Deserialize, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
struct Library {
    #[serde(default,skip_serializing_if="BTreeSet::is_empty")] tabs:BTreeSet<String>,
    #[serde(default,skip_serializing_if="BTreeSet::is_empty")] apps:BTreeSet<String>,
    bookmarks: BTreeMap<String, String>,
    reading: BTreeSet<String>,
}
fn valid(s: &str) -> bool {
    crate::app::application::valid_launch_url(s)
        && url::Url::parse(s)
            .is_ok_and(|u| u.host().is_some() && u.username().is_empty() && u.password().is_none())
}
fn seal(raw: &[u8], library: &Library) -> Option<Vec<u8>> {
    let mut nonce = [0u8; 12];
    OsRng.try_fill_bytes(&mut nonce).ok()?;
    let mut output = HEADER.to_vec();
    output.extend_from_slice(&nonce);
    let mut data = serde_json::to_vec(library).ok()?;
    Aes256Gcm::new_from_slice(raw)
        .ok()?
        .encrypt_in_place(&nonce.into(), HEADER, &mut data)
        .ok()?;
    output.extend(data);
    (output.len() as u64 <= MAX).then_some(output)
}
fn open(raw: &[u8], data: &[u8]) -> Option<Library> {
    let body = data.strip_prefix(HEADER)?;
    let nonce: [u8; 12] = body.get(..12)?.try_into().ok()?;
    let mut payload = body.get(12..)?.to_vec();
    Aes256Gcm::new_from_slice(raw)
        .ok()?
        .decrypt_in_place(&nonce.into(), HEADER, &mut payload)
        .ok()?;
    let library: Library = serde_json::from_slice(&payload).ok()?;
    if library.apps.len()>20||library.tabs.len()>100||library.tabs.iter().chain(&library.apps).any(|s|!valid(s))||library.bookmarks.len() > 10000
        || library.reading.len() > 50
        || library
            .bookmarks
            .iter()
            .any(|(u, t)| !valid(u) || t.len() > 8192)
        || library.reading.iter().any(|u| !valid(u))
    {
        return None;
    }
    Some(library)
}
fn create(file: &Path, data: &[u8]) -> std::io::Result<()> {
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(file)?;
    f.write_all(data)?;
    f.sync_all()
}
fn sync(dir: &Path, keyfile: &Path, local: &Library) -> std::result::Result<Library, &'static str> {
    let file = dir.join("Nexora.nxsync");
    let lock = dir.join(".nexora.syncing");
    create(&lock, b"").map_err(|_| "Folder unavailable or another sync is in progress")?;
    struct Lock(PathBuf);
    impl Drop for Lock {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }
    let _lock = Lock(lock);
    let exists = file.try_exists().map_err(|_| "Cannot inspect sync file")?;
    if !exists && !keyfile.exists() {
        let mut fresh = [0u8; 32];
        OsRng
            .try_fill_bytes(&mut fresh)
            .map_err(|_| "Random key unavailable")?;
        create(keyfile, &fresh).map_err(|_| "Cannot create local key")?;
    }
    let secret = fs::read(keyfile)
        .map_err(|_| "Copy the original sync key to your local key folder first")?;
    let old = if exists {
        if !file
            .symlink_metadata()
            .is_ok_and(|m| m.is_file() && m.len() <= MAX)
        {
            return Err("Unexpected sync file type or size");
        }
        Some(fs::read(&file).map_err(|_| "Cannot read sync file")?)
    } else {
        None
    };
    let mut merged = if let Some(data) = &old {
        open(&secret, data).ok_or("Wrong key or damaged file. Sync stopped.")?
    } else {
        Library::default()
    };
    for (u, t) in &local.bookmarks {
        merged
            .bookmarks
            .entry(u.clone())
            .or_insert_with(|| t.clone());
    }
    merged.reading.extend(local.reading.iter().cloned());
    merged.apps.extend(local.apps.iter().cloned());merged.tabs.extend(local.tabs.iter().cloned());
    if merged.tabs.len()>100||merged.apps.len()>20{return Err("Too many shared tabs or pins. Choose a new shared folder.")}
    if merged.reading.len() > 50 || merged.bookmarks.len() > 10000 {
        return Err("Library limit exceeded");
    }
    let data = seal(&secret, &merged).ok_or("Invalid key or library too large")?;
    let tmp = dir.join(format!(".nexora-{}.tmp", std::process::id()));
    create(&tmp, &data).map_err(|_| "Could not stage encrypted changes")?;
    if !match fs::read(&file) {
        Ok(current) => Some(current) == old,
        Err(e) => e.kind() == std::io::ErrorKind::NotFound && old.is_none(),
    } {
        let _ = fs::remove_file(tmp);
        return Err("Sync file changed. Try again.");
    }
    fs::rename(tmp, file).map_err(|_| "Could not replace sync file")?;
    Ok(merged)
}
pub(super) unsafe fn folder(h: HWND) -> Option<PathBuf> {
    use windows::Win32::System::Com::*;
    use windows::Win32::UI::Shell::*;
    let dialog: IFileOpenDialog =
        CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
    dialog
        .SetOptions(FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST)
        .ok()?;
    dialog
        .SetTitle(windows::core::w!(
            "Select shared folder for encrypted bookmarks and reading list"
        ))
        .ok()?;
    dialog.Show(h).ok()?;
    let name = dialog
        .GetResult()
        .ok()?
        .GetDisplayName(SIGDN_FILESYSPATH)
        .ok()?;
    let path = name.to_string().ok();
    CoTaskMemFree(Some(name.0.cast()));
    path.map(PathBuf::from)
}
impl HostWindow {
    pub(super) unsafe fn sync_library(h: HWND, p: *mut WindowContext) {
        if (*p).private_window || crate::app::application::ephemeral() {
            Self::choose(h, "Sync is off in temporary sessions", &[]);
            return;
        }
        let Ok(paths) = ApplicationPaths::resolve() else {
            return;
        };
        let keys = paths.app_data_dir.join("SyncKey");
        if fs::create_dir_all(&keys).is_err() {
            Self::choose(h, "Cannot open local key folder", &[]);
            return;
        }
        let choice=Self::choose(
            h,
            "Encrypted sync · Bookmarks and reading list",
            &[
                "Sync with a shared folder…".into(),
                "Open local key folder".into(),
                "Pair another device".into(),
                "Send current page to shared reading list".into(),
                "Merge library, open tabs and sidebar pins".into(),
            ],
        );
        if GetWindowLongPtrW(h,GWLP_USERDATA)!=p as isize{return}
        match choice {
             1|4|5 => {}
            2 => {
                let _ = std::process::Command::new("explorer.exe").arg(keys).spawn();
                return;
            }
            3 => {
                Self::choose(h,"Copy nexora.key separately to the other profile’s key folder. Never share it with the data file.",&[]);
                return;
            }
            _ => return,
        }
        let Some(dir) = folder(h) else { return };
        let Ok(dir) = fs::canonicalize(dir) else {
            return;
        };
        let Ok(keys) = fs::canonicalize(keys) else {
            return;
        };
        if dir.starts_with(&keys) || keys.starts_with(&dir) {
            Self::choose(h, "Choose a folder separate from your key", &[]);
            return;
        }
        if Self::choose(
            h,
            "Merge saved URLs and titles? Deletions do not sync.",
            &["Cancel".into(), "Merge now".into()],
        ) != 2
        {
            return;
        }
        let Ok(db) = crate::storage::db::shared_db() else {
            return;
        };
        let mgr = crate::storage::BookmarkManager::new(db);
        let Ok(rows) = mgr.get_all() else { return };
        if GetWindowLongPtrW(h,GWLP_USERDATA)!=p as isize{return}
        let mut local = Library {
            tabs:if choice==5{(*p).tab_manager.borrow().tabs().iter().filter(|t|!t.is_private&&valid(&t.url)).map(|t|t.url.clone()).collect()}else{Default::default()},
            apps:if choice==5{(*p).library.apps.iter().filter(|u|valid(u)).cloned().collect()}else{Default::default()},
            bookmarks: rows
                .into_iter()
                .filter(|e| !e.is_folder && valid(&e.url) && e.title.len() <= 8192)
                .map(|e| (e.url, e.title))
                .collect(),
            reading: (*p)
                .library
                .saved
                .iter()
                .filter(|s| valid(s))
                .cloned()
                .collect(),
        };
        if choice==4{
             let Some(page)=(*p).tab_manager.borrow().get_active_tab().filter(|t|!t.is_private&&valid(&t.url)).map(|t|t.url.clone())else{return};
             local=Library::default();local.reading.insert(page);
        }
        match sync(&dir, &keys.join("nexora.key"), &local) {
            Err(msg) => {
                Self::choose(h, msg, &[]);
            }
            Ok(merged) => {
                if choice==4{Self::choose(h,"Sent to shared reading list",&[]);return}
                let incoming: Vec<_> = merged
                    .bookmarks
                    .iter()
                    .filter(|(u, _)| !local.bookmarks.contains_key(*u))
                    .map(|(u, t)| (t.as_str(), u.as_str(), None))
                    .collect();
                if !incoming.is_empty() && mgr.add_bookmarks_batch(&incoming).is_err() {
                    Self::choose(h, "Shared file saved. Retry to finish import.", &[]);
                    return;
                }
                for u in merged.reading.difference(&local.reading) {
                    (*p).library.saved.push(u.clone());
                }
                if choice==5{(*p).library.apps=merged.apps.iter().cloned().collect();}
                (*p).save_library();
                (*p).bookmark_bar = None;
                if choice==5{
                  let entries=merged.tabs.difference(&local.tabs).cloned().collect::<Vec<_>>();
                  let index=Self::choose(h,"Shared tabs · Choose one to open",&entries);
                  if GetWindowLongPtrW(h,GWLP_USERDATA)==p as isize{if let Some(u)=entries.get(index.wrapping_sub(1)){Self::open_tab_at(h,p,false,u.clone());}}
                  return
                }
                Self::choose(h, "Merged. Back up nexora.key separately.", &[]);
            }
        }
    }
}
#[test]
fn two_profiles_merge_and_reject_bad_keys() {
    let dir =
        crate::app::application::test_root().join(format!("sync-test-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join("key");
    let mut a = Library::default();
    a.bookmarks
        .insert("https://example.org".into(), "Example".into());
    assert_eq!(sync(&dir, &file, &a).unwrap(), a);
    let mut b = Library::default();
    b.reading.insert("https://example.com/".into());
    let merged = sync(&dir, &file, &b).unwrap();
    assert_eq!(merged.bookmarks, a.bookmarks);
    assert_eq!(merged.reading, b.reading);
    let data = fs::read(dir.join("Nexora.nxsync")).unwrap();
    assert!(!data.windows(7).any(|w| w == b"example"));
    assert!(open(&[7; 32], &data).is_none());
    let mut bad = data.clone();
    *bad.last_mut().unwrap() ^= 1;
    assert!(open(&fs::read(file).unwrap(), &bad).is_none());
    assert!(!valid("javascript:alert(1)"));
}
