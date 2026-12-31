//! Single-instance guard based on a named kernel mutex, plus a broadcast
//! message used to wake the already-running window.

use std::ptr::null_mut;
use std::sync::OnceLock;

use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE};
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    PostMessageW, RegisterWindowMessageW, HWND_BROADCAST,
};

use crate::mod_utils::wide;

const MUTEX_NAME: &str = "Local\\windows-desktop-single-instance-v1";
const ACTIVATE_MESSAGE_NAME: &str = "WindowsDesktopActivateWindow";

/// Owns the single-instance mutex; releasing it lets a future instance start.
pub struct InstanceGuard {
    handle: HANDLE,
    already_running: bool,
}

// The raw HANDLE is only ever closed from the thread that owns the guard.
unsafe impl Send for InstanceGuard {}

impl InstanceGuard {
    /// Try to become the primary instance.
    pub fn acquire() -> Self {
        let name_w = wide(MUTEX_NAME);
        unsafe {
            let handle = CreateMutexW(null_mut(), 0, name_w.as_ptr());
            let last_error = GetLastError();
            Self {
                handle,
                already_running: last_error == ERROR_ALREADY_EXISTS,
            }
        }
    }

    pub fn already_running(&self) -> bool {
        self.already_running
    }

    /// Ask the already-running instance to bring its window to the front.
    pub fn notify_existing(&self) {
        unsafe {
            PostMessageW(HWND_BROADCAST, activation_message(), 0, 0);
        }
    }
}

impl Drop for InstanceGuard {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            unsafe {
                CloseHandle(self.handle);
            }
        }
    }
}

/// The registered window message used to activate the primary window.
pub fn activation_message() -> u32 {
    static MESSAGE: OnceLock<u32> = OnceLock::new();
    *MESSAGE.get_or_init(|| {
        let name_w = wide(ACTIVATE_MESSAGE_NAME);
        unsafe { RegisterWindowMessageW(name_w.as_ptr()) }
    })
}
