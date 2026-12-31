use super::ReleaseInfo;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    os::windows::process::CommandExt,
    path::Path,
    process::{Command, Stdio},
};
type Outcome = Result<(), &'static str>;
pub fn curl() -> Command {
    let mut c = Command::new(
        std::path::PathBuf::from(
            std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into()),
        )
        .join("System32")
        .join("curl.exe"),
    );
    c.creation_flags(0x08000000).args([
        "-q",
        "--fail",
        "--silent",
        "--show-error",
        "--location",
        "--proto",
        "=https",
        "--proto-redir",
        "=https",
        "--max-redirs",
        "5",
        "--connect-timeout",
        "10",
        "--user-agent",
        "Nexora-Browser",
    ]);
    c
}
pub fn valid(r: &ReleaseInfo) -> bool {
    let name = format!("Nexora-Setup-v{}.exe", r.version);
    let url = format!(
        "https://github.com/aksh120/Nexora/releases/download/v{}/{}",
        r.version, name
    );
    r.tag_name == format!("v{}", r.version)
        && r.asset_name.as_ref() == Some(&name)
        && r.download_url.as_ref() == Some(&url)
        && r.asset_size
            .is_some_and(|n| n > 0 && n <= 1024 * 1024 * 1024)
        && r.digest
            .as_deref()
            .and_then(|s| s.strip_prefix("sha256:"))
            .is_some_and(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
}
const DISK: &str = "Could not save setup. Check your Downloads folder and free space.";
const NETWORK: &str = "Download interrupted. Check your connection and retry.";
const BAD: &str = "Verification failed. The incomplete or changed file was discarded.";
fn copy_checked(
    mut input: impl Read,
    mut file: impl Write,
    r: &ReleaseInfo,
    mut progress: impl FnMut(u64),
) -> Outcome {
    let mut buf = [0u8; 65536];
    let mut hash = Sha256::new();
    let mut count = 0;
    loop {
        let n = input.read(&mut buf).map_err(|_| NETWORK)?;
        if n == 0 {
            break;
        }
        count += n as u64;
        if count > r.asset_size.unwrap() {
            return Err(BAD);
        }
        file.write_all(&buf[..n]).map_err(|_| DISK)?;
        hash.update(&buf[..n]);
        progress(count);
    }
    if Some(count) != r.asset_size
        || !format!("sha256:{:x}", hash.finalize())
            .eq_ignore_ascii_case(r.digest.as_deref().unwrap())
    {
        return Err(BAD);
    }
    Ok(())
}
pub fn download(r: &ReleaseInfo, progress: impl FnMut(u64)) -> Outcome {
    if !valid(r) {
        return Err(BAD);
    }
    let dirs = directories::UserDirs::new().ok_or(DISK)?;
    let dir = dirs.download_dir().ok_or(DISK)?;
    save(dir, r, progress)
}
fn save(dir: &Path, r: &ReleaseInfo, progress: impl FnMut(u64)) -> Outcome {
    let name = r.asset_name.as_ref().unwrap();
    let dest = dir.join(name);
    if dest.exists() {
        return Err("This setup filename already exists in Downloads. Move it before retrying.");
    }
    let tmp = dir.join(format!(".{name}.{}.part", std::process::id()));
    let mut f = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&tmp)
        .map_err(|_| DISK)?;
    let result = (|| {
        let mut child = curl()
            .args([
                "--max-time",
                "900",
                "--speed-time",
                "30",
                "--speed-limit",
                "1024",
                r.download_url.as_ref().unwrap(),
            ])
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|_| NETWORK)?;
        let copied = copy_checked(child.stdout.take().unwrap(), &mut f, r, progress);
        if copied.is_err() {
            let _ = child.kill();
        }
        let status = child.wait().map_err(|_| NETWORK)?;
        copied?;
        if !status.success() {
            return Err(NETWORK);
        }
        f.sync_all().map_err(|_| DISK)?;
        drop(f);
        let mut zone = tmp.as_os_str().to_owned();
        zone.push(":Zone.Identifier");
        fs::write(zone, b"[ZoneTransfer]\r\nZoneId=3\r\n").map_err(|_| DISK)?;
        fs::hard_link(&tmp, &dest).map_err(|_| DISK)
    })();
    let _ = fs::remove_file(tmp);
    result
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn setup_must_match_release_size_and_hash() {
        let mut r=super::super::UpdateDetector::parse_release_json(r#"{"tag_name":"v1.6.1","assets":[{"name":"Nexora.exe"},{"name":"Nexora-Setup-v1.6.1.exe","browser_download_url":"https://github.com/aksh120/Nexora/releases/download/v1.6.1/Nexora-Setup-v1.6.1.exe","size":3,"digest":"sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"}]}"#).unwrap().unwrap();
        assert!(valid(&r));
        for data in ["abc", "ab", "abd", "abcd"] {
            let mut bytes = vec![];
            assert_eq!(
                copy_checked(data.as_bytes(), &mut bytes, &r, |_| {}).is_ok(),
                data == "abc"
            );
        }
        r.download_url = Some("https://example.org/setup.exe".into());
        assert!(!valid(&r));
    }
    #[test]
    #[ignore = "Fetch the official public installer into a disposable directory"]
    fn public_setup_smoke() {
        let r = super::super::UpdateDetector::latest().unwrap();
        assert!(valid(&r));
        let dir = crate::app::application::test_root();
        fs::create_dir_all(&dir).unwrap();
        save(&dir, &r, |_| {}).unwrap();
        let path = dir.join(r.asset_name.unwrap());
        assert_eq!(fs::metadata(&path).unwrap().len(), r.asset_size.unwrap());
        fs::remove_file(path).unwrap();
    }
}
