//! Hide / restore the native Windows taskbar while the shell is running.

use windows_sys::Win32::UI::WindowsAndMessaging::{
    FindWindowW, IsWindowVisible, ShowWindow, SW_HIDE, SW_SHOW, SW_SHOWNOACTIVATE,
};

use crate::mod_utils::wide;

/// Handle of the primary Windows taskbar (`Shell_TrayWnd`).
pub fn taskbar_hwnd() -> Option<windows_sys::Win32::Foundation::HWND> {
    let class_w = wide("Shell_TrayWnd");
    unsafe {
        let hwnd = FindWindowW(class_w.as_ptr(), std::ptr::null());
        if hwnd.is_null() {
            None
        } else {
            Some(hwnd)
        }
    }
}

/// Show or hide the primary Windows taskbar. Returns whether a taskbar window
/// was found and the requested visibility was applied.
pub fn set_taskbar_visible(visible: bool) -> bool {
    let Some(hwnd) = taskbar_hwnd() else {
        return false;
    };
    unsafe {
        let cmd = if visible { SW_SHOWNOACTIVATE } else { SW_HIDE };
        ShowWindow(hwnd, cmd);
        // SW_SHOW is used as a fallback to make sure the taskbar is visible
        // again even if it was hidden by an external tool.
        if visible {
            ShowWindow(hwnd, SW_SHOW);
        }
    }
    true
}

/// Whether the primary Windows taskbar is currently visible.
pub fn is_taskbar_visible() -> bool {
    match taskbar_hwnd() {
        Some(hwnd) => unsafe { IsWindowVisible(hwnd) != 0 },
        None => false,
    }
}
