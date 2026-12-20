#[cfg(windows)]
#[path = "cursors_windows.rs"]
mod imp;

#[cfg(target_os = "macos")]
#[path = "cursors_macos.rs"]
mod imp;

pub use imp::*;
