//! Stamps Windows PE resources (RT_ICON, RT_GROUP_ICON, RT_MANIFEST, RT_VERSION)
//! directly into an .exe using kernel32 BeginUpdateResourceW/UpdateResourceW/EndUpdateResourceW,
//! so icons and VersionInfo work cleanly even when windres.exe / rc.exe is absent.

use std::env;
use std::fs;
use std::path::Path;

use windows::core::PCWSTR;
use windows::Win32::Foundation::BOOL;
use windows::Win32::System::LibraryLoader::{
    BeginUpdateResourceW, EndUpdateResourceW, UpdateResourceW,
};

const RT_ICON: usize = 3;
const RT_GROUP_ICON: usize = 14;
const RT_VERSION: usize = 16;
const RT_MANIFEST: usize = 24;
const LANG_EN_US: u16 = 0x0409;

fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn push_u16(buf: &mut Vec<u8>, v: u16) {
    buf.extend_from_slice(&v.to_le_bytes());
}

fn push_u32(buf: &mut Vec<u8>, v: u32) {
    buf.extend_from_slice(&v.to_le_bytes());
}

fn align4(buf: &mut Vec<u8>) {
    while buf.len() % 4 != 0 {
        buf.push(0);
    }
}

fn patch_u16(buf: &mut [u8], pos: usize, v: u16) {
    buf[pos..pos + 2].copy_from_slice(&v.to_le_bytes());
}

fn build_string_entry(key: &str, val: &str) -> Vec<u8> {
    let mut b = Vec::new();
    let len_pos = b.len();
    push_u16(&mut b, 0); // wLength
    let val_w = to_wide_null(val);
    push_u16(&mut b, val_w.len() as u16); // wValueLength in UTF-16 code units
    push_u16(&mut b, 1); // wType = 1 (text)
    for u in to_wide_null(key) {
        push_u16(&mut b, u);
    }
    align4(&mut b);
    for u in val_w {
        push_u16(&mut b, u);
    }
    let total = b.len() as u16;
    patch_u16(&mut b, len_pos, total);
    align4(&mut b);
    b
}

fn build_string_table(pairs: &[(&str, &str)]) -> Vec<u8> {
    let mut b = Vec::new();
    let len_pos = b.len();
    push_u16(&mut b, 0); // wLength
    push_u16(&mut b, 0); // wValueLength
    push_u16(&mut b, 1); // wType = 1
    for u in to_wide_null("040904B0") {
        push_u16(&mut b, u);
    }
    align4(&mut b);
    for (k, v) in pairs {
        b.extend_from_slice(&build_string_entry(k, v));
    }
    let total = b.len() as u16;
    patch_u16(&mut b, len_pos, total);
    align4(&mut b);
    b
}

fn build_string_file_info(pairs: &[(&str, &str)]) -> Vec<u8> {
    let mut b = Vec::new();
    let len_pos = b.len();
    push_u16(&mut b, 0);
    push_u16(&mut b, 0);
    push_u16(&mut b, 1);
    for u in to_wide_null("StringFileInfo") {
        push_u16(&mut b, u);
    }
    align4(&mut b);
    b.extend_from_slice(&build_string_table(pairs));
    let total = b.len() as u16;
    patch_u16(&mut b, len_pos, total);
    align4(&mut b);
    b
}

fn build_var_file_info() -> Vec<u8> {
    let mut var = Vec::new();
    let vlen_pos = var.len();
    push_u16(&mut var, 0);
    push_u16(&mut var, 4); // 4 bytes: 0x0409, 0x04B0
    push_u16(&mut var, 0); // binary
    for u in to_wide_null("Translation") {
        push_u16(&mut var, u);
    }
    align4(&mut var);
    push_u16(&mut var, 0x0409);
    push_u16(&mut var, 0x04B0);
    let vtotal = var.len() as u16;
    patch_u16(&mut var, vlen_pos, vtotal);
    align4(&mut var);

    let mut b = Vec::new();
    let len_pos = b.len();
    push_u16(&mut b, 0);
    push_u16(&mut b, 0);
    push_u16(&mut b, 1);
    for u in to_wide_null("VarFileInfo") {
        push_u16(&mut b, u);
    }
    align4(&mut b);
    b.extend_from_slice(&var);
    let total = b.len() as u16;
    patch_u16(&mut b, len_pos, total);
    b
}

