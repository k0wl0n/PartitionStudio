//! Lets a rebuild succeed while the previous build is still running (for example minimised to the
//! notification area). Windows won't replace a running program's file, but it does allow renaming
//! it, so a locked `partition-studio.exe` is moved aside to `partition-studio.in-use-N.exe`.
//! Older moved-aside copies are deleted once nothing has them open.

//!
//! It also builds the Windows resources linked into the program: its icon (drawn by `src/icon.rs`)
//! and the name and version Windows shows for the file.

use std::path::{Path, PathBuf};

#[path = "src/icon.rs"]
mod icon;

const PROGRAM: &str = "partition-studio";

fn main() {
    embed_windows_resources();
    let Some(profile_dir) = profile_dir() else { return };
    // Cargo links deps/partition_studio.exe and partition-studio.exe to the same file, so a running
    // copy locks both names; each is moved aside.
    let deps_dir = profile_dir.join("deps");
    let program_underscored = PROGRAM.replace('-', "_");
    for (dir, name) in [(&profile_dir, PROGRAM), (&deps_dir, program_underscored.as_str())] {
        move_aside_if_locked(dir, name);
        tidy(dir, name);
    }
}

fn move_aside_if_locked(dir: &Path, name: &str) {
    let exe = dir.join(format!("{name}.exe"));
    if exe.exists() && is_locked(&exe) {
        let aside = (1..1000).map(|n| dir.join(format!("{name}.in-use-{n}.exe"))).find(|p| !p.exists());
        if let Some(aside) = aside {
            let _ = std::fs::rename(&exe, &aside);
        }
    }
}

const ICON_SIZES: [u32; 8] = [16, 20, 24, 32, 40, 48, 64, 256];
const RT_ICON: u16 = 3;
const RT_GROUP_ICON: u16 = 14;
const RT_VERSION: u16 = 16;
const LANGUAGE_EN_US: u16 = 0x0409;

/// Writes a compiled resource file (.res) and hands it to the MSVC linker, which accepts it as input.
fn embed_windows_resources() {
    let windows_msvc = std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") && std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc");
    let Some(out_dir) = std::env::var_os("OUT_DIR").map(PathBuf::from) else { return };
    if !windows_msvc {
        return;
    }
    // An empty first entry marks the file as a 32-bit resource file.
    let mut res = resource_entry(0, 0, 0, &[]);
    let mut group = Vec::new();
    group.extend_from_slice(&[0, 0, 1, 0]);
    group.extend_from_slice(&(ICON_SIZES.len() as u16).to_le_bytes());
    let images: Vec<Vec<u8>> = ICON_SIZES.iter().map(|size| icon_image(*size)).collect();
    for (index, (size, image)) in ICON_SIZES.iter().zip(&images).enumerate() {
        let id = index as u16 + 1;
        res.extend(resource_entry(RT_ICON, id, 0x1010, image));
        group.extend_from_slice(&icon_dir_entry(*size, image.len()));
        group.extend_from_slice(&id.to_le_bytes());
    }
    write_ico_file(&images);
    res.extend(resource_entry(RT_GROUP_ICON, 1, 0x1030, &group));
    res.extend(resource_entry(RT_VERSION, 1, 0x0030, &version_info()));

    let path = out_dir.join("partition-studio.res");
    if std::fs::write(&path, res).is_ok() {
        println!("cargo:rustc-link-arg-bins={}", path.display());
    }
}

/// The part of an icon directory entry shared by .ico files and icon resources (all but the last field).
fn icon_dir_entry(size: u32, image_len: usize) -> Vec<u8> {
    let side = if size >= 256 { 0 } else { size as u8 };
    let mut entry = vec![side, side, 0, 0];
    entry.extend_from_slice(&1u16.to_le_bytes());
    entry.extend_from_slice(&32u16.to_le_bytes());
    entry.extend_from_slice(&(image_len as u32).to_le_bytes());
    entry
}

