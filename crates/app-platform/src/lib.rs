//! Windows platform integration (DWM, hit testing, single instance, autostart,
//! notifications). The system tray itself is provided by Slint's native
//! `SystemTrayIcon` element so that it shares the UI event loop.

#[cfg(windows)]
pub mod autostart;
#[cfg(windows)]
mod mod_utils;
#[cfg(windows)]
pub mod notification;
#[cfg(windows)]
pub mod single_instance;
#[cfg(windows)]
pub mod system;
#[cfg(windows)]
pub mod theme;
#[cfg(windows)]
pub mod window;
