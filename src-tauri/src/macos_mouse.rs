use std::ffi::c_void;
use std::sync::atomic::{AtomicU32, Ordering};

use core_foundation::base::{CFType, CFTypeRef, TCFType};
use core_foundation::boolean::CFBoolean;
use core_foundation::number::CFNumber;
use core_foundation::string::CFString;
use serde::Serialize;

use crate::profile::{Profile, MAX_CURSOR_SIZE};

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemMouse {
    pub pointer_speed: u32,
    pub curve: String,
    pub scroll_lines: u32,
    pub scroll_page: bool,
    pub double_click_ms: u32,
    pub drag_px: u32,
    pub trails: u32,
    pub snap_to_default: bool,
    pub hide_while_typing: bool,
    pub cursor_shadow: bool,
    pub cursor_size: u32,
}

impl Default for SystemMouse {
    fn default() -> Self {
        Self {
            pointer_speed: 10,
            curve: "standard".into(),
            scroll_lines: 3,
            scroll_page: false,
            double_click_ms: 500,
            drag_px: 4,
            trails: 0,
            snap_to_default: false,
            hide_while_typing: false,
            cursor_shadow: false,
            cursor_size: 1,
        }
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    pub name: String,
    pub id: String,
    pub a1152: bool,
    pub polling_hz: u32,
}

const APPLE_VENDOR: i32 = 0x05AC;
const A1152_PRODUCT: i32 = 0x0304;
static APPLIED_CURSOR: AtomicU32 = AtomicU32::new(u32::MAX);

pub fn read() -> Result<SystemMouse, String> {
    let scaling = pref_f64("com.apple.mouse.scaling").or_else(hid_mouse_accel).unwrap_or(1.5);
    let curve = if scaling < 0.0 || hid_linear() {
        "flat".into()
    } else if scaling >= 2.2 {
        "snappy".into()
    } else {
        "standard".into()
    };
    let scroll = pref_f64("com.apple.scrollwheel.scaling").or_else(hid_scroll_accel).unwrap_or(0.3125);
    Ok(SystemMouse {
        pointer_speed: speed_from_scaling(scaling),
        curve,
        scroll_lines: lines_from_scroll(scroll),
        scroll_page: false,
        double_click_ms: double_click_ms(),
        drag_px: 4,
        trails: 0,
        snap_to_default: false,
        hide_while_typing: false,
        cursor_shadow: false,
        cursor_size: read_cursor_size(),
    })
}

pub fn apply(profile: &Profile) -> Result<(), String> {
    let mut errors = Vec::new();
    let speed = profile.speed.pointer_speed.clamp(1, 20);
    let scaling = match profile.speed.curve.as_str() {
        "flat" => -1.0,
        "snappy" => (scaling_from_speed(speed) * 1.25).clamp(0.0, 3.0),
        _ => scaling_from_speed(speed),
    };
    if let Err(error) = write_pref_f64(".GlobalPreferences", "com.apple.mouse.scaling", scaling)
        .and_then(|()| write_pref_f64("NSGlobalDomain", "com.apple.mouse.scaling", scaling))
        .and_then(|()| set_hid_accel("HIDMouseAcceleration", if scaling < 0.0 { -1.0 } else { scaling }))
    {
        errors.push(format!("Pointer speed: {error}"));
    }
    let lines = if profile.speed.scroll_page { 100 } else { profile.speed.scroll_lines.clamp(1, 100) };
    let scroll = scroll_from_lines(lines);
    if let Err(error) = write_pref_f64("NSGlobalDomain", "com.apple.scrollwheel.scaling", scroll)
        .and_then(|()| set_hid_accel("HIDScrollAcceleration", scroll))
    {
        errors.push(format!("Scroll lines: {error}"));
    }
    if let Err(error) = write_natural(profile.speed.natural_scroll) {
        errors.push(format!("Natural scroll: {error}"));
    }
    if let Err(error) = crate::cursors::apply(profile) {
        errors.push(format!("Cursor: {error}"));
    } else {
        APPLIED_CURSOR.store(profile.cursor.size.clamp(1, MAX_CURSOR_SIZE), Ordering::Release);
    }
    if errors.is_empty() { Ok(()) } else { Err(errors.join(" ")) }
}

pub fn set_autostart(enabled: bool) -> Result<(), String> {
    let path = launch_agent_path()?;
    if enabled {
        let exe = std::env::current_exe().map_err(|error| error.to_string())?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|error| error.to_string())?;
        }
        let plist = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>com.northeasternsoftware.a1152</string>
  <key>ProgramArguments</key>
  <array><string>{}</string></array>
  <key>RunAtLoad</key><true/>
</dict>
</plist>
"#,
            xml_escape(&exe.to_string_lossy())
        );
        std::fs::write(&path, plist).map_err(|error| error.to_string())
    } else if path.exists() {
        std::fs::remove_file(path).map_err(|error| error.to_string())
    } else {
        Ok(())
    }
}

