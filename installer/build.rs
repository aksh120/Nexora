fn main() {
    #[cfg(windows)]
    {
        let mut res = winres::WindowsResource::new();
        res.set_icon("../assets/branding/icon.ico");
        res.set_manifest_file("../assets/manifest/nexora.manifest");
        let pkg_ver = env!("CARGO_PKG_VERSION");
        let desc = format!("Nexora Browser Setup v{}", pkg_ver);
        let orig = format!("Nexora-Setup-v{}.exe", pkg_ver);
        res.set("FileDescription", &desc);
        res.set("ProductName", "Nexora");
        res.set("CompanyName", "Akshat Apoorv");
        res.set("ProductVersion", pkg_ver);
        res.set("FileVersion", pkg_ver);
        res.set("OriginalFilename", &orig);
        res.set("LegalCopyright", "Copyright (c) 2026 Akshat Apoorv");
        if let Err(e) = res.compile() {
            eprintln!("Warning: Failed to compile windows resource: {}", e);
        }
    }
}

