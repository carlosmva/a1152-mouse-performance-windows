use std::sync::atomic::{AtomicU32, Ordering};

use serde::Serialize;
use winreg::enums::*;
use winreg::RegKey;
use windows::core::{w, HSTRING};
use windows::ApplicationModel::{StartupTask, StartupTaskState};
use windows::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, HANDLE, LPARAM, WPARAM};
use windows::Win32::Storage::Packaging::Appx::GetCurrentPackageFullName;
use windows::Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED};
use windows::Win32::UI::Input::RID_DEVICE_INFO_TYPE;
use windows::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime;
use windows::Win32::UI::Input::{
    GetRawInputDeviceInfoW, GetRawInputDeviceList, RAWINPUTDEVICELIST, RIDI_DEVICENAME, RIM_TYPEMOUSE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    SystemParametersInfoW, SPI_GETCURSORSHADOW, SPI_GETMOUSE, SPI_GETMOUSESPEED, SPI_GETMOUSETRAILS,
    SPI_GETMOUSEVANISH, SPI_GETSNAPTODEFBUTTON, SPI_GETWHEELSCROLLLINES, SPI_SETCURSORSHADOW, SPI_SETCURSORS,
    HWND_BROADCAST, SPI_SETDOUBLECLICKTIME, SPI_SETDRAGHEIGHT, SPI_SETDRAGWIDTH, SPI_SETMOUSE, SPI_SETMOUSESPEED,
    SPI_SETMOUSETRAILS, SPI_SETMOUSEVANISH, SPI_SETSNAPTODEFBUTTON, SPI_SETWHEELSCROLLLINES, SPIF_SENDCHANGE,
    SYSTEM_PARAMETERS_INFO_ACTION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SendNotifyMessageW, WM_SETTINGCHANGE,
};
use crate::profile::{cursor_pixels, Profile, MAX_CURSOR_SIZE};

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

fn spi_set(action: SYSTEM_PARAMETERS_INFO_ACTION, ui: u32, pv: Option<*mut core::ffi::c_void>) -> Result<(), String> {
    // SPIF_UPDATEINIFILE makes SPI_SETCURSORS fail on this Windows build. Registry writes
    // persist the values. SPIF_SENDCHANGE is what makes the pointer actually use them.
    unsafe { SystemParametersInfoW(action, ui, pv, SPIF_SENDCHANGE).map_err(|error| error.to_string()) }
}

fn notify_shell() {
    unsafe {
        let _ = SendNotifyMessageW(HWND_BROADCAST, WM_SETTINGCHANGE, WPARAM(0), LPARAM(w!("Accessibility").0 as isize));
        let _ = SendNotifyMessageW(HWND_BROADCAST, WM_SETTINGCHANGE, WPARAM(0), LPARAM(w!("ImmersiveColorSet").0 as isize));
    }
}

fn spi_get(action: SYSTEM_PARAMETERS_INFO_ACTION, pv: *mut core::ffi::c_void) -> Result<(), String> {
    unsafe {
        SystemParametersInfoW(action, 0, Some(pv), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)).map_err(|error| error.to_string())
    }
}

pub fn read() -> Result<SystemMouse, String> {
    let mut speed = 10u32;
    spi_get(SPI_GETMOUSESPEED, &mut speed as *mut u32 as *mut _)?;
    let mut mouse = [6i32, 10, 1];
    spi_get(SPI_GETMOUSE, mouse.as_mut_ptr() as *mut _)?;
    let mut lines = 3u32;
    spi_get(SPI_GETWHEELSCROLLLINES, &mut lines as *mut u32 as *mut _)?;
    let mut trails = 0i32;
    let _ = spi_get(SPI_GETMOUSETRAILS, &mut trails as *mut i32 as *mut _);
    let mut snap = 0i32;
    let _ = spi_get(SPI_GETSNAPTODEFBUTTON, &mut snap as *mut i32 as *mut _);
    let mut vanish = 0i32;
    let _ = spi_get(SPI_GETMOUSEVANISH, &mut vanish as *mut i32 as *mut _);
    let mut shadow = 0i32;
    let _ = spi_get(SPI_GETCURSORSHADOW, &mut shadow as *mut i32 as *mut _);
    let scroll_page = lines == u32::MAX;
    Ok(SystemMouse {
        pointer_speed: speed.clamp(1, 20),
        curve: curve_name(mouse[0], mouse[2]),
        scroll_lines: if scroll_page { 3 } else { lines.clamp(1, 100) },
        scroll_page,
        double_click_ms: unsafe { GetDoubleClickTime() }.clamp(100, 900),
        drag_px: read_drag().clamp(1, 32),
        trails: if trails <= 1 { 0 } else { trails as u32 }.min(7),
        snap_to_default: snap != 0,
        hide_while_typing: vanish != 0,
        cursor_shadow: shadow != 0,
        cursor_size: read_cursor_size(),
    })
}