pub fn devices() -> Vec<Device> {
    let found = unsafe { enumerate_devices() }.unwrap_or_default();
    if found.is_empty() {
        ioreg_devices()
    } else {
        found
    }
}

fn speed_from_scaling(scaling: f64) -> u32 {
    if scaling < 0.0 {
        return 10;
    }
    ((scaling / 1.5) * 10.0).round().clamp(1.0, 20.0) as u32
}

fn scaling_from_speed(speed: u32) -> f64 {
    (speed as f64 / 10.0) * 1.5
}

fn lines_from_scroll(scroll: f64) -> u32 {
    ((scroll / 0.3125) * 3.0).round().clamp(1.0, 100.0) as u32
}

fn scroll_from_lines(lines: u32) -> f64 {
    (lines as f64 / 3.0) * 0.3125
}

fn read_cursor_size() -> u32 {
    let step = crate::cursors::cursor_size_step();
    if step != 0 {
        return step;
    }
    let size = pref_f64_app("com.apple.universalaccess", "mouseDriverCursorSize").unwrap_or(1.0);
    if size >= 1.85 {
        3
    } else if size >= 1.35 {
        2
    } else {
        1
    }
}

fn double_click_ms() -> u32 {
    nsevent_double_click_ms().unwrap_or(500).clamp(100, 900)
}

fn nsevent_double_click_ms() -> Option<u32> {
    unsafe {
        let class = objc_getClass(c"NSEvent".as_ptr());
        if class.is_null() {
            return None;
        }
        let sel = sel_registerName(c"doubleClickInterval".as_ptr());
        let seconds: f64 = objc_msg_send_f64(class, sel);
        if seconds.is_finite() && seconds > 0.0 {
            Some((seconds * 1000.0).round() as u32)
        } else {
            None
        }
    }
}

fn launch_agent_path() -> Result<std::path::PathBuf, String> {
    let home = std::env::var("HOME").map_err(|error| error.to_string())?;
    Ok(std::path::PathBuf::from(home).join("Library/LaunchAgents/com.northeasternsoftware.a1152.plist"))
}

