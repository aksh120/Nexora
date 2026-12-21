//! Manual installation is always available. Never infer an update from the PE header.
pub const RELEASES: &str = "https://github.com/aksh120/Nexora/releases/latest";

#[derive(Debug, PartialEq, Eq)]
pub enum Package { Browser, Setup, Unsupported }

pub fn classify(name: &str) -> Package {
    if name == "Nexora.exe" { Package::Browser }
    else if name.starts_with("Nexora-Setup-v") && name.ends_with(".exe") { Package::Setup }
    else { Package::Unsupported }
}

#[test]
fn installer_is_not_a_browser_payload() {
    assert_eq!(classify("Nexora-Setup-v0.1.5.exe"), Package::Setup);
    assert_eq!(classify("Nexora.exe"), Package::Browser);
    assert_eq!(classify("partial.exe"), Package::Unsupported);
    assert_eq!(classify("Nexora.exe.tmp"), Package::Unsupported);
}

pub fn binary_digest(rel:&super::ReleaseInfo) -> Option<&str> {
    let hash = rel.digest.as_deref()?.strip_prefix("sha256:")?;
    let version = &rel.version;
    if hash.len()!=64 || !hash.bytes().all(|b|b.is_ascii_hexdigit()) ||
        version.split('.').count()!=3 || !version.split('.').all(|v| v.parse::<u32>().is_ok()) ||
        rel.asset_name.as_deref().map(classify)!=Some(Package::Browser) ||
        rel.tag_name != format!("v{version}") ||
        rel.download_url.as_deref()? != format!("https://github.com/aksh120/Nexora/releases/download/v{version}/Nexora.exe")
    {return None}
    Some(hash)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_explicit_versioned_assets_with_digest_qualify() {
        let mut release = super::super::UpdateDetector::parse_release_json(r#"{
          "tag_name":"v1.0.0", "assets":[{"name":"Nexora.exe",
          "browser_download_url":"https://github.com/aksh120/Nexora/releases/download/v1.0.0/Nexora.exe"}]}"#).unwrap().unwrap();
        assert!(binary_digest(&release).is_none());
        release.digest=Some(format!("sha256:{}","a".repeat(64)));
        assert!(binary_digest(&release).is_some());
        release.asset_name=Some("Nexora-Setup-v1.0.0.exe".into());
        assert!(binary_digest(&release).is_none());
        release.asset_name=Some("Nexora.exe".into());
        release.download_url=Some("https://example.org/Nexora.exe".into());
        assert!(binary_digest(&release).is_none());
    }
}