fn parse_version_quad(ver: &str) -> (u32, u32) {
    let parts: Vec<u32> = ver
        .trim_start_matches('v')
        .split('.')
        .filter_map(|p| p.parse::<u32>().ok())
        .collect();
    let major = *parts.first().unwrap_or(&0);
    let minor = *parts.get(1).unwrap_or(&1);
    let patch = *parts.get(2).unwrap_or(&0);
    let build = *parts.get(3).unwrap_or(&0);
    (((major & 0xFFFF) << 16) | (minor & 0xFFFF), ((patch & 0xFFFF) << 16) | (build & 0xFFFF))
}

fn build_version_resource(
    version: &str,
    description: &str,
    orig_filename: &str,
) -> Vec<u8> {
    let (ver_ms, ver_ls) = parse_version_quad(version);
    let mut b = Vec::new();
    let len_pos = b.len();
    push_u16(&mut b, 0);
    push_u16(&mut b, 52); // sizeof(VS_FIXEDFILEINFO)
    push_u16(&mut b, 0); // binary
    for u in to_wide_null("VS_VERSION_INFO") {
        push_u16(&mut b, u);
    }
    align4(&mut b);

    // VS_FIXEDFILEINFO (13 * u32 = 52 bytes)
    push_u32(&mut b, 0xFEEF_04BD); // dwSignature
    push_u32(&mut b, 0x0001_0000); // dwStrucVersion
    push_u32(&mut b, ver_ms);      // dwFileVersionMS
    push_u32(&mut b, ver_ls);      // dwFileVersionLS
    push_u32(&mut b, ver_ms);      // dwProductVersionMS
    push_u32(&mut b, ver_ls);      // dwProductVersionLS
    push_u32(&mut b, 0x3F);        // dwFileFlagsMask
    push_u32(&mut b, 0);           // dwFileFlags
    push_u32(&mut b, 0x0004_0004); // VOS_NT_WINDOWS32
    push_u32(&mut b, 1);           // VFT_APP
    push_u32(&mut b, 0);           // dwFileSubtype
    push_u32(&mut b, 0);           // dwFileDateMS
    push_u32(&mut b, 0);           // dwFileDateLS
    align4(&mut b);

    let pairs = [
        ("CompanyName", "Akshat Apoorv"),
        ("FileDescription", description),
        ("FileVersion", version),
        ("InternalName", orig_filename),
        ("LegalCopyright", "Copyright (c) 2026 Akshat Apoorv"),
        ("OriginalFilename", orig_filename),
        ("ProductName", "Nexora"),
        ("ProductVersion", version),
    ];
    b.extend_from_slice(&build_string_file_info(&pairs));
    b.extend_from_slice(&build_var_file_info());

    let total = b.len() as u16;
    patch_u16(&mut b, len_pos, total);
    b
}

