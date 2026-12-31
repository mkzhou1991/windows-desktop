//! Launching external programs and shell locations through `ShellExecuteW`.

use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

use crate::mod_utils::wide;

fn shell_execute(target: &str, args: Option<&str>) -> Result<(), String> {
    let op_w = wide("open");
    let file_w = wide(target);
    let args_w = args.map(wide);
    let args_ptr = args_w
        .as_ref()
        .map_or(std::ptr::null(), |buffer| buffer.as_ptr());
    unsafe {
        let result = ShellExecuteW(
            std::ptr::null_mut(),
            op_w.as_ptr(),
            file_w.as_ptr(),
            args_ptr,
            std::ptr::null(),
            SW_SHOWNORMAL,
        );
        let code = result as isize;
        if code > 32 {
            Ok(())
        } else {
            Err(format!("ShellExecuteW 失败（代码 {code}）：{target}"))
        }
    }
}

/// Open a file, `.lnk` shortcut, folder, URL or registered URI scheme with the
/// Windows shell. Returns an error when `ShellExecuteW` reports a failure
/// (return value <= 32).
pub fn shell_open(target: &str) -> Result<(), String> {
    shell_execute(target, None)
}

/// Open a `.lnk` shortcut from the Launchpad.
pub fn open_shortcut(path: &str) -> Result<(), String> {
    shell_open(path)
}

/// Open a File Explorer window ("Finder" in the Dock).
pub fn open_explorer() -> Result<(), String> {
    shell_open("explorer.exe")
}

/// Open the Windows Recycle Bin.
pub fn open_recycle_bin() -> Result<(), String> {
    shell_execute("explorer.exe", Some("shell:RecycleBinFolder"))
}

/// Open a new browser window/tab with the system default browser.
pub fn open_browser() -> Result<(), String> {
    shell_open("https://www.bing.com")
}

/// Open Windows Terminal, falling back to Windows PowerShell.
pub fn open_terminal() -> Result<(), String> {
    match shell_open("wt.exe") {
        Ok(()) => Ok(()),
        Err(_) => shell_open("powershell.exe"),
    }
}

/// Open the Windows "This PC" view.
pub fn open_this_pc() -> Result<(), String> {
    shell_execute("explorer.exe", Some("shell:MyComputerFolder"))
}

/// Open the Windows Settings app at a specific page.
pub fn open_windows_settings(page: &str) -> Result<(), String> {
    shell_open(&format!("ms-settings:{page}"))
}

/// Open a URL in the default browser.
pub fn open_url(url: &str) -> Result<(), String> {
    shell_open(url)
}
