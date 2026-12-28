#[derive(Default)]
struct Totals {
    enabled: bool,
    visits: u64,
    blocked: u64,
    downloads: u64,
}
static SESSION: std::sync::Mutex<Totals> = std::sync::Mutex::new(Totals {
    enabled: false,
    visits: 0,
    blocked: 0,
    downloads: 0,
});
fn update(change: impl FnOnce(&mut Totals)) {
    if let Ok(mut s) = SESSION.lock() {
        if s.enabled {
            change(&mut s)
        }
    }
}
pub fn enable(on: bool) {
    if let Ok(mut s) = SESSION.lock() {
        if !on {
            *s = Totals::default()
        } else {
            s.enabled = true
        }
    }
}
pub fn visit() {
    update(|s| s.visits += 1)
}
pub fn block() {
    update(|s| s.blocked += 1)
}
pub fn download() {
    update(|s| s.downloads += 1)
}
pub fn clear() {
    update(|s| {
        *s = Totals {
            enabled: true,
            ..Default::default()
        }
    })
}
pub fn report() -> String {
    let Ok(s) = SESSION.lock() else {
        return "Unavailable".into();
    };
    if !s.enabled {
        return "Session counters are off".into();
    }
    let (v, b, d) = (s.visits, s.blocked, s.downloads);
    drop(s);
    let (h, c, _) = crate::performance::memory::get_tree_memory();
    format!("{v} visits · {b} blocked requests · {d} downloads started · {} MiB current process tree (includes shared and private windows)",(h+c)/1048576)
}
#[test]
fn opt_in_session() {
    enable(false);
    visit();
    enable(true);
    assert!(report().starts_with("0 visits"));
    visit();
    download();
    block();
    assert!(report().contains("1 visits · 1 blocked requests · 1 downloads"));
    clear();
    assert!(report().starts_with("0 visits"));
    enable(false);
    assert!(report().contains("off"));
}