fn stamp_pe(
    exe_path: &Path,
    ico_path: &Path,
    manifest_path: &Path,
    version: &str,
    description: &str,
    orig_filename: &str,
) -> Result<(), String> {
    let ico = fs::read(ico_path).map_err(|e| format!("Failed reading {:?}: {}", ico_path, e))?;
    if ico.len() < 6 {
        return Err("Invalid .ico file".into());
    }
    let count = u16::from_le_bytes([ico[4], ico[5]]) as usize;
    if ico.len() < 6 + count * 16 || count == 0 {
        return Err("Invalid ICO header count".into());
    }

    let manifest = fs::read(manifest_path)
        .map_err(|e| format!("Failed reading {:?}: {}", manifest_path, e))?;
    let version_res = build_version_resource(version, description, orig_filename);

    let exe_w = to_wide_null(&exe_path.display().to_string());
    unsafe {
        let h_upd = BeginUpdateResourceW(PCWSTR(exe_w.as_ptr()), BOOL(0))
            .map_err(|e| format!("BeginUpdateResourceW failed for {:?}: {}", exe_path, e))?;

        // 1. Build RT_GROUP_ICON (#1) and write each RT_ICON (1..=count)
        let mut grp = Vec::with_capacity(6 + count * 14);
        push_u16(&mut grp, 0); // idReserved
        push_u16(&mut grp, 1); // idType (1 = icon)
        push_u16(&mut grp, count as u16);

        for i in 0..count {
            let off = 6 + i * 16;
            let bytes_in_res = u32::from_le_bytes(ico[off + 8..off + 12].try_into().unwrap()) as usize;
            let img_offset = u32::from_le_bytes(ico[off + 12..off + 16].try_into().unwrap()) as usize;
            if img_offset + bytes_in_res > ico.len() {
                let _ = EndUpdateResourceW(h_upd, BOOL(1));
                return Err("ICO entry out of bounds".into());
            }

            let icon_id = (i + 1) as u16;
            grp.extend_from_slice(&ico[off..off + 12]); // bWidth..dwBytesInRes
            push_u16(&mut grp, icon_id); // nID

            let slice = &ico[img_offset..img_offset + bytes_in_res];
            UpdateResourceW(
                h_upd,
                PCWSTR(RT_ICON as *const u16),
                PCWSTR(icon_id as usize as *const u16),
                LANG_EN_US,
                Some(slice.as_ptr() as *const _),
                slice.len() as u32,
            )
            .map_err(|e| format!("UpdateResourceW(RT_ICON #{}) failed: {}", icon_id, e))?;
        }

        UpdateResourceW(
            h_upd,
            PCWSTR(RT_GROUP_ICON as *const u16),
            PCWSTR(1usize as *const u16),
            LANG_EN_US,
            Some(grp.as_ptr() as *const _),
            grp.len() as u32,
        )
        .map_err(|e| format!("UpdateResourceW(RT_GROUP_ICON) failed: {}", e))?;

        // 2. RT_MANIFEST (#1)
        UpdateResourceW(
            h_upd,
            PCWSTR(RT_MANIFEST as *const u16),
            PCWSTR(1usize as *const u16),
            LANG_EN_US,
            Some(manifest.as_ptr() as *const _),
            manifest.len() as u32,
        )
        .map_err(|e| format!("UpdateResourceW(RT_MANIFEST) failed: {}", e))?;

        // 3. RT_VERSION (#1)
        UpdateResourceW(
            h_upd,
            PCWSTR(RT_VERSION as *const u16),
            PCWSTR(1usize as *const u16),
            LANG_EN_US,
            Some(version_res.as_ptr() as *const _),
            version_res.len() as u32,
        )
        .map_err(|e| format!("UpdateResourceW(RT_VERSION) failed: {}", e))?;

        EndUpdateResourceW(h_upd, BOOL(0))
            .map_err(|e| format!("EndUpdateResourceW failed: {}", e))?;
    }

    Ok(())
}

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 7 {
        eprintln!("Usage: stamp_pe <exe> <ico> <manifest> <version> <description> <orig_filename>");
        std::process::exit(1);
    }
    if let Err(e) = stamp_pe(
        Path::new(&args[1]),
        Path::new(&args[2]),
        Path::new(&args[3]),
        &args[4],
        &args[5],
        &args[6],
    ) {
        eprintln!("stamp_pe error: {}", e);
        std::process::exit(1);
    }
    println!("Stamped PE icon/manifest/version into {}", args[1]);
}
