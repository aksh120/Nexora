use crate::app::config::{NexoraConfig, ThemeMode};
use crate::storage::{
    bookmarks::BookmarkEntry,
    db::{SqliteConnection, SqliteValue::*},
    history::HistoryEntry,
    BookmarkManager, HistoryManager,
};
use std::{
    collections::{HashMap, HashSet},
    fs,
    io::{Read, Write},
    sync::Arc,
};
use windows::{
    core::HSTRING,
    Win32::{Foundation::HWND, UI::WindowsAndMessaging::*},
};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Archive {
    version: u8,
    bookmarks: Vec<BookmarkEntry>,
    history: Vec<HistoryEntry>,
    theme: ThemeMode,
    search: String,
}
const LIMIT: u64 = 32 * 1024 * 1024;
fn valid(url: &str) -> bool {
    url.len() < 16384
        && !url.contains(['\0', '\n', '\r'])
        && url::Url::parse(url).is_ok_and(|u| {
            matches!(u.scheme(), "http" | "https")
                && u.username().is_empty()
                && u.password().is_none()
        })
}
impl Archive {
    fn capture(db: Arc<SqliteConnection>, cfg: &NexoraConfig) -> Result<Self> {
        let mut bookmarks = BookmarkManager::new(db.clone()).get_all()?;
        bookmarks.retain(|b| b.is_folder || valid(&b.url));
        let mut history = HistoryManager::new(db).get_recent(i32::MAX as usize)?;
        history.retain(|h| valid(&h.url));
        Ok(Self {
            version: 1,
            bookmarks,
            history,
            theme: cfg.theme.clone(),
            search: cfg.default_search_engine.clone(),
        })
    }
    fn parse(bytes: &[u8]) -> Result<Self> {
        if bytes.len() as u64 > LIMIT {
            return Err("Archive exceeds 32 MiB".into());
        }
        let mut a: Self = serde_json::from_slice(bytes)?;
        if a.version != 1
            || !matches!(
                a.search.as_str(),
                "Google" | "DuckDuckGo" | "Bing" | "Brave"
            )
        {
            return Err("Unsupported format or search engine".into());
        }
        let mut ids = HashSet::new();
        let mut folders = HashSet::new();
        a.bookmarks.sort_by_key(|b| b.id);
        for b in &a.bookmarks {
            if b.id <= 0
                || !ids.insert(b.id)
                || b.title.len() > 4096
                || b.title.contains('\0')
                || b.parent_id.is_some_and(|p| !folders.contains(&p))
                || (!b.is_folder && !valid(&b.url))
            {
                return Err("Invalid bookmark or folder".into());
            }
            if b.is_folder {
                folders.insert(b.id);
            }
        }
        if a.history.iter().any(|h| {
            !valid(&h.url)
                || h.title.contains('\0')
                || h.title.len() > 4096
                || h.visit_count < 0
                || h.typed_count < 0
        }) {
            return Err("Invalid history entry".into());
        }
        Ok(a)
    }
    fn merge(&self, db: Arc<SqliteConnection>) -> Result<()> {
        let old = BookmarkManager::new(db.clone()).get_all()?;
        let mut next = old.iter().map(|b| b.id).max().unwrap_or(0);
        let mut folders = old
            .iter()
            .filter(|b| b.is_folder)
            .map(|b| ((b.parent_id, b.title.clone()), b.id))
            .collect::<HashMap<_, _>>();
        let mut map = HashMap::new();
        db.transaction(|run|{
 for b in &self.bookmarks{
 let parent=b.parent_id.and_then(|p|map.get(&p).copied());
 let key=(parent,b.title.clone());
 if b.is_folder{if let Some(&id)=folders.get(&key){map.insert(b.id,id);continue}}
 next=next.saturating_add(1);
 run("INSERT INTO bookmarks(id,parent_id,title,url,is_folder,position,created_at) SELECT ?,?,?,?,?,?,? WHERE ?=1 OR NOT EXISTS(SELECT 1 FROM bookmarks WHERE url=? AND is_folder=0)",&[Integer(next),parent.map(Integer).unwrap_or(Null),Text(b.title.clone()),Text(if b.is_folder{String::new()}else{b.url.clone()}),Integer(b.is_folder as i64),Integer(b.position as i64),Integer(b.created_at),Integer(b.is_folder as i64),Text(b.url.clone())])?;
 if b.is_folder{map.insert(b.id,next);folders.insert(key,next);}
 }
 for h in &self.history{
 run("INSERT INTO history(url,title,visit_time,visit_count,typed_count) SELECT ?,?,?,?,? WHERE NOT EXISTS(SELECT 1 FROM history WHERE url=?)",&[Text(h.url.clone()),Text(h.title.clone()),Integer(h.visit_time),Integer(h.visit_count as i64),Integer(h.typed_count as i64),Text(h.url.clone())])?;
 }
 Ok(())
 })?;
        Ok(())
    }
}

