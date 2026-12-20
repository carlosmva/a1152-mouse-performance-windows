#[cfg(windows)]
#[path = "windows_mouse.rs"]
mod imp;

#[cfg(target_os = "macos")]
#[path = "macos_mouse.rs"]
mod imp;

#[cfg(not(any(windows, target_os = "macos")))]
compile_error!("A1152 Mouse Performance builds on Windows and macOS.");

pub use imp::*;