fn xml_escape(value: &str) -> String {
    value.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

fn write_natural(enabled: bool) -> Result<(), String> {
    write_pref_bool("NSGlobalDomain", "com.apple.swipescrolldirection", enabled)
}

fn hid_linear() -> bool {
    hid_accel("HIDMouseAcceleration").is_some_and(|value| value < 0.0)
}

fn hid_mouse_accel() -> Option<f64> {
    hid_accel("HIDMouseAcceleration")
}

fn hid_scroll_accel() -> Option<f64> {
    hid_accel("HIDScrollAcceleration")
}

fn pref_f64(key: &str) -> Option<f64> {
    pref_f64_app("NSGlobalDomain", key).or_else(|| pref_f64_app(".GlobalPreferences", key))
}

fn pref_f64_app(app: &str, key: &str) -> Option<f64> {
    let value = copy_pref(app, key)?;
    value.downcast::<CFNumber>().and_then(|number| number.to_f64())
}

fn write_pref_f64(app: &str, key: &str, value: f64) -> Result<(), String> {
    set_pref(app, key, CFNumber::from(value).as_CFTypeRef())
}

fn write_pref_bool(app: &str, key: &str, value: bool) -> Result<(), String> {
    set_pref(app, key, CFBoolean::from(value).as_CFTypeRef())
}

fn copy_pref(app: &str, key: &str) -> Option<CFType> {
    unsafe {
        let key = CFString::new(key);
        let app = CFString::new(app);
        let value = CFPreferencesCopyAppValue(key.as_concrete_TypeRef(), app.as_concrete_TypeRef());
        if value.is_null() {
            None
        } else {
            Some(CFType::wrap_under_create_rule(value))
        }
    }
}

fn set_pref(app: &str, key: &str, value: CFTypeRef) -> Result<(), String> {
    unsafe {
        let key = CFString::new(key);
        let app = CFString::new(app);
        CFPreferencesSetAppValue(key.as_concrete_TypeRef(), value, app.as_concrete_TypeRef());
        if CFPreferencesAppSynchronize(app.as_concrete_TypeRef()) {
            Ok(())
        } else {
            Err(format!("Could not save {key}."))
        }
    }
}

fn hid_accel(key: &str) -> Option<f64> {
    unsafe {
        let connect = hid_connect().ok()?;
        let key = CFString::new(key);
        let mut value: CFTypeRef = std::ptr::null();
        let status = IOHIDCopyCFTypeParameter(connect, key.as_concrete_TypeRef(), &mut value);
        let _ = IOServiceClose(connect);
        if status != 0 || value.is_null() {
            return None;
        }
        CFType::wrap_under_create_rule(value).downcast::<CFNumber>().and_then(|number| number.to_f64())
    }
}

fn set_hid_accel(key: &str, value: f64) -> Result<(), String> {
    unsafe {
        let connect = hid_connect()?;
        let key_ref = CFString::new(key);
        let number = CFNumber::from(value);
        let status = IOHIDSetCFTypeParameter(connect, key_ref.as_concrete_TypeRef(), number.as_CFTypeRef());
        let _ = IOServiceClose(connect);
        if status == 0 {
            Ok(())
        } else {
            Err(format!("HID parameter {key} failed ({status})."))
        }
    }
}

unsafe fn hid_connect() -> Result<u32, String> {
    let matching = IOServiceMatching(c"IOHIDSystem".as_ptr());
    if matching.is_null() {
        return Err("IOHIDSystem is unavailable.".into());
    }
    let service = IOServiceGetMatchingService(0, matching);
    if service == 0 {
        return Err("IOHIDSystem is unavailable.".into());
    }
    let mut connect = 0u32;
    let status = IOServiceOpen(service, mach_task_self(), 1, &mut connect);
    IOObjectRelease(service);
    if status == 0 {
        Ok(connect)
    } else {
        Err(format!("Could not open IOHIDSystem ({status})."))
    }
}

unsafe fn enumerate_devices() -> Result<Vec<Device>, String> {
    let manager = IOHIDManagerCreate(std::ptr::null(), 0);
    if manager.is_null() {
        return Ok(Vec::new());
    }
    IOHIDManagerSetDeviceMatching(manager, std::ptr::null());
    if IOHIDManagerOpen(manager, 0) != 0 {
        CFRelease(manager as CFTypeRef);
        return Ok(Vec::new());
    }
    let devices = IOHIDManagerCopyDevices(manager);
    let mut found = Vec::new();
    if !devices.is_null() {
        let count = CFSetGetCount(devices);
        let mut values = vec![std::ptr::null(); count as usize];
        CFSetGetValues(devices, values.as_mut_ptr());
        for device in values {
            if device.is_null() {
                continue;
            }
            let usage_page = hid_number(device, "PrimaryUsagePage").unwrap_or(0);
            let usage = hid_number(device, "PrimaryUsage").unwrap_or(0);
            if usage_page != 1 || (usage != 2 && usage != 1) {
                continue;
            }
            if usage == 1 {
                continue;
            }
            let vendor = hid_number(device, "VendorID").unwrap_or(0);
            let product = hid_number(device, "ProductID").unwrap_or(0);
            let name = hid_string(device, "Product").unwrap_or_else(|| format!("VID_{vendor:04X} PID_{product:04X}"));
            let a1152 = is_a1152(&name, vendor, product);
            let interval = hid_number(device, "ReportInterval").unwrap_or(0);
            found.push(Device {
                name,
                id: format!("VID_{vendor:04X} PID_{product:04X}"),
                a1152,
                polling_hz: polling_hz(interval),
            });
            if found.len() == 8 {
                break;
            }
        }
        CFRelease(devices as CFTypeRef);
    }
    IOHIDManagerClose(manager, 0);
    CFRelease(manager as CFTypeRef);
    Ok(found)
}

fn ioreg_devices() -> Vec<Device> {
    let Ok(output) = std::process::Command::new("ioreg").args(["-r", "-c", "IOHIDDevice", "-l", "-w", "0"]).output() else {
        return Vec::new();
    };
    let text = String::from_utf8_lossy(&output.stdout);
    let mut found = Vec::new();
    let mut name = String::new();
    let mut vendor = 0i32;
    let mut product = 0i32;
    let mut usage_page = 0i32;
    let mut usage = 0i32;
    let mut interval = 0i32;
    let flush = |found: &mut Vec<Device>, name: &str, vendor: i32, product: i32, usage_page: i32, usage: i32, interval: i32| {
        if usage_page != 1 || usage != 2 || name.is_empty() {
            return;
        }
        if found.iter().any(|device| device.name == name && device.id == format!("VID_{vendor:04X} PID_{product:04X}")) {
            return;
        }
        found.push(Device {
            name: name.to_string(),
            id: format!("VID_{vendor:04X} PID_{product:04X}"),
            a1152: is_a1152(name, vendor, product),
            polling_hz: polling_hz(interval),
        });
    };
    for line in text.lines() {
        let line = line.trim().trim_start_matches('|').trim();
        if line.starts_with("+-o ") {
            flush(&mut found, &name, vendor, product, usage_page, usage, interval);
            name.clear();
            vendor = 0;
            product = 0;
            usage_page = 0;
            usage = 0;
            interval = 0;
            if found.len() == 8 {
                break;
            }
            continue;
        }
        if let Some(value) = plist_string(line, "Product") {
            name = value;
        } else if let Some(value) = plist_number(line, "VendorID") {
            vendor = value;
        } else if let Some(value) = plist_number(line, "ProductID") {
            product = value;
        } else if let Some(value) = plist_number(line, "PrimaryUsagePage") {
            usage_page = value;
        } else if let Some(value) = plist_number(line, "PrimaryUsage") {
            usage = value;
        } else if let Some(value) = plist_number(line, "ReportInterval") {
            interval = value;
        }
    }
    flush(&mut found, &name, vendor, product, usage_page, usage, interval);
    found.truncate(8);
    found
}

fn polling_hz(interval_us: i32) -> u32 {
    if interval_us <= 0 {
        0
    } else {
        (1_000_000 / interval_us as u32).max(1)
    }
}

fn plist_string(line: &str, key: &str) -> Option<String> {
    let prefix = format!("\"{key}\" = \"");
    let rest = line.strip_prefix(&prefix)?;
    Some(rest.trim_end_matches('"').to_string())
}

fn plist_number(line: &str, key: &str) -> Option<i32> {
    let prefix = format!("\"{key}\" = ");
    line.strip_prefix(&prefix)?.trim().parse().ok()
}

fn is_a1152(name: &str, vendor: i32, product: i32) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.contains("a1152")
        || (vendor == APPLE_VENDOR && product == A1152_PRODUCT)
        || lower.contains("apple optical usb mouse")
}

