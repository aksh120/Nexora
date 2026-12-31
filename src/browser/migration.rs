use super::*;
use std::collections::BTreeMap;
fn collect(v: &serde_json::Value, out: &mut BTreeMap<String, String>) {
    if out.len() >= 10000 {
        return;
    }
    if let Some(url) = v["url"].as_str().filter(|u| {
        crate::app::application::valid_launch_url(u)
            && url::Url::parse(u).is_ok_and(|a| a.username().is_empty() && a.password().is_none())
    }) {
        out.insert(
            url.into(),
            v["name"]
                .as_str()
                .filter(|s| !s.is_empty())
                .unwrap_or(url)
                .chars()
                .take(256)
                .collect(),
        );
    }
    if let Some(children) = v["children"].as_array() {
        for c in children {
            collect(c, out)
        }
    }
}
pub(super) unsafe fn import(h: HWND, p: *mut WindowContext) {
    if (*p).private_window || crate::app::application::ephemeral() {
        return;
    }
    let Some(dir) = super::library_sync::folder(h) else {
        return;
    };
    let f = dir.join("Bookmarks");
    let file = std::fs::File::open(f).ok().filter(|f| {
        f.metadata()
            .is_ok_and(|m| m.is_file() && m.len() <= 8388608)
    });
    let Some(data) = file.and_then(|f| {
        serde_json::from_reader::<_, serde_json::Value>(std::io::Read::take(f, 8388609)).ok()
    }) else {
        HostWindow::choose(
            h,
            "Select a profile folder with a Bookmarks file under 8 MiB",
            &[],
        );
        return;
    };
    let mut out = BTreeMap::new();
    if let Some(roots) = data["roots"].as_object() {
        for root in roots.values() {
            collect(root, &mut out);
        }
    }
    let Ok(db) = crate::storage::db::shared_db() else {
        return;
    };
    let mgr = crate::storage::BookmarkManager::new(db);
    let Ok(existing) = mgr.get_all() else { return };
    for item in existing {
        out.remove(&item.url);
    }
    if out.is_empty() {
        HostWindow::choose(h, "No new web bookmarks", &[]);
        return;
    }
    if HostWindow::choose(
        h,
        &format!("Import {} bookmarks at the top level?", out.len()),
        &["Cancel".into(), "Import".into()],
    ) != 2
        || GetWindowLongPtrW(h, GWLP_USERDATA) != p as isize
    {
        return;
    }
    let rows = out
        .iter()
        .map(|(u, n)| (n.as_str(), u.as_str(), None))
        .collect::<Vec<_>>();
    if mgr.add_bookmarks_batch(&rows).is_ok() {
        (*p).refresh_bar(h);
        HostWindow::choose(h, "Bookmarks imported", &[]);
    } else {
        HostWindow::choose(h, "Import failed", &[]);
    }
}
#[test]
fn migration_excludes_scripts() {
    let mut m = BTreeMap::new();
    collect(
        &serde_json::json!({"children":[{"url":"https://site.test"},{"url":"javascript:alert(1)"}]}),
        &mut m,
    );
    assert_eq!(m.len(), 1);
}
