use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Mutex;

use core_foundation::array::CFArray;
use core_foundation::base::{CFType, TCFType};
use core_graphics::base::CGFloat;
use core_graphics::color_space::CGColorSpace;
use core_graphics::data_provider::CGDataProvider;
use core_graphics::geometry::{CGPoint, CGSize};
use core_graphics::image::{CGImage, CGImageAlphaInfo};
use std::sync::Arc;

use crate::cursor_art::{theme, Theme};
use crate::profile::{cursor_pixels, Profile, MAX_CURSOR_SIZE};

const ROLES: [(&str, &[&str]); 14] = [
    ("Arrow", &[
        "com.apple.coregraphics.Arrow",
        "com.apple.coregraphics.ArrowCtx",
        "com.apple.coregraphics.ArrowS",
        "com.apple.cursor.0",
        "com.apple.cursor.24",
    ]),
    ("IBeam", &[
        "com.apple.coregraphics.IBeam",
        "com.apple.coregraphics.IBeamXOR",
        "com.apple.coregraphics.IBeamS",
        "com.apple.cursor.1",
        "com.apple.cursor.26",
    ]),
    ("Wait", &["com.apple.coregraphics.Wait", "com.apple.cursor.4"]),
    ("Crosshair", &["com.apple.cursor.7", "com.apple.cursor.8", "com.apple.cursor.20"]),
    ("UpArrow", &[]),
    ("SizeNWSE", &["com.apple.cursor.34", "com.apple.cursor.29", "com.apple.cursor.35"]),
    ("SizeNESW", &["com.apple.cursor.30", "com.apple.cursor.33", "com.apple.cursor.37"]),
    ("SizeWE", &["com.apple.cursor.19", "com.apple.cursor.28", "com.apple.cursor.17", "com.apple.cursor.18"]),
    ("SizeNS", &["com.apple.cursor.23", "com.apple.cursor.32", "com.apple.cursor.21", "com.apple.cursor.22"]),
    ("SizeAll", &["com.apple.coregraphics.Move", "com.apple.cursor.39"]),
    ("No", &["com.apple.cursor.3"]),
    ("Hand", &["com.apple.cursor.13", "com.apple.cursor.2"]),
    ("AppStarting", &[]),
    ("Help", &["com.apple.cursor.40", "com.apple.coregraphics.ArrowCtx"]),
];

