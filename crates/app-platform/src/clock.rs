//! Formatted local time for the menu bar clock.

use windows_sys::Win32::Foundation::SYSTEMTIME;
use windows_sys::Win32::System::SystemInformation::GetLocalTime;

/// Returns `(time_text, date_text)` such as `("14:32", "12月31日 周四")`.
pub fn local_clock() -> (String, String) {
    unsafe {
        let mut st: SYSTEMTIME = std::mem::zeroed();
        GetLocalTime(&mut st);
        let weekday = match st.wDayOfWeek {
            0 => "周日",
            1 => "周一",
            2 => "周二",
            3 => "周三",
            4 => "周四",
            5 => "周五",
            _ => "周六",
        };
        let time = format!("{:02}:{:02}", st.wHour, st.wMinute);
        let date = format!("{}月{}日 {weekday}", st.wMonth, st.wDay);
        (time, date)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_strings_are_non_empty_and_well_formed() {
        let (time, date) = local_clock();
        assert_eq!(time.len(), 5);
        assert!(time.contains(':'));
        assert!(date.contains('月'));
        assert!(date.contains("周"));
    }
}
