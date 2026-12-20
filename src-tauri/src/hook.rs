#[cfg(windows)]
#[path = "hook_windows.rs"]
mod imp;

#[cfg(target_os = "macos")]
#[path = "hook_macos.rs"]
mod imp;

pub use imp::*;
