//! Process and physical memory statistics shown on the overview page.

use std::mem::size_of;

use windows_sys::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

#[derive(Debug, Clone, Copy, Default)]
pub struct SystemStats {
    pub process_working_set_bytes: u64,
    pub total_phys_bytes: u64,
    pub avail_phys_bytes: u64,
    pub memory_load_percent: u32,
    pub cpu_threads: usize,
}

pub fn stats() -> SystemStats {
    let mut stats = SystemStats {
        cpu_threads: std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1),
        ..SystemStats::default()
    };

    unsafe {
        let mut counters: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
        counters.cb = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        if GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, counters.cb) != 0 {
            stats.process_working_set_bytes = counters.WorkingSetSize as u64;
        }

        let mut mem: MEMORYSTATUSEX = std::mem::zeroed();
        mem.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
        if GlobalMemoryStatusEx(&mut mem) != 0 {
            stats.total_phys_bytes = mem.ullTotalPhys;
            stats.avail_phys_bytes = mem.ullAvailPhys;
            stats.memory_load_percent = mem.dwMemoryLoad;
        }
    }
    stats
}

/// Format a byte count using binary units (KiB, MiB, GiB).
pub fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn byte_formatting() {
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(1536), "1.5 KB");
        assert_eq!(format_bytes(1024 * 1024 * 1024), "1.0 GB");
    }

    #[test]
    fn stats_reports_physical_memory() {
        let s = stats();
        assert!(s.total_phys_bytes > 0);
        assert!(s.cpu_threads >= 1);
    }
}
