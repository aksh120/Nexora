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
