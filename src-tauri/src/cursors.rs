use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use winreg::enums::*;
use winreg::RegKey;
use windows::core::PCWSTR;
use windows::Win32::UI::WindowsAndMessaging::{
    LoadImageW, SetSystemCursor, SystemParametersInfoW, HCURSOR, IMAGE_CURSOR, LR_LOADFROMFILE, OCR_APPSTARTING,
    OCR_CROSS, OCR_HAND, OCR_HELP, OCR_IBEAM, OCR_NO, OCR_NORMAL, OCR_SIZEALL, OCR_SIZENESW, OCR_SIZENS, OCR_SIZENWSE,
    OCR_SIZEWE, OCR_UP, OCR_WAIT, SPI_SETCURSORS, SYSTEM_CURSOR_ID, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
};

use crate::cursor_art::{theme, Theme};
use crate::profile::{cursor_pixels, Profile};

static DIR: OnceLock<PathBuf> = OnceLock::new();

const ROLES: [(&str, SYSTEM_CURSOR_ID); 14] = [
    ("Arrow", OCR_NORMAL),
    ("IBeam", OCR_IBEAM),
    ("Wait", OCR_WAIT),
    ("Crosshair", OCR_CROSS),
    ("UpArrow", OCR_UP),
    ("SizeNWSE", OCR_SIZENWSE),
    ("SizeNESW", OCR_SIZENESW),
    ("SizeWE", OCR_SIZEWE),
    ("SizeNS", OCR_SIZENS),
    ("SizeAll", OCR_SIZEALL),
    ("No", OCR_NO),
    ("Hand", OCR_HAND),
    ("AppStarting", OCR_APPSTARTING),
    ("Help", OCR_HELP),
];

pub fn set_dir(path: PathBuf) {
    let _ = DIR.set(path);
}

pub fn apply(profile: &Profile) -> Result<(), String> {
    let pixels = cursor_pixels(profile.cursor.size);
    if let Some(set) = theme(&profile.cursor.scheme) {
        install(set, pixels, profile.cursor.shadow)
    } else {
        restore_system(pixels)
    }
}