/// Saves the icon as target/<profile>/partition-studio.ico, for the MSI's Apps & features entry.
fn write_ico_file(images: &[Vec<u8>]) {
    let Some(profile_dir) = profile_dir() else { return };
    let mut ico = vec![0, 0, 1, 0];
    ico.extend_from_slice(&(images.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * images.len();
    for (size, image) in ICON_SIZES.iter().zip(images) {
        ico.extend_from_slice(&icon_dir_entry(*size, image.len()));
        ico.extend_from_slice(&(offset as u32).to_le_bytes());
        offset += image.len();
    }
    for image in images {
        ico.extend_from_slice(image);
    }
    let _ = std::fs::write(profile_dir.join(format!("{PROGRAM}.ico")), ico);
}

/// One entry of a .res file with a numeric type and name.
fn resource_entry(kind: u16, id: u16, flags: u16, data: &[u8]) -> Vec<u8> {
    let mut entry = Vec::new();
    entry.extend_from_slice(&(data.len() as u32).to_le_bytes());
    entry.extend_from_slice(&32u32.to_le_bytes());
    for word in [0xFFFF, kind, 0xFFFF, id] {
        entry.extend_from_slice(&word.to_le_bytes());
    }
    entry.extend_from_slice(&0u32.to_le_bytes());
    entry.extend_from_slice(&flags.to_le_bytes());
    entry.extend_from_slice(&(if kind == 0 { 0 } else { LANGUAGE_EN_US }).to_le_bytes());
    entry.extend_from_slice(&[0; 8]);
    entry.extend_from_slice(data);
    pad4(&mut entry);
    entry
}

/// One icon image as a 32-bit bitmap with alpha (bottom-up rows, then an all-clear 1-bit mask).
fn icon_image(size: u32) -> Vec<u8> {
    let rgba = icon::render(size);
    let mask_row = size.div_ceil(32) * 4;
    let mut image = Vec::new();
    for value in [40u32, size, size * 2] {
        image.extend_from_slice(&value.to_le_bytes());
    }
    image.extend_from_slice(&1u16.to_le_bytes());
    image.extend_from_slice(&32u16.to_le_bytes());
    image.extend_from_slice(&[0; 24]);
    for row in (0..size).rev() {
        for column in 0..size {
            let i = ((row * size + column) * 4) as usize;
            image.extend_from_slice(&[rgba[i + 2], rgba[i + 1], rgba[i], rgba[i + 3]]);
        }
    }
    image.extend(std::iter::repeat_n(0u8, (mask_row * size) as usize));
    image
}

/// The VS_VERSIONINFO block: the name, description and version Windows shows for the program file.
fn version_info() -> Vec<u8> {
    let version = std::env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.0.0".into());
    let mut parts = version.split('.').map(|p| p.parse::<u32>().unwrap_or(0));
    let (major, minor, patch) = (parts.next().unwrap_or(0), parts.next().unwrap_or(0), parts.next().unwrap_or(0));
    let mut fixed = Vec::new();
    for value in [0xFEEF_04BD, 0x0001_0000, (major << 16) | minor, patch << 16, (major << 16) | minor, patch << 16, 0x3F, 0, 0x0004_0004, 1, 0, 0, 0] {
        fixed.extend_from_slice(&value.to_le_bytes());
    }
    let strings: Vec<Vec<u8>> = [
        ("CompanyName", "Partition Studio"),
        ("FileDescription", "Partition Studio"),
        ("FileVersion", version.as_str()),
        ("InternalName", "partition-studio"),
        ("OriginalFilename", "partition-studio.exe"),
        ("ProductName", "Partition Studio"),
        ("ProductVersion", version.as_str()),
    ]
    .iter()
    .map(|(key, value)| {
        let text = utf16(value);
        version_block(key, &text, (text.len() / 2) as u16, 1, &[])
    })
    .collect();
    let table = version_block("040904B0", &[], 0, 1, &strings);
    let string_info = version_block("StringFileInfo", &[], 0, 1, &[table]);
    let translation = version_block("Translation", &[0x09, 0x04, 0xB0, 0x04], 4, 0, &[]);
    let var_info = version_block("VarFileInfo", &[], 0, 1, &[translation]);
    version_block("VS_VERSION_INFO", &fixed, fixed.len() as u16, 0, &[string_info, var_info])
}

/// One block of a version resource: length, value length, type, key, value, then child blocks.
fn version_block(key: &str, value: &[u8], value_length: u16, kind: u16, children: &[Vec<u8>]) -> Vec<u8> {
    let mut block = vec![0, 0];
    block.extend_from_slice(&value_length.to_le_bytes());
    block.extend_from_slice(&kind.to_le_bytes());
    block.extend(utf16(key));
    pad4(&mut block);
    block.extend_from_slice(value);
    for child in children {
        pad4(&mut block);
        block.extend_from_slice(child);
    }
    let length = block.len() as u16;
    block[0..2].copy_from_slice(&length.to_le_bytes());
    pad4(&mut block);
    block
}

/// Text as UTF-16 with its closing zero.
fn utf16(text: &str) -> Vec<u8> {
    text.encode_utf16().chain(std::iter::once(0)).flat_map(|unit| unit.to_le_bytes()).collect()
}

fn pad4(bytes: &mut Vec<u8>) {
    while bytes.len() % 4 != 0 {
        bytes.push(0);
    }
}

/// target/<profile>, three levels above OUT_DIR (target/<profile>/build/<pkg>-<hash>/out).
fn profile_dir() -> Option<PathBuf> {
    let out = PathBuf::from(std::env::var_os("OUT_DIR")?);
    Some(out.parent()?.parent()?.parent()?.to_path_buf())
}

/// A running program's file can't be opened for writing.
fn is_locked(path: &Path) -> bool {
    std::fs::OpenOptions::new().write(true).open(path).is_err()
}

/// Removes moved-aside copies that are no longer running.
fn tidy(dir: &Path, program: &str) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with(&format!("{program}.in-use-")) && name.ends_with(".exe") {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}
