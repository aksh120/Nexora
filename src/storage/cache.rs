//! Browser profile folders are never a cache eviction target.
/// Keep cache sizing in the engine. This is applied when creating an environment.
pub fn size_arguments(disk_mb: u32, media_mb: u32) -> [String; 2] {
    let disk = u64::from(disk_mb.clamp(32,4096)) << 20;
    let media = u64::from(media_mb.clamp(16,2048)) << 20;
    [format!("--disk-cache-size={disk}"), format!("--media-cache-size={media}")]
}

#[test]
fn limits_do_not_overflow_or_accept_zero() {
    assert_eq!(size_arguments(u32::MAX,0), ["--disk-cache-size=4294967296","--media-cache-size=16777216"]);
}
