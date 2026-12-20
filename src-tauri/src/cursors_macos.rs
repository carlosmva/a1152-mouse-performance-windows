use std::fs;
use std::path::PathBuf;
use std::sync::OnceLock;

use core_foundation::base::{CFTypeRef, TCFType};
use core_foundation::number::CFNumber;
use core_foundation::string::{CFString, CFStringRef};

use crate::cursor_art::theme;
use crate::profile::{cursor_pixels, Profile, MAX_CURSOR_SIZE};

static DIR: OnceLock<PathBuf> = OnceLock::new();

const ROLES: [&str; 14] = [
    "Arrow", "IBeam", "Wait", "Crosshair", "UpArrow", "SizeNWSE", "SizeNESW", "SizeWE", "SizeNS", "SizeAll", "No", "Hand",
    "AppStarting", "Help",
];

pub fn set_dir(path: PathBuf) {
    let _ = DIR.set(path);
}

pub fn apply(profile: &Profile) -> Result<(), String> {
    let size = profile.cursor.size.clamp(1, MAX_CURSOR_SIZE);
    let cursor_size = match size {
        3 => 2.0,
        2 => 1.5,
        _ => 1.0,
    };
    write_cursor_size(cursor_size)?;
    let pixels = cursor_pixels(size);
    if let Some(set) = theme(&profile.cursor.scheme) {
        let dir = cursor_dir()?;
        for role in ROLES {
            let (bitmap, _, _) = set.render(role, pixels, profile.cursor.shadow)?;
            fs::write(dir.join(format!("{role}.rgba")), pack(&bitmap)).map_err(|error| error.to_string())?;
        }
    }
    Ok(())
}

pub fn reload() {}

fn cursor_dir() -> Result<PathBuf, String> {
    let root = DIR.get().ok_or_else(|| "Cursor folder is not ready.".to_string())?;
    let dir = root.join("cursors");
    fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
    Ok(dir)
}

fn pack(pixels: &[u32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(pixels.len() * 4);
    for pixel in pixels {
        out.extend_from_slice(&pixel.to_le_bytes());
    }
    out
}

fn write_cursor_size(size: f64) -> Result<(), String> {
    unsafe {
        let app = CFString::new("com.apple.universalaccess");
        let key = CFString::new("mouseDriverCursorSize");
        let value = CFNumber::from(size);
        CFPreferencesSetAppValue(key.as_concrete_TypeRef(), value.as_CFTypeRef(), app.as_concrete_TypeRef());
        if CFPreferencesAppSynchronize(app.as_concrete_TypeRef()) {
            Ok(())
        } else {
            Err("Could not save the pointer size.".into())
        }
    }
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFPreferencesSetAppValue(key: CFStringRef, value: CFTypeRef, app: CFStringRef);
    fn CFPreferencesAppSynchronize(app: CFStringRef) -> bool;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cursor_art::theme;

    #[test]
    fn office_sets_render_distinct_cursors_for_every_role() {
        let mut arrows = std::collections::HashSet::new();
        for id in ["mac", "porcelain", "ink", "cobalt", "jade", "brass", "garnet", "slate"] {
            let set = theme(id).unwrap();
            for role in ROLES {
                let (pixels, _, _) = set.render(role, 32, false).unwrap();
                assert_eq!(pixels.len(), 32 * 32);
                assert!(pixels.iter().any(|pixel| pixel >> 24 == 255), "{id} {role}");
                if role == "Arrow" {
                    assert!(arrows.insert(pixels));
                }
            }
        }
    }
}
