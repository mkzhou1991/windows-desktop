//! Windows platform integration for the macOS-style desktop shell:
//! window control, AppBar work-area reservation, taskbar hiding, Shell
//! launching, Start Menu scanning, icon extraction, process detection,
//! single instance and autostart.

#[cfg(windows)]
pub use windows_sys::Win32::Foundation::HWND;

#[cfg(windows)]
pub mod appbar;
#[cfg(windows)]
pub mod autostart;
#[cfg(windows)]
pub mod clock;
#[cfg(windows)]
pub mod icons;
#[cfg(windows)]
pub mod launch;
#[cfg(windows)]
mod mod_utils;
#[cfg(windows)]
pub mod processes;
#[cfg(windows)]
pub mod single_instance;
#[cfg(windows)]
pub mod start_menu;
#[cfg(windows)]
pub mod system;
#[cfg(windows)]
pub mod taskbar;
#[cfg(windows)]
pub mod veil;
#[cfg(windows)]
pub mod window;
