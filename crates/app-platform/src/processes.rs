//! Snapshot of running process executable names, used for Dock running
//! indicators.

use std::mem::size_of;

use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};

/// Return the lower-cased executable names of all running processes
/// (for example `explorer.exe`, `msedge.exe`).
pub fn snapshot_process_names() -> Vec<String> {
    let mut names = Vec::new();
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE || snapshot.is_null() {
            return names;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        if Process32FirstW(snapshot, &mut entry) != 0 {
            loop {
                let end = entry
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.szExeFile.len());
                let name = String::from_utf16_lossy(&entry.szExeFile[..end]).to_lowercase();
                if !name.is_empty() {
                    names.push(name);
                }
                if Process32NextW(snapshot, &mut entry) == 0 {
                    break;
                }
            }
        }
        CloseHandle(snapshot);
    }
    names
}

/// Whether any of the given executable names (case-insensitive) is running.
pub fn any_running(targets: &[&str]) -> bool {
    let names = snapshot_process_names();
    targets.iter().any(|target| {
        let target = target.to_lowercase();
        names.iter().any(|name| name == &target)
    })
}

/// Convenience detectors for Dock indicators.
pub fn explorer_running() -> bool {
    any_running(&["explorer.exe"])
}

pub fn browser_running() -> bool {
    any_running(&[
        "msedge.exe",
        "chrome.exe",
        "firefox.exe",
        "brave.exe",
        "opera.exe",
    ])
}

pub fn terminal_running() -> bool {
    any_running(&[
        "windowsterminal.exe",
        "wt.exe",
        "powershell.exe",
        "pwsh.exe",
    ])
}