unsafe fn hid_number(device: *const c_void, key: &str) -> Option<i32> {
    let key = CFString::new(key);
    let value = IOHIDDeviceGetProperty(device, key.as_concrete_TypeRef());
    if value.is_null() {
        return None;
    }
    CFType::wrap_under_get_rule(value).downcast::<CFNumber>().and_then(|number| number.to_i32())
}

unsafe fn hid_string(device: *const c_void, key: &str) -> Option<String> {
    let key = CFString::new(key);
    let value = IOHIDDeviceGetProperty(device, key.as_concrete_TypeRef());
    if value.is_null() {
        return None;
    }
    Some(CFString::wrap_under_get_rule(value as _).to_string())
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFPreferencesCopyAppValue(key: core_foundation::string::CFStringRef, app: core_foundation::string::CFStringRef) -> CFTypeRef;
    fn CFPreferencesSetAppValue(key: core_foundation::string::CFStringRef, value: CFTypeRef, app: core_foundation::string::CFStringRef);
    fn CFPreferencesAppSynchronize(app: core_foundation::string::CFStringRef) -> bool;
    fn CFRelease(cf: CFTypeRef);
    fn CFSetGetCount(set: *const c_void) -> isize;
    fn CFSetGetValues(set: *const c_void, values: *mut *const c_void);
}

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOServiceMatching(name: *const i8) -> *mut c_void;
    fn IOServiceGetMatchingService(master: u32, matching: *mut c_void) -> u32;
    fn IOServiceOpen(service: u32, task: u32, kind: u32, connect: *mut u32) -> i32;
    fn IOServiceClose(connect: u32) -> i32;
    fn IOObjectRelease(object: u32) -> i32;
    fn IOHIDCopyCFTypeParameter(connect: u32, key: core_foundation::string::CFStringRef, value: *mut CFTypeRef) -> i32;
    fn IOHIDSetCFTypeParameter(connect: u32, key: core_foundation::string::CFStringRef, value: CFTypeRef) -> i32;
    fn IOHIDManagerCreate(allocator: *const c_void, options: u32) -> *mut c_void;
    fn IOHIDManagerSetDeviceMatching(manager: *mut c_void, matching: *const c_void);
    fn IOHIDManagerOpen(manager: *mut c_void, options: u32) -> i32;
    fn IOHIDManagerCopyDevices(manager: *mut c_void) -> *const c_void;
    fn IOHIDManagerClose(manager: *mut c_void, options: u32) -> i32;
    fn IOHIDDeviceGetProperty(device: *const c_void, key: core_foundation::string::CFStringRef) -> CFTypeRef;
}

