//! Window integration for the frameless macOS-style window:
//! - locate the HWND created by Slint/winit
//! - apply DWM rounded corners / dark mode / best-effort backdrop material
//! - subclass the window procedure for caption dragging and resize borders

// `HWND` is an opaque OS handle, not a dereferenceable Rust pointer. All Win32
// calls are kept inside `unsafe` blocks at the FFI boundary.
#![allow(clippy::not_unsafe_ptr_arg_deref)]

use std::ffi::c_void;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::{Mutex, OnceLock};

use windows_sys::core::BOOL;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
use windows_sys::Win32::Graphics::Gdi::ScreenToClient;
use windows_sys::Win32::System::Threading::GetCurrentProcessId;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallWindowProcW, DefWindowProcW, EnumWindows, GetClientRect, GetWindow, GetWindowLongPtrW,
    GetWindowThreadProcessId, IsIconic, IsWindowVisible, IsZoomed, PostMessageW,
    SetForegroundWindow, SetWindowLongPtrW, ShowWindow, GWLP_WNDPROC, GW_OWNER, HTBOTTOM,
    HTBOTTOMLEFT, HTBOTTOMRIGHT, HTCAPTION, HTCLIENT, HTLEFT, HTRIGHT, HTTOP, HTTOPLEFT,
    HTTOPRIGHT, SW_RESTORE, SW_SHOW, WM_NCHITTEST, WNDPROC,
};

use crate::single_instance::activation_message;

// DWM window attributes not all constants are re-exported by windows-sys.
const DWMWA_USE_IMMERSIVE_DARK_MODE: u32 = 20;
const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
const DWMWA_BORDER_COLOR: u32 = 34;
const DWMWA_SYSTEMBACKDROP_TYPE: u32 = 38;

const DWMWCP_ROUND: u32 = 2;
const DWMSBT_MAINWINDOW: u32 = 2; // Mica
const DWMWA_COLOR_NONE: u32 = 0xFFFF_FFFE;

/// Hit-test geometry in logical pixels (96 DPI), matching `ui/app.slint`.
#[derive(Debug, Clone, Copy)]
pub struct HitTestConfig {
    pub titlebar_height: f32,
    pub traffic_lights_width: f32,
    pub resize_border: f32,
}

impl Default for HitTestConfig {
    fn default() -> Self {
        Self {
            titlebar_height: 44.0,
            traffic_lights_width: 92.0,
            resize_border: 6.0,
        }
    }
}

static HIT_TEST_CONFIG: OnceLock<Mutex<HitTestConfig>> = OnceLock::new();
static PREVIOUS_WNDPROC: AtomicIsize = AtomicIsize::new(0);
static FOUND_WINDOW: AtomicIsize = AtomicIsize::new(0);

/// Find the first top-level, visible window owned by this process.
pub fn find_current_process_window() -> Option<HWND> {
    FOUND_WINDOW.store(0, Ordering::SeqCst);
    unsafe {
        EnumWindows(Some(enum_windows_proc), 0);
    }
    let raw = FOUND_WINDOW.load(Ordering::SeqCst);
    if raw == 0 {
        None
    } else {
        Some(raw as HWND)
    }
}

unsafe extern "system" fn enum_windows_proc(hwnd: HWND, _lparam: LPARAM) -> BOOL {
    let mut pid: u32 = 0;
    GetWindowThreadProcessId(hwnd, &mut pid);
    if pid != GetCurrentProcessId() {
        return 1;
    }
    if IsWindowVisible(hwnd) == 0 {
        return 1;
    }
    // Skip owned/tool windows; the Slint main window is unowned.
    if !GetWindow(hwnd, GW_OWNER).is_null() {
        return 1;
    }
    FOUND_WINDOW.store(hwnd as isize, Ordering::SeqCst);
    0
}

/// Apply DWM effects. Every call is best-effort: unsupported attributes on
/// older Windows versions simply return an error code that we ignore.
pub fn apply_effects(hwnd: HWND, dark: bool, enable_backdrop: bool) {
    unsafe {
        let dark_value: i32 = if dark { 1 } else { 0 };
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &dark_value as *const i32 as *const c_void,
            std::mem::size_of::<i32>() as u32,
        );

        let corner: u32 = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &corner as *const u32 as *const c_void,
            std::mem::size_of::<u32>() as u32,
        );

        let border: u32 = DWMWA_COLOR_NONE;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR,
            &border as *const u32 as *const c_void,
            std::mem::size_of::<u32>() as u32,
        );

        let backdrop: u32 = if enable_backdrop {
            DWMSBT_MAINWINDOW
        } else {
            1 // DWMSBT_NONE
        };
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE,
            &backdrop as *const u32 as *const c_void,
            std::mem::size_of::<u32>() as u32,
        );
    }
}