fn curve_name(threshold: i32, accel: i32) -> String {
    if accel == 0 {
        "flat".into()
    } else if threshold <= 4 {
        "snappy".into()
    } else {
        "standard".into()
    }
}

fn curve_values(curve: &str) -> [i32; 3] {
    match curve {
        "flat" => [0, 0, 0],
        "snappy" => [2, 4, 1],
        _ => [6, 10, 1],
    }
}

fn desktop_key(write: bool) -> Result<RegKey, String> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    if write {
        hkcu.create_subkey("Control Panel\\Desktop").map(|(key, _)| key).map_err(|error| error.to_string())
    } else {
        hkcu.open_subkey("Control Panel\\Desktop").map_err(|error| error.to_string())
    }
}

fn read_drag() -> u32 {
    desktop_key(false)
        .ok()
        .and_then(|key| key.get_value::<String, _>("DragWidth").ok())
        .and_then(|text| text.parse().ok())
        .unwrap_or(4)
}

fn read_cursor_size() -> u32 {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    if let Ok(key) = hkcu.open_subkey("Software\\Microsoft\\Accessibility") {
        if let Ok(size) = key.get_value::<u32, _>("CursorSize") {
            return size.clamp(1, 15);
        }
    }
    if let Ok(key) = hkcu.open_subkey("Control Panel\\Cursors") {
        if let Ok(px) = key.get_value::<u32, _>("CursorBaseSize") {
            return ((px.saturating_sub(32)) / 16 + 1).clamp(1, 15);
        }
    }
    1
}

fn mouse_key() -> Result<RegKey, String> {
    RegKey::predef(HKEY_CURRENT_USER)
        .create_subkey("Control Panel\\Mouse")
        .map(|(key, _)| key)
        .map_err(|error| error.to_string())
}

fn put_sz(key: &RegKey, name: &str, value: &str) -> Result<(), String> {
    key.set_value(name, &value.to_string()).map_err(|error| error.to_string())
}

static APPLIED_CURSOR: AtomicU32 = AtomicU32::new(u32::MAX);

fn windows_trails(value: u32) -> u32 {
    match value {
        0 => 0,
        trail => trail.clamp(2, 7),
    }
}

pub fn apply(profile: &Profile) -> Result<(), String> {
    let mut errors = Vec::new();
    let speed = profile.speed.pointer_speed.clamp(1, 20);
    let curve = curve_values(&profile.speed.curve);
    let lines = if profile.speed.scroll_page { u32::MAX } else { profile.speed.scroll_lines.clamp(1, 100) };
    let double_click = profile.productivity.double_click_ms.clamp(100, 900);
    let drag = profile.productivity.drag_px.clamp(1, 32);
    let trails = windows_trails(profile.cursor.trails);
    let size = profile.cursor.size.clamp(1, MAX_CURSOR_SIZE);

    if let Err(error) = write_speed(speed) {
        errors.push(format!("Pointer speed: {error}"));
    }
    if let Err(error) = write_curve(curve) {
        errors.push(format!("Pointer curve: {error}"));
    }
    if let Err(error) = write_wheel(profile.speed.scroll_page, lines) {
        errors.push(format!("Scroll lines: {error}"));
    }
    if let Err(error) = write_double_click(double_click) {
        errors.push(format!("Double-click: {error}"));
    }
    if let Err(error) = write_drag(drag) {
        errors.push(format!("Drag: {error}"));
    }
    if let Err(error) = write_trails(trails) {
        errors.push(format!("Trails: {error}"));
    }
    if let Err(error) = write_snap(profile.cursor.snap_to_default) {
        errors.push(format!("Snap: {error}"));
    }
    let hide = usize::from(profile.cursor.hide_while_typing);
    if let Err(error) = spi_set(SPI_SETMOUSEVANISH, 0, Some(hide as *mut _)) {
        errors.push(format!("Hide while typing: {error}"));
    }
    let shadow = usize::from(profile.cursor.shadow);
    if let Err(error) = spi_set(SPI_SETCURSORSHADOW, 0, Some(shadow as *mut _)) {
        errors.push(format!("Shadow: {error}"));
    }
    match write_cursor_size(size).and_then(|()| crate::cursors::apply(profile)) {
        Ok(()) => APPLIED_CURSOR.store(size, Ordering::Release),
        Err(error) => errors.push(format!("Cursor: {error}")),
    }
    if let Err(error) = write_speed(speed).and_then(|()| write_curve(curve)) {
        errors.push(format!("Pointer speed: {error}"));
    }
    notify_shell();
    if errors.is_empty() { Ok(()) } else { Err(errors.join(" ")) }
}

