use std::env;
use std::fs;
use std::path::PathBuf;

fn main() {
    println!("cargo:rerun-if-changed=assets/branding/icon.ico");
    println!("cargo:rerun-if-changed=assets/manifest/nexora.manifest");
    println!("cargo:rerun-if-changed=assets/dll/x64/WebView2Loader.dll");

    #[cfg(windows)]
    {
        let mut res = winres::WindowsResource::new();
        res.set_icon("assets/branding/icon.ico");
        res.set_manifest_file("assets/manifest/nexora.manifest");
        res.set("FileDescription", "Nexora");
        res.set("ProductName", "Nexora");
        res.set("CompanyName", "Akshat Apoorv");
        res.set("ProductVersion", env!("CARGO_PKG_VERSION"));
        res.set("FileVersion", env!("CARGO_PKG_VERSION"));
        res.set("LegalCopyright", "Copyright (c) 2026 Akshat Apoorv");
        if let Err(e) = res.compile() {
            eprintln!("Warning: Failed to compile windows resource: {}", e);
        }

        copy_webview2_loader();
    }
}

#[cfg(windows)]
fn copy_webview2_loader() {
    let out_dir = match env::var("OUT_DIR") {
        Ok(dir) => PathBuf::from(dir),
        Err(_) => return,
    };

    // Find root profile target directory (e.g. target/debug or target/release)
    // OUT_DIR is typically: target/{profile}/build/{crate}-{hash}/out
    let target_dir = match out_dir.ancestors().nth(3) {
        Some(dir) => dir.to_path_buf(),
        None => return,
    };

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap_or_else(|_| ".".into()));
    let src_dll = manifest_dir.join("assets").join("dll").join("x64").join("WebView2Loader.dll");

    if src_dll.exists() {
        let dest_main = target_dir.join("WebView2Loader.dll");
        let dest_deps = target_dir.join("deps").join("WebView2Loader.dll");

        let _ = fs::copy(&src_dll, &dest_main);
        if target_dir.join("deps").exists() {
            let _ = fs::copy(&src_dll, &dest_deps);
        }
    }
}