/// Update just the dark-mode caption/border hint (e.g. on theme switches).
pub fn set_dark_mode(hwnd: HWND, dark: bool) {
    unsafe {
        let dark_value: i32 = if dark { 1 } else { 0 };
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &dark_value as *const i32 as *const c_void,
            std::mem::size_of::<i32>() as u32,
        );
    }
}

/// Install the hit-test/caption subclass on the Slint window.
pub fn install_hit_test(hwnd: HWND, config: HitTestConfig) {
    let cell = HIT_TEST_CONFIG.get_or_init(|| Mutex::new(config));
    if let Ok(mut guard) = cell.lock() {
        *guard = config;
    }
    unsafe {
        let previous = GetWindowLongPtrW(hwnd, GWLP_WNDPROC);
        if previous != 0 {
            PREVIOUS_WNDPROC.store(previous, Ordering::SeqCst);
            let new_proc = subclass_wndproc as *const () as isize;
            SetWindowLongPtrW(hwnd, GWLP_WNDPROC, new_proc);
        }
    }
}

/// Bring the primary window back to the foreground (tray click / second
/// instance activation).
pub fn bring_to_front(hwnd: HWND) {
    unsafe {
        if IsIconic(hwnd) != 0 {
            ShowWindow(hwnd, SW_RESTORE);
        } else {
            ShowWindow(hwnd, SW_SHOW);
        }
        SetForegroundWindow(hwnd);
    }
}

/// Ask the window to come back via the registered activation message. Used
/// from tray callbacks that may run on the UI thread.
pub fn request_activate(hwnd: HWND) {
    unsafe {
        PostMessageW(hwnd, activation_message(), 0, 0);
    }
}

unsafe extern "system" fn subclass_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCHITTEST {
        if let Some(hit) = compute_hit_test(hwnd, lparam) {
            return hit as LRESULT;
        }
    }

    let activate_msg = activation_message();
    if activate_msg != 0 && msg == activate_msg {
        bring_to_front(hwnd);
        return 0;
    }

    let previous = PREVIOUS_WNDPROC.load(Ordering::SeqCst);
    if previous != 0 {
        // SAFETY: `previous` is the WNDPROC pointer returned by GetWindowLongPtrW.
        let previous_proc: WNDPROC = std::mem::transmute(previous);
        return CallWindowProcW(previous_proc, hwnd, msg, wparam, lparam);
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

unsafe fn compute_hit_test(hwnd: HWND, lparam: LPARAM) -> Option<u32> {
    let config = HIT_TEST_CONFIG
        .get()
        .and_then(|cell| cell.lock().ok().map(|g| *g))
        .unwrap_or_default();

    // Screen coordinates encoded in lparam's low/high words.
    let screen_x = (lparam & 0xFFFF) as i16 as i32;
    let screen_y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
    let mut pt = POINT {
        x: screen_x,
        y: screen_y,
    };
    if ScreenToClient(hwnd, &mut pt) == 0 {
        return None;
    }
    let mut rect = RECT::default();
    if GetClientRect(hwnd, &mut rect) == 0 {
        return None;
    }
    let width = rect.right - rect.left;
    let height = rect.bottom - rect.top;

    let dpi = GetDpiForWindow(hwnd);
    let scale = if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 };

    let maximized = IsZoomed(hwnd) != 0;
    if !maximized {
        let border = (config.resize_border * scale).round() as i32;
        let left = pt.x < border;
        let right = pt.x >= width - border;
        let top = pt.y < border;
        let bottom = pt.y >= height - border;
        let hit = match (left, right, top, bottom) {
            (true, _, true, _) => Some(HTTOPLEFT),
            (_, true, true, _) => Some(HTTOPRIGHT),
            (true, _, _, true) => Some(HTBOTTOMLEFT),
            (_, true, _, true) => Some(HTBOTTOMRIGHT),
            (true, _, _, _) => Some(HTLEFT),
            (_, true, _, _) => Some(HTRIGHT),
            (_, _, true, _) => Some(HTTOP),
            (_, _, _, true) => Some(HTBOTTOM),
            _ => None,
        };
        if hit.is_some() {
            return hit;
        }
    }

    // Titlebar area: caption drag, except the traffic-light buttons on the left.
    let titlebar_h = (config.titlebar_height * scale).round() as i32;
    let lights_w = (config.traffic_lights_width * scale).round() as i32;
    if pt.y >= 0 && pt.y < titlebar_h && pt.x >= lights_w {
        return Some(HTCAPTION);
    }

    // Let Slint/winit handle the rest (including client-area controls).
    let _ = HTCLIENT;
    None
}