#[link(name = "objc", kind = "dylib")]
unsafe extern "C" {
    fn objc_getClass(name: *const i8) -> *mut c_void;
    fn sel_registerName(name: *const i8) -> *mut c_void;
    fn objc_msgSend();
}

unsafe fn objc_msg_send_f64(receiver: *mut c_void, sel: *mut c_void) -> f64 {
    let send: unsafe extern "C" fn(*mut c_void, *mut c_void) -> f64 = std::mem::transmute(objc_msgSend as *const ());
    send(receiver, sel)
}

unsafe extern "C" {
    fn mach_task_self() -> u32;
}

// AppKit must be loaded before NSEvent is messaged.
#[used]
static APPKIT: () = {
    #[link(name = "AppKit", kind = "framework")]
    unsafe extern "C" {}
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_this_mac_scaling_onto_the_windows_speed_steps() {
        assert_eq!(speed_from_scaling(1.5), 10);
        assert_eq!(scaling_from_speed(10), 1.5);
        assert!((1..=20).contains(&speed_from_scaling(0.0)));
        assert_eq!(speed_from_scaling(3.0), 20);
    }

    #[test]
    fn recognizes_the_wired_apple_mouse() {
        assert!(is_a1152("Apple Optical USB Mouse", 0x05AC, 0x0304));
        assert!(is_a1152("A1152", 0, 0));
        assert!(!is_a1152("USB Receiver", 0x046D, 0xC52B));
    }

    #[test]
    fn reads_the_live_pointer_without_changing_it() {
        let before = pref_f64("com.apple.mouse.scaling");
        let system = read().expect("pointer settings");
        assert!((1..=20).contains(&system.pointer_speed));
        assert!((100..=900).contains(&system.double_click_ms));
        assert_eq!(pref_f64("com.apple.mouse.scaling"), before);
        let found = devices();
        assert!(found.iter().any(|device| device.a1152), "expected the Apple Optical USB Mouse, got {found:?}");
        let fallback = ioreg_devices();
        assert!(fallback.iter().any(|device| device.a1152), "ioreg fallback missed the mouse: {fallback:?}");
    }
}