static APPLIED: Mutex<Option<(&'static str, u32, bool)>> = Mutex::new(None);
static SAVED_SCALE: AtomicU32 = AtomicU32::new(0);
static CUSTOM: AtomicBool = AtomicBool::new(false);

pub fn set_dir(_path: std::path::PathBuf) {}

pub fn apply(profile: &Profile) -> Result<(), String> {
    remember_scale();
    let size = profile.cursor.size.clamp(1, MAX_CURSOR_SIZE);
    if let Some(set) = theme(&profile.cursor.scheme) {
        install(set, cursor_pixels(size), profile.cursor.shadow)?;
        set_scale(1.0)?;
        CUSTOM.store(true, Ordering::Release);
    } else {
        restore_art()?;
        set_scale(scale_for_size(size))?;
        CUSTOM.store(false, Ordering::Release);
    }
    Ok(())
}

pub fn reload() {
    let _ = restore_art();
    if let Some(scale) = saved_scale() {
        let _ = set_scale(scale);
    }
    CUSTOM.store(false, Ordering::Release);
    *APPLIED.lock().unwrap_or_else(|error| error.into_inner()) = None;
}

pub fn cursor_size_step() -> u32 {
    let scale = current_scale().unwrap_or(1.0);
    if scale >= 1.85 {
        3
    } else if scale >= 1.35 {
        2
    } else {
        1
    }
}

fn install(set: &Theme, pixels: u32, shadow: bool) -> Result<(), String> {
    let variant = (set.label, pixels, shadow);
    let mut applied = APPLIED.lock().unwrap_or_else(|error| error.into_inner());
    if *applied == Some(variant) && CUSTOM.load(Ordering::Acquire) {
        activate("com.apple.coregraphics.Arrow");
        return Ok(());
    }
    restore_art()?;
    let retina = pixels.saturating_mul(2);
        for (role, names) in ROLES {
            if names.is_empty() {
                continue;
            }
            let (bitmap, hot_x, hot_y) = set.render(role, retina, shadow)?;
            let image = cursor_image(&bitmap, retina)?;
            let hotspot = CGPoint::new(f64::from(hot_x) / 2.0, f64::from(hot_y) / 2.0);
            let point = CGSize::new(f64::from(pixels), f64::from(pixels));
            for name in names {
                register(name, &image, point, hotspot)?;
                activate(name);
            }
        }
    unsafe { CGSSetDockCursorOverride(connection(), false) };
    activate("com.apple.coregraphics.Arrow");
    *applied = Some(variant);
    Ok(())
}

fn restore_art() -> Result<(), String> {
    // Arrow overrides survive CoreCursorUnregisterAll, so put the built-in images back by name.
    const SYSTEM: [(i32, &[&str]); 8] = [
        (0, &["com.apple.coregraphics.Arrow", "com.apple.coregraphics.ArrowS", "com.apple.cursor.0"]),
        (1, &["com.apple.coregraphics.IBeam", "com.apple.coregraphics.IBeamS", "com.apple.cursor.1"]),
        (2, &["com.apple.coregraphics.IBeamXOR"]),
        (3, &["com.apple.coregraphics.Alias"]),
        (4, &["com.apple.coregraphics.Copy", "com.apple.cursor.5"]),
        (5, &["com.apple.coregraphics.Move", "com.apple.cursor.39"]),
        (6, &["com.apple.coregraphics.ArrowCtx", "com.apple.cursor.24"]),
        (7, &["com.apple.coregraphics.Wait", "com.apple.cursor.4"]),
    ];
    unsafe {
        let cid = connection();
        CoreCursorUnregisterAll(cid);
        for cursor in 0..=43 {
            CoreCursorSet(cid, cursor);
        }
        CGSSetSystemDefinedCursor(cid, 0);
    }
    for (cursor, names) in SYSTEM {
        if let Some((image, size, hotspot)) = system_cursor_image(cursor) {
            for name in names {
                let _ = register(name, &image, size, hotspot);
                activate(name);
            }
        }
    }
    unsafe { CGSSetSystemDefinedCursor(connection(), 0) };
    Ok(())
}

fn system_cursor_image(cursor: i32) -> Option<(CGImage, CGSize, CGPoint)> {
    let mut size = 256 * 256 * 4;
    let mut buffer = vec![0u8; size];
    let mut row = 0usize;
    let mut rect = core_graphics::geometry::CGRect::new(&CGPoint::new(0.0, 0.0), &CGSize::new(0.0, 0.0));
    let mut hotspot = CGPoint::new(0.0, 0.0);
    let mut depth = 0i32;
    let mut components = 0i32;
    let mut bits = 0i32;
    let error = unsafe {
        CGSGetSystemDefinedCursorData(
            connection(),
            cursor,
            buffer.as_mut_ptr() as *mut c_void,
            &mut size,
            &mut row,
            &mut rect,
            &mut hotspot,
            &mut depth,
            &mut components,
            &mut bits,
        )
    };
    if error != 0 || rect.size.width < 1.0 || rect.size.height < 1.0 || row == 0 {
        return None;
    }
    let width = rect.size.width as usize;
    let height = rect.size.height as usize;
    let mut owned = vec![0u8; width * height * 4];
    for y in 0..height {
        let source = y * row;
        let dest = y * width * 4;
        if source + width * 4 <= buffer.len() {
            owned[dest..dest + width * 4].copy_from_slice(&buffer[source..source + width * 4]);
        }
    }
    let provider = CGDataProvider::from_buffer(Arc::new(owned));
    let space = CGColorSpace::create_device_rgb();
    // System cursor bytes are premultiplied ARGB in big-endian order.
    let image = CGImage::new(
        width,
        height,
        8,
        32,
        width * 4,
        &space,
        CGImageAlphaInfo::CGImageAlphaPremultipliedFirst as u32 | (4 << 12),
        &provider,
        false,
        0,
    );
    if image.width() == 0 {
        return None;
    }
    let scale = if rect.size.width > 40.0 { 2.0 } else { 1.0 };
    let point = CGSize::new(rect.size.width / scale, rect.size.height / scale);
    let hot = CGPoint::new(hotspot.x / scale, hotspot.y / scale);
    Some((image, point, hot))
}

fn register(name: &str, image: &CGImage, size: CGSize, hotspot: CGPoint) -> Result<(), String> {
    let c_name = std::ffi::CString::new(name).map_err(|error| error.to_string())?;
    let images = cursor_images(image);
    let mut seed = 0i32;
    let error = unsafe {
        CGSRegisterCursorWithImages(
            connection(),
            c_name.as_ptr(),
            true,
            true,
            size,
            hotspot,
            1,
            0.0,
            images.as_concrete_TypeRef() as *const c_void,
            &mut seed,
        )
    };
    if error == 0 {
        Ok(())
    } else {
        Err(format!("Could not apply the {name} pointer."))
    }
}

fn activate(name: &str) {
    let Ok(c_name) = std::ffi::CString::new(name) else { return };
    let mut seed = 0i32;
    unsafe {
        CGSSetRegisteredCursor(connection(), c_name.as_ptr(), &mut seed);
    }
}

fn image_ptr(image: &CGImage) -> *const c_void {
    // CGImage is a Core Foundation pointer wrapper.
    unsafe { *(image as *const CGImage as *const *const c_void) }
}

fn cursor_images(image: &CGImage) -> CFArray<CFType> {
    let wrapped = unsafe { CFType::wrap_under_get_rule(image_ptr(image) as _) };
    CFArray::from_CFTypes(&[wrapped])
}

fn cursor_image(pixels: &[u32], side: u32) -> Result<CGImage, String> {
    let mut rgba = Vec::with_capacity(pixels.len() * 4);
    for pixel in pixels {
        let alpha = (pixel >> 24) & 0xff;
        let red = (pixel >> 16) & 0xff;
        let green = (pixel >> 8) & 0xff;
        let blue = pixel & 0xff;
        let premul = |channel: u32| ((channel * alpha + 127) / 255) as u8;
        rgba.extend_from_slice(&[premul(red), premul(green), premul(blue), alpha as u8]);
    }
    let provider = CGDataProvider::from_buffer(Arc::new(rgba));
    let space = CGColorSpace::create_device_rgb();
    let image = CGImage::new(
        side as usize,
        side as usize,
        8,
        32,
        side as usize * 4,
        &space,
        CGImageAlphaInfo::CGImageAlphaPremultipliedLast as u32,
        &provider,
        false,
        0,
    );
    if image.width() == 0 {
        Err("Could not build the pointer image.".into())
    } else {
        Ok(image)
    }
}

fn scale_for_size(size: u32) -> f32 {
    match size {
        3 => 2.0,
        2 => 1.5,
        _ => 1.0,
    }
}

fn remember_scale() {
    if SAVED_SCALE.load(Ordering::Acquire) != 0 {
        return;
    }
    if let Some(scale) = current_scale() {
        SAVED_SCALE.store(scale.to_bits(), Ordering::Release);
    }
}

fn saved_scale() -> Option<f32> {
    let bits = SAVED_SCALE.load(Ordering::Acquire);
    (bits != 0).then(|| f32::from_bits(bits))
}

fn current_scale() -> Option<f32> {
    let mut scale = 1.0f32;
    let error = unsafe { CGSGetCursorScale(connection(), &mut scale) };
    (error == 0 && scale.is_finite() && scale > 0.0).then_some(scale)
}

fn set_scale(scale: f32) -> Result<(), String> {
    let error = unsafe { CGSSetCursorScale(connection(), scale) };
    if error == 0 {
        Ok(())
    } else {
        Err("Could not set the pointer size.".into())
    }
}

fn connection() -> i32 {
    unsafe { CGSMainConnectionID() }
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGSMainConnectionID() -> i32;
    fn CGSRegisterCursorWithImages(
        cid: i32,
        name: *const std::os::raw::c_char,
        globally: bool,
        instantly: bool,
        size: CGSize,
        hotspot: CGPoint,
        frame_count: usize,
        frame_duration: CGFloat,
        images: *const c_void,
        seed: *mut i32,
    ) -> i32;
    fn CGSSetRegisteredCursor(cid: i32, name: *const std::os::raw::c_char, seed: *mut i32) -> i32;
    fn CGSSetDockCursorOverride(cid: i32, enabled: bool);
    fn CGSSetSystemDefinedCursor(cid: i32, cursor: i32) -> i32;
    fn CGSGetCursorScale(cid: i32, scale: *mut f32) -> i32;
    fn CGSSetCursorScale(cid: i32, scale: f32) -> i32;
    fn CGSGetSystemDefinedCursorData(
        cid: i32,
        cursor: i32,
        data: *mut c_void,
        size: *mut usize,
        row: *mut usize,
        rect: *mut core_graphics::geometry::CGRect,
        hotspot: *mut CGPoint,
        depth: *mut i32,
        components: *mut i32,
        bits: *mut i32,
    ) -> i32;
}

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn CoreCursorUnregisterAll(cid: i32) -> i32;
    fn CoreCursorSet(cid: i32, cursor: i32) -> i32;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn office_sets_render_distinct_cursors_for_every_role() {
        let mut arrows = std::collections::HashSet::new();
        for id in ["mac", "porcelain", "ink", "cobalt", "jade", "brass", "garnet", "slate"] {
            let set = theme(id).unwrap();
            for (role, names) in ROLES {
                if role != "UpArrow" && role != "AppStarting" {
                    assert!(!names.is_empty(), "{role}");
                }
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
