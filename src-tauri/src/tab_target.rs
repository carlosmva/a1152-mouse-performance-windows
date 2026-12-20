#[cfg(windows)]
#[path = "tab_target_windows.rs"]
mod imp;

#[cfg(target_os = "macos")]
#[path = "tab_target_macos.rs"]
mod imp;

pub use imp::*;
