//! System toast notifications (Windows 10/11) with a quiet failure path.

use tauri_winrt_notification::{Duration, Toast};

/// Show a system toast notification. Failures are returned as strings so the
/// caller can log them and fall back to an in-app notification.
pub fn notify(title: &str, body: &str) -> Result<(), String> {
    Toast::new(Toast::POWERSHELL_APP_ID)
        .title(title)
        .text1(body)
        .duration(Duration::Short)
        .show()
        .map_err(|err| err.to_string())
}