pub fn exchange(hwnd: HWND, action: usize) -> Result<String> {
    let paths = crate::app::application::ApplicationPaths::resolve()?;
    let folder = paths.app_data_dir.join("Exchange");
    fs::create_dir_all(&folder)?;
    if action == 1 {
        std::process::Command::new("explorer.exe")
            .arg(&folder)
            .spawn()?;
        return Ok("Place a Nexora archive named import.json in Exchange.".into());
    }
    let mut cfg = NexoraConfig::load_or_default(&paths.app_data_dir);
    let db = crate::storage::db::shared_db()?;
    if action == 2 {
        let archive = Archive::capture(db, &cfg)?;
        let bytes = serde_json::to_vec(&archive)?;
        Archive::parse(&bytes)?;
        let file = folder.join(format!(
            "Nexora-{}.json",
            crate::storage::history::current_epoch_secs()
        ));
        let mut out = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&file)?;
        out.write_all(&bytes)?;
        out.sync_all()?;
        return Ok(format!(
            "Exported {} bookmarks and folders and {} history entries to {}",
            archive.bookmarks.len(),
            archive.history.len(),
            file.display()
        ));
    }
    let mut bytes = Vec::new();
    fs::File::open(folder.join("import.json"))?
        .take(LIMIT + 1)
        .read_to_end(&mut bytes)?;
    let a = Archive::parse(&bytes)?;
    let preview=format!("{} bookmarks and folders, {} history entries. Existing URLs win. Merge and replace theme ({:?}) and search ({})? Restart for preferences.",a.bookmarks.len(),a.history.len(),a.theme,a.search);
    if unsafe {
        MessageBoxW(
            hwnd,
            &HSTRING::from(preview),
            &HSTRING::from("Preview import"),
            MB_YESNO | MB_DEFBUTTON2,
        )
    } != IDYES
    {
        return Ok("Import cancelled".into());
    }
    a.merge(db)?;
    cfg.theme = a.theme;
    cfg.default_search_engine = a.search;
    if cfg.save(&paths.app_data_dir).is_err() {
        return Ok("Records imported. Could not save preferences.".into());
    }
    Ok("Merge complete. Reopen bookmarks to see changes.".into())
}
#[test]
fn archive_roundtrip() {
    let db = Arc::new(SqliteConnection::open_in_memory().unwrap());
    db.migrate().unwrap();
    let b = BookmarkManager::new(db.clone());
    let folder = b.add_folder("Work", None).unwrap();
    b.add_bookmark("Test", "https://example.test/", Some(folder))
        .unwrap();
    HistoryManager::new(db.clone())
        .add_visit("https://example.test/", "Test")
        .unwrap();
    let data = Archive::capture(db, &NexoraConfig::default()).unwrap();
    let bytes = serde_json::to_vec(&data).unwrap();
    let mut a = Archive::parse(&bytes).unwrap();
    let dst = Arc::new(SqliteConnection::open_in_memory().unwrap());
    dst.migrate().unwrap();
    for _ in 0..2 {
        a.merge(dst.clone()).unwrap()
    }
    let copy = Archive::capture(dst, &NexoraConfig::default()).unwrap();
    assert_eq!(copy.history.len(), 1);
    assert_eq!(copy.bookmarks.len(), data.bookmarks.len());
    assert!(Archive::parse(b"{}").is_err());
    a.history[0].url = "javascript:bad()".into();
    assert!(Archive::parse(&serde_json::to_vec(&a).unwrap()).is_err());
}
