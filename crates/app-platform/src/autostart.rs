//! Per-user autostart via `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`.
//! Uses the current user's registry hive only, so no administrator rights are
//! required.

use std::ptr::null_mut;

use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY,
    HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE, REG_SZ,
};

use crate::mod_utils::wide;

const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const VALUE_NAME: &str = "WindowsDesktop";

/// Whether the app is registered to start with Windows.
pub fn is_enabled() -> bool {
    let key_w = wide(RUN_KEY);
    let value_w = wide(VALUE_NAME);
    unsafe {
        let mut hkey: HKEY = null_mut();
        if RegOpenKeyExW(HKEY_CURRENT_USER, key_w.as_ptr(), 0, KEY_READ, &mut hkey) != 0
            || hkey.is_null()
        {
            return false;
        }
        let mut data_type: u32 = 0;
        let mut size: u32 = 0;
        // First query the required size, then read the string bytes.
        let status = RegQueryValueExW(
            hkey,
            value_w.as_ptr(),
            null_mut(),
            &mut data_type,
            null_mut(),
            &mut size,
        );
        let exists = status == 0 && data_type == REG_SZ && size > 0;
        RegCloseKey(hkey);
        exists
    }
}

/// Enable or disable autostart for the current executable.
pub fn set_enabled(enabled: bool) -> Result<(), String> {
    let key_w = wide(RUN_KEY);
    let value_w = wide(VALUE_NAME);
    unsafe {
        let mut hkey: HKEY = null_mut();
        let status = RegOpenKeyExW(
            HKEY_CURRENT_USER,
            key_w.as_ptr(),
            0,
            KEY_SET_VALUE,
            &mut hkey,
        );
        if status != 0 || hkey.is_null() {
            return Err(format!("无法打开开机启动注册表项（错误码 {status}）"));
        }
        let result = if enabled {
            let exe = std::env::current_exe().map_err(|e| format!("无法获取程序路径：{e}"))?;
            let command = format!("\"{}\"", exe.display());
            let utf16: Vec<u16> = command.encode_utf16().chain(std::iter::once(0)).collect();
            let bytes = utf16.len() * std::mem::size_of::<u16>();
            let status = RegSetValueExW(
                hkey,
                value_w.as_ptr(),
                0,
                REG_SZ,
                utf16.as_ptr() as *const u8,
                bytes as u32,
            );
            if status == 0 {
                Ok(())
            } else {
                Err(format!("写入开机启动配置失败（错误码 {status}）"))
            }
        } else {
            let status = RegDeleteValueW(hkey, value_w.as_ptr());
            if status == 0 || status == 2 {
                // 0 = success, 2 = ERROR_FILE_NOT_FOUND (already disabled)
                Ok(())
            } else {
                Err(format!("移除开机启动配置失败（错误码 {status}）"))
            }
        };
        RegCloseKey(hkey);
        result
    }
}