fn write_speed(speed: u32) -> Result<(), String> {
    if let Ok(key) = mouse_key() {
        put_sz(&key, "MouseSensitivity", &speed.to_string())?;
    }
    spi_set(SPI_SETMOUSESPEED, 0, Some(speed as usize as *mut _))
}

fn write_curve(values: [i32; 3]) -> Result<(), String> {
    if let Ok(key) = mouse_key() {
        put_sz(&key, "MouseThreshold1", &values[0].to_string())?;
        put_sz(&key, "MouseThreshold2", &values[1].to_string())?;
        put_sz(&key, "MouseSpeed", &values[2].to_string())?;
    }
    let mut curve = values;
    spi_set(SPI_SETMOUSE, 0, Some(curve.as_mut_ptr() as *mut _))?;
    Ok(())
}

fn write_wheel(page: bool, lines: u32) -> Result<(), String> {
    if let Ok(key) = mouse_key() {
        let stored = if page { "-1".to_string() } else { lines.to_string() };
        put_sz(&key, "WheelScrollLines", &stored)?;
    }
    spi_set(SPI_SETWHEELSCROLLLINES, lines, None)
}

fn write_double_click(ms: u32) -> Result<(), String> {
    if let Ok(key) = mouse_key() {
        put_sz(&key, "DoubleClickSpeed", &ms.to_string())?;
    }
    spi_set(SPI_SETDOUBLECLICKTIME, ms, None)
}

fn write_drag(drag: u32) -> Result<(), String> {
    spi_set(SPI_SETDRAGWIDTH, drag, None)?;
    spi_set(SPI_SETDRAGHEIGHT, drag, None)?;
    let key = desktop_key(true)?;
    put_sz(&key, "DragWidth", &drag.to_string())?;
    put_sz(&key, "DragHeight", &drag.to_string())
}

fn write_trails(trails: u32) -> Result<(), String> {
    if let Ok(key) = mouse_key() {
        put_sz(&key, "MouseTrails", &trails.to_string())?;
    }
    spi_set(SPI_SETMOUSETRAILS, trails, None)
}

fn write_snap(enabled: bool) -> Result<(), String> {
    if let Ok(key) = mouse_key() {
        put_sz(&key, "SnapToDefaultButton", if enabled { "1" } else { "0" })?;
    }
    spi_set(SPI_SETSNAPTODEFBUTTON, u32::from(enabled), None)
}

fn write_cursor_size(size: u32) -> Result<(), String> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let (access, _) = hkcu
        .create_subkey("Software\\Microsoft\\Accessibility")
        .map_err(|error| error.to_string())?;
    access.set_value("CursorSize", &size).map_err(|error| error.to_string())?;
    let (cursors, _) = hkcu.create_subkey("Control Panel\\Cursors").map_err(|error| error.to_string())?;
    let pixels = cursor_pixels(size);
    cursors.set_value("CursorBaseSize", &pixels).map_err(|error| error.to_string())?;
    spi_set(SPI_SETCURSORS, 0, None)
}

fn store_autostart(enabled: bool) -> windows::core::Result<bool> {
    let task = StartupTask::GetAsync(&HSTRING::from("A1152MousePerformanceStartup"))?.get()?;
    let state = match (enabled, task.State()?) {
        (true, StartupTaskState::Disabled) => task.RequestEnableAsync()?.get()?,
        (false, StartupTaskState::Enabled) => {
            task.Disable()?;
            return Ok(true);
        }
        (_, state) => state,
    };
    Ok(enabled == matches!(state, StartupTaskState::Enabled | StartupTaskState::EnabledByPolicy))
}

