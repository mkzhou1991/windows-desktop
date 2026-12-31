//! Read the Windows "app mode" (light/dark) preference from the registry.

use std::ptr::null_mut;

use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, REG_DWORD,
};

use crate::mod_utils::wide;

const PERSONALIZE_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize";
const APPS_USE_LIGHT_THEME: &str = "AppsUseLightTheme";

/// Returns `true` when Windows is configured to use dark mode for apps.
pub fn is_system_dark() -> bool {
    match read_dword(PERSONALIZE_KEY, APPS_USE_LIGHT_THEME) {
        Some(value) => value == 0,
        None => false,
    }
}

fn read_dword(subkey: &str, value_name: &str) -> Option<u32> {
    let subkey_w = wide(subkey);
    let value_w = wide(value_name);
    unsafe {
        let mut hkey: HKEY = null_mut();
        let status = RegOpenKeyExW(HKEY_CURRENT_USER, subkey_w.as_ptr(), 0, KEY_READ, &mut hkey);
        if status != 0 || hkey.is_null() {
            return None;
        }
        let mut data: u32 = 0;
        let mut data_size: u32 = std::mem::size_of::<u32>() as u32;
        let mut value_type: u32 = 0;
        let status = RegQueryValueExW(
            hkey,
            value_w.as_ptr(),
            null_mut(),
            &mut value_type,
            &mut data as *mut u32 as *mut u8,
            &mut data_size,
        );
        RegCloseKey(hkey);
        if status == 0 && value_type == REG_DWORD && data_size == 4 {
            Some(data)
        } else {
            None
        }
    }
}