pub fn reload() {
    unsafe {
        let _ = SystemParametersInfoW(SPI_SETCURSORS, 0, None, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
    }
}

fn install(set: &Theme, pixels: u32, shadow: bool) -> Result<(), String> {
    // Other profile edits also reapply Windows settings. Only rasterize when the artwork changes.
    static RENDERED: Mutex<Option<(&'static str, u32, bool)>> = Mutex::new(None);
    let variant = (set.label, pixels, shadow);
    let mut rendered = RENDERED.lock().unwrap_or_else(|error| error.into_inner());
    let dir = cursor_dir()?;
    backup_if_needed()?;
    let files = ROLES.map(|(name, id)| (name, id, dir.join(format!("{name}.cur"))));
    if *rendered != Some(variant) || files.iter().any(|(_, _, path)| !path.is_file()) {
        *rendered = None;
        for (name, _, path) in &files {
            let bytes = cursor_file(set, name, pixels, shadow)?;
            fs::write(path, bytes).map_err(|error| error.to_string())?;
        }
        *rendered = Some(variant);
    }
    let key = cursors_key()?;
    for (name, _, path) in &files {
        key.set_value(*name, &path.to_string_lossy().as_ref()).map_err(|error| error.to_string())?;
    }
    key.set_value("", &format!("A1152 {}", set.label)).map_err(|error| error.to_string())?;
    reload();
    for (_, id, path) in &files {
        set_from_file(path, *id, pixels)?;
    }
    Ok(())
}

fn restore_system(pixels: u32) -> Result<(), String> {
    if let Some(backup) = read_backup()? {
        let key = cursors_key()?;
        for (name, value) in backup {
            key.set_value(&name, &value).map_err(|error| error.to_string())?;
        }
    }
    reload();
    let key = cursors_key()?;
    for (name, id) in ROLES {
        let path: String = key.get_value(name).unwrap_or_default();
        if path.is_empty() {
            continue;
        }
        let _ = set_from_file(Path::new(&path), id, pixels);
    }
    Ok(())
}

fn set_from_file(path: &Path, id: SYSTEM_CURSOR_ID, pixels: u32) -> Result<(), String> {
    let wide: Vec<u16> = path.to_string_lossy().encode_utf16().chain(std::iter::once(0)).collect();
    let handle = unsafe {
        LoadImageW(
            None,
            PCWSTR(wide.as_ptr()),
            IMAGE_CURSOR,
            pixels as i32,
            pixels as i32,
            LR_LOADFROMFILE,
        )
    }
    .map_err(|error| error.to_string())?;
    unsafe { SetSystemCursor(HCURSOR(handle.0), id).map_err(|error| error.to_string()) }
}

fn cursor_dir() -> Result<PathBuf, String> {
    let root = DIR.get().ok_or_else(|| "Cursor folder is not ready.".to_string())?;
    let dir = root.join("cursors");
    fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
    Ok(dir)
}

fn cursors_key() -> Result<RegKey, String> {
    RegKey::predef(HKEY_CURRENT_USER)
        .create_subkey("Control Panel\\Cursors")
        .map(|(key, _)| key)
        .map_err(|error| error.to_string())
}

fn backup_path() -> Result<PathBuf, String> {
    let root = DIR.get().ok_or_else(|| "Cursor folder is not ready.".to_string())?;
    Ok(root.join("cursor-backup.json"))
}

fn backup_if_needed() -> Result<(), String> {
    let path = backup_path()?;
    if path.exists() {
        return Ok(());
    }
    let key = cursors_key()?;
    let mut saved = Vec::new();
    for name in ROLES.iter().map(|(name, _)| *name).chain(["", "NWPen", "Pin", "Person"]) {
        if let Ok(value) = key.get_value::<String, _>(name) {
            saved.push((name.to_string(), value));
        }
    }
    let text = serde_json::to_string_pretty(&saved).map_err(|error| error.to_string())?;
    fs::write(path, text).map_err(|error| error.to_string())
}

fn read_backup() -> Result<Option<Vec<(String, String)>>, String> {
    let path = backup_path()?;
    if !path.exists() {
        return Ok(None);
    }
    let text = fs::read_to_string(path).map_err(|error| error.to_string())?;
    serde_json::from_str(&text).map(Some).map_err(|error| error.to_string())
}

fn cursor_file(set: &Theme, name: &str, pixels: u32, shadow: bool) -> Result<Vec<u8>, String> {
    let (bitmap, x, y) = set.render(name, pixels, shadow)?;
    Ok(encode_cur(&bitmap, pixels as usize, x, y))
}

fn encode_cur(pixels: &[u32], size: usize, hot_x: u16, hot_y: u16) -> Vec<u8> {
    let xor_len = size * size * 4;
    let and_stride = ((size + 31) / 32) * 4;
    let and_len = and_stride * size;
    let image_len = 40 + xor_len + and_len;
    let mut out = Vec::with_capacity(22 + image_len);
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    let dim = size as u8;
    out.push(dim);
    out.push(dim);
    out.push(0);
    out.push(0);
    out.extend_from_slice(&hot_x.to_le_bytes());
    out.extend_from_slice(&hot_y.to_le_bytes());
    out.extend_from_slice(&(image_len as u32).to_le_bytes());
    out.extend_from_slice(&22u32.to_le_bytes());
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(size as i32).to_le_bytes());
    out.extend_from_slice(&((size * 2) as i32).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&(xor_len as u32).to_le_bytes());
    out.extend_from_slice(&0i32.to_le_bytes());
    out.extend_from_slice(&0i32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    for y in (0..size).rev() {
        for x in 0..size {
            out.extend_from_slice(&pixels[y * size + x].to_le_bytes());
        }
    }
    let mask = out.len();
    out.resize(mask + and_len, 0);
    for (y, row) in pixels.chunks_exact(size).rev().enumerate() {
        for (x, pixel) in row.iter().enumerate() {
            if pixel >> 24 == 0 {
                out[mask + y * and_stride + x / 8] |= 0x80 >> (x % 8);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn office_sets_render_distinct_windows_cursors_for_every_role() {
        let mut arrows = std::collections::HashSet::new();
        for id in ["mac", "porcelain", "ink", "cobalt", "jade", "brass", "garnet", "slate"] {
            let set = theme(id).unwrap();
            for (role, _) in ROLES {
                let bytes = cursor_file(set, role, 32, false).unwrap();
                assert_eq!(&bytes[2..8], &[2, 0, 1, 0, 32, 32]);
                assert_eq!(bytes.len(), 62 + 4096 + 128);
                let mut alpha = bytes[62..62 + 4096].chunks_exact(4).map(|pixel| pixel[3]);
                assert!(alpha.clone().any(|a| a == 255), "{id} {role}");
                assert!(alpha.any(|a| a > 0 && a < 255), "{id} {role}");
                assert_eq!(bytes[62 + 4096], 255);
                if role == "Arrow" {
                    assert!(arrows.insert(bytes));
                }
            }
        }
    }

    #[test]
    fn shadow_adds_soft_coverage_below_the_pointer_without_moving_the_tip() {
        let mac = theme("mac").unwrap();
        for size in [32, 48, 64] {
            let (flat, x, y) = mac.render("Arrow", size, false).unwrap();
            let (raised, sx, sy) = mac.render("Arrow", size, true).unwrap();
            assert_eq!((sx, sy), (x, y));
            let below = (size * size * 18 / 32) as usize;
            assert!(flat[below..].iter().zip(&raised[below..]).any(|(&before, &after)| {
                before == 0 && (50..220).contains(&(after >> 24))
            }));
            let starting = cursor_file(mac, "AppStarting", size, true).unwrap();
            assert_eq!(&starting[10..12], &x.to_le_bytes());
            assert_eq!(&starting[12..14], &y.to_le_bytes());
        }
    }
}