pub fn set_autostart(enabled: bool) -> Result<(), String> {
    // Store installs change location on update. Register the packaged task, not a versioned exe path.
    let mut length = 0;
    if unsafe { GetCurrentPackageFullName(&mut length, None) } == ERROR_INSUFFICIENT_BUFFER {
        unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.map_err(|error| error.to_string())?;
        let result = store_autostart(enabled);
        unsafe { RoUninitialize() };
        return match result {
            Ok(true) => Ok(()),
            Ok(false) => Err("Windows controls this setting. Check Settings > Apps > Startup.".into()),
            Err(error) => Err(error.to_string()),
        };
    }
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let (key, _) = hkcu
        .create_subkey("Software\\Microsoft\\Windows\\CurrentVersion\\Run")
        .map_err(|error| error.to_string())?;
    if enabled {
        let exe = std::env::current_exe().map_err(|error| error.to_string())?;
        let quoted = format!("\"{}\"", exe.display());
        key.set_value("A1152Performance", &quoted).map_err(|error| error.to_string())
    } else {
        match key.delete_value("A1152Performance") {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error.to_string()),
        }
    }
}

pub fn devices() -> Vec<Device> {
    unsafe { enumerate_devices() }.unwrap_or_default()
}

unsafe fn enumerate_devices() -> Result<Vec<Device>, String> {
    let mut count = 0u32;
    let size = std::mem::size_of::<RAWINPUTDEVICELIST>() as u32;
    let _ = GetRawInputDeviceList(None, &mut count, size);
    if count == 0 {
        return Ok(Vec::new());
    }
    let mut list = vec![RAWINPUTDEVICELIST { hDevice: HANDLE::default(), dwType: RID_DEVICE_INFO_TYPE(0) }; count as usize];
    let wrote = GetRawInputDeviceList(Some(list.as_mut_ptr()), &mut count, size);
    if wrote == u32::MAX {
        return Ok(Vec::new());
    }
    let mut found = Vec::new();
    for item in list.into_iter().take(count as usize) {
        if item.dwType != RIM_TYPEMOUSE {
            continue;
        }
        let Some(path) = device_path(item.hDevice) else { continue };
        let id = vid_pid(&path);
        let name = friendly_name(&path).unwrap_or_else(|| id.clone());
        let a1152 = name.to_ascii_lowercase().contains("a1152") || path.to_ascii_lowercase().contains("a1152");
        found.push(Device { name, id, a1152, polling_hz: 0 });
        if found.len() == 8 {
            break;
        }
    }
    Ok(found)
}

unsafe fn device_path(device: HANDLE) -> Option<String> {
    let mut size = 0u32;
    let _ = GetRawInputDeviceInfoW(Some(device), RIDI_DEVICENAME, None, &mut size);
    if size == 0 {
        return None;
    }
    let mut buffer = vec![0u16; size as usize + 1];
    let status = GetRawInputDeviceInfoW(Some(device), RIDI_DEVICENAME, Some(buffer.as_mut_ptr() as *mut _), &mut size);
    if status == u32::MAX {
        return None;
    }
    Some(String::from_utf16_lossy(&buffer).trim_end_matches('\0').to_string())
}

fn friendly_name(raw: &str) -> Option<String> {
    let instance = raw_to_enum(raw)?;
    let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
    let key = hklm.open_subkey(format!(r"SYSTEM\CurrentControlSet\Enum\{instance}")).ok()?;
    let desc: String = key.get_value("DeviceDesc").ok()?;
    let clean = clean_desc(&desc);
    if clean.is_empty() { None } else { Some(clean) }
}

fn raw_to_enum(raw: &str) -> Option<String> {
    let rest = raw.strip_prefix(r"\\?\" )?;
    let rest = rest.split("#{").next().unwrap_or(rest);
    if rest.is_empty() { None } else { Some(rest.replace('#', r"\")) }
}

fn clean_desc(desc: &str) -> String {
    let text = desc.rsplit(';').next().unwrap_or(desc).trim();
    if text.is_empty() || text.starts_with('@') { String::new() } else { text.to_string() }
}

fn vid_pid(raw: &str) -> String {
    let upper = raw.to_ascii_uppercase();
    let vid = upper.split("VID_").nth(1).and_then(|text| text.get(..4)).unwrap_or("????");
    let pid = upper.split("PID_").nth(1).and_then(|text| text.get(..4)).unwrap_or("????");
    format!("VID_{vid} PID_{pid}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_raw_input_path_to_an_enum_key() {
        let raw = r"\\?\HID#VID_046D&PID_C539&MI_01#7&1234&0&0000#{378de44c-56ef-11d1-bc8c-00a0c91405dd}";
        assert_eq!(
            raw_to_enum(raw).as_deref(),
            Some(r"HID\VID_046D&PID_C539&MI_01\7&1234&0&0000")
        );
    }

    #[test]
    fn reads_the_live_pointer_without_changing_it() {
        let system = read().expect("pointer settings");
        assert!((1..=20).contains(&system.pointer_speed));
        assert!((100..=900).contains(&system.double_click_ms));
    }
}
