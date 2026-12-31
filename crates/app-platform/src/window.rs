//! Window helpers for the multi-window Slint desktop shell.
//!
//! Every Slint window has a unique title (`WD MenuBar`, `WD Dock`, ...).
//! After `show()` we locate its HWND by title and apply Win32-only behaviour:
//! tool-window style (no taskbar button), topmost/bottom placement, chroma-key
//! transparency, DWM rounded corners, caption dragging and single-instance
//! activation forwarding.

#![allow(clippy::not_unsafe_ptr_arg_deref)]

use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

use windows_sys::Win32::Foundation::{CloseHandle, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
use windows_sys::Win32::Graphics::Gdi::ScreenToClient;
use windows_sys::Win32::System::Threading::{
    AttachThreadInput, GetCurrentProcessId, GetCurrentThreadId, OpenProcess,
    QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows_sys::Win32::UI::HiDpi::GetDpiForSystem;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, CallWindowProcW, DefWindowProcW, FindWindowW, GetClientRect,
    GetForegroundWindow, GetSystemMetrics, GetWindowLongPtrW, GetWindowTextW,
    GetWindowThreadProcessId, IsZoomed, SetForegroundWindow, SetLayeredWindowAttributes,
    SetWindowLongPtrW, SetWindowPos, ShowWindow, SystemParametersInfoW, GWLP_WNDPROC, GWL_EXSTYLE,
    HTCAPTION, HWND_BOTTOM, HWND_NOTOPMOST, HWND_TOPMOST, LWA_COLORKEY, SM_CXSCREEN, SM_CYSCREEN,
    SPI_GETWORKAREA, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SW_MAXIMIZE,
    SW_MINIMIZE, SW_RESTORE, WM_NCHITTEST, WNDPROC, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW,
};

use crate::mod_utils::wide;
use crate::single_instance::activation_message;

const DWMWA_USE_IMMERSIVE_DARK_MODE: u32 = 20;
const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
const DWMWA_BORDER_COLOR: u32 = 34;
const DWMWCP_ROUND: u32 = 2;
const DWMWA_COLOR_NONE: u32 = 0xFFFF_FFFE;

/// Chroma-key color painted transparent by `SetLayeredWindowAttributes`.
/// COLORREF layout is `0x00BBGGRR`; `#FF00FE` becomes `0x00FE00FF`.
pub const CHROMA_KEY_COLORREF: u32 = 0x00FE_00FF;

#[derive(Clone, Copy)]
struct HookInfo {
    previous: isize,
    /// Height (physical pixels) of the draggable caption area; 0 disables.
    drag_height: i32,
    /// Left margin (physical pixels) reserved for interactive traffic lights.
    drag_exclude_left: i32,
}

static HOOKS: OnceLock<Mutex<HashMap<isize, HookInfo>>> = OnceLock::new();
static ACTIVATION_PENDING: AtomicBool = AtomicBool::new(false);

fn hooks() -> &'static Mutex<HashMap<isize, HookInfo>> {
    HOOKS.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Find a top-level window by its exact title (Slint window titles are unique
/// per shell component, e.g. `WD Dock`).
pub fn find_window_by_title(title: &str) -> Option<HWND> {
    let title_w = wide(title);
    unsafe {
        let hwnd = FindWindowW(std::ptr::null(), title_w.as_ptr());
        if hwnd.is_null() {
            None
        } else {
            Some(hwnd)
        }
    }
}

/// Retry locating a window for up to `attempts` × 25 ms after `show()`
/// (winit creates the native window asynchronously on its event loop).
pub fn wait_for_window(title: &str, attempts: u32) -> Option<HWND> {
    for _ in 0..attempts.max(1) {
        if let Some(hwnd) = find_window_by_title(title) {
            return Some(hwnd);
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    None
}

/// Opt the process into Per-Monitor V2 DPI awareness. Must be called before
/// any window (or DPI-dependent query) is created. Failing because awareness
/// was already set is harmless.
pub fn enable_dpi_awareness() {
    unsafe {
        windows_sys::Win32::UI::HiDpi::SetProcessDpiAwarenessContext(
            windows_sys::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
        );
    }
}

/// Primary monitor bounds `(x, y, width, height)` in physical pixels.
pub fn screen_rect() -> (i32, i32, i32, i32) {
    unsafe {
        let w = GetSystemMetrics(SM_CXSCREEN);
        let h = GetSystemMetrics(SM_CYSCREEN);
        (0, 0, w, h)
    }
}

/// Primary monitor work area `(left, top, right, bottom)` in physical pixels.
pub fn work_area() -> (i32, i32, i32, i32) {
    unsafe {
        let mut rect = RECT::default();
        if SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut rect as *mut RECT as *mut c_void, 0) != 0
        {
            (rect.left, rect.top, rect.right, rect.bottom)
        } else {
            let (_, _, w, h) = screen_rect();
            (0, 0, w, h)
        }
    }
}

/// System DPI scale (1.0 at 96 DPI, 2.0 at 200%).
pub fn dpi_scale() -> f32 {
    unsafe {
        let dpi = GetDpiForSystem();
        if dpi == 0 {
            1.0
        } else {
            dpi as f32 / 96.0
        }
    }
}

/// Convert a logical pixel value (96 DPI) to physical pixels.
pub fn to_physical(logical: f32) -> i32 {
    (logical * dpi_scale()).round() as i32
}

/// Move and resize a window without activating it or changing its Z-order.
pub fn place_window(hwnd: HWND, x: i32, y: i32, width: i32, height: i32) -> bool {
    unsafe {
        SetWindowPos(
            hwnd,
            std::ptr::null_mut(),
            x,
            y,
            width,
            height,
            SWP_NOACTIVATE | SWP_NOZORDER,
        ) != 0
    }
}

/// Move a window without resizing or activating it.
pub fn move_window(hwnd: HWND, x: i32, y: i32) -> bool {
    unsafe {
        SetWindowPos(
            hwnd,
            std::ptr::null_mut(),
            x,
            y,
            0,
            0,
            SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOSIZE,
        ) != 0
    }
}

/// Center a window of the given physical size in the primary work area.
pub fn center_on_screen(hwnd: HWND, width: i32, height: i32) {
    let (left, top, right, bottom) = work_area();
    let x = left + ((right - left - width) / 2).max(0);
    let y = top + ((bottom - top - height) / 2).max(0);
    place_window(hwnd, x, y, width, height);
}

/// Set or clear the topmost flag.
pub fn set_topmost(hwnd: HWND, topmost: bool) {
    unsafe {
        let insert_after = if topmost {
            HWND_TOPMOST
        } else {
            HWND_NOTOPMOST
        };
        let _ = SetWindowPos(
            hwnd,
            insert_after,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
}

/// Push a window to the bottom of the Z-order without activating it.
pub fn send_to_bottom(hwnd: HWND) {
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            HWND_BOTTOM,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
}

/// Hide the window from the Windows taskbar and Alt+Tab switcher.
pub fn make_tool_window(hwnd: HWND) {
    unsafe {
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        let ex = ex | WS_EX_TOOLWINDOW;
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex as isize);
    }
}

/// Prevent a window from taking foreground focus when clicked.
pub fn set_no_activate(hwnd: HWND) {
    unsafe {
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        let ex = ex | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex as isize);
    }
}

/// Enable chroma-key transparency: pixels of `CHROMA_KEY_COLORREF` become
/// fully transparent and click-through.
pub fn enable_color_key(hwnd: HWND) -> bool {
    unsafe {
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        let ex = ex | WS_EX_TOOLWINDOW | WS_EX_LAYERED;
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex as isize);
        SetLayeredWindowAttributes(hwnd, CHROMA_KEY_COLORREF, 0, LWA_COLORKEY) != 0
    }
}

/// Dark-mode title hint + rounded corners + borderless DWM frame for the
/// settings window.
pub fn apply_dark_rounded(hwnd: HWND) {
    unsafe {
        let dark: i32 = 1;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &dark as *const i32 as *const c_void,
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
    }
}

/// Bring a window to the foreground using the AttachThreadInput technique
/// (required because Windows blocks background processes from stealing focus).
pub fn bring_to_front(hwnd: HWND) {
    unsafe {
        let foreground = GetForegroundWindow();
        let foreground_thread = if foreground.is_null() {
            0
        } else {
            GetWindowThreadProcessId(foreground, std::ptr::null_mut())
        };
        let current_thread = GetCurrentThreadId();
        let attached = foreground_thread != 0
            && foreground_thread != current_thread
            && AttachThreadInput(current_thread, foreground_thread, 1) != 0;
        BringWindowToTop(hwnd);
        SetForegroundWindow(hwnd);
        if attached {
            AttachThreadInput(current_thread, foreground_thread, 0);
        }
    }
}

/// Install the shell subclass hook on a window. It forwards single-instance
/// activation broadcasts to `take_activation_request()` and, when
/// `drag_height` > 0, turns the top caption strip (excluding the left margin
/// used by traffic lights) into a draggable caption.
pub fn install_shell_hook(hwnd: HWND, drag_height: i32, drag_exclude_left: i32) {
    let mut map = match hooks().lock() {
        Ok(guard) => guard,
        Err(_) => return,
    };
    let key = hwnd as isize;
    if map.contains_key(&key) {
        return;
    }
    unsafe {
        let previous = GetWindowLongPtrW(hwnd, GWLP_WNDPROC);
        if previous == 0 {
            return;
        }
        map.insert(
            key,
            HookInfo {
                previous,
                drag_height,
                drag_exclude_left,
            },
        );
        let new_proc = shell_wndproc as *const () as isize;
        SetWindowLongPtrW(hwnd, GWLP_WNDPROC, new_proc);
    }
}

/// Whether another process asked this shell to activate (single instance).
pub fn take_activation_request() -> bool {
    ACTIVATION_PENDING.swap(false, Ordering::SeqCst)
}

/// Whether a window is currently visible.
pub fn is_visible(hwnd: HWND) -> bool {
    unsafe { windows_sys::Win32::UI::WindowsAndMessaging::IsWindowVisible(hwnd) != 0 }
}

/// Handle of the current foreground window, if any.
pub fn foreground_window() -> Option<HWND> {
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.is_null() {
        None
    } else {
        Some(hwnd)
    }
}

/// Foreground application process information (ignores this shell's own
/// windows so transient menus/settings do not clobber the active app).
#[derive(Debug, Clone)]
pub struct ForegroundApp {
    /// Lower-case executable stem without extension, e.g. `msedge`.
    pub exe_stem: String,
    pub title: String,
}

pub fn foreground_app_info() -> Option<ForegroundApp> {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_null() {
            return None;
        }
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == 0 || pid == GetCurrentProcessId() {
            return None;
        }
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return None;
        }
        let mut path_buf = [0u16; 520];
        let mut path_len = path_buf.len() as u32;
        let ok = QueryFullProcessImageNameW(process, 0, path_buf.as_mut_ptr(), &mut path_len) != 0;
        CloseHandle(process);
        if !ok {
            return None;
        }
        let path = String::from_utf16_lossy(&path_buf[..path_len as usize]);
        let exe_stem = std::path::Path::new(&path)
            .file_stem()
            .map(|stem| stem.to_string_lossy().to_lowercase())?;
        let mut title_buf = [0u16; 256];
        let title_len = GetWindowTextW(hwnd, title_buf.as_mut_ptr(), title_buf.len() as i32);
        let title = if title_len > 0 {
            String::from_utf16_lossy(&title_buf[..title_len as usize])
        } else {
            String::new()
        };
        Some(ForegroundApp { exe_stem, title })
    }
}

/// Minimize a window to the taskbar.
pub fn minimize_window(hwnd: HWND) {
    unsafe {
        ShowWindow(hwnd, SW_MINIMIZE);
    }
}

/// Toggle a window between maximized and restored.
pub fn toggle_maximize(hwnd: HWND) {
    unsafe {
        if IsZoomed(hwnd) != 0 {
            ShowWindow(hwnd, SW_RESTORE);
        } else {
            ShowWindow(hwnd, SW_MAXIMIZE);
        }
    }
}

/// Client-area size of a window in physical pixels.
pub fn client_size(hwnd: HWND) -> (i32, i32) {
    unsafe {
        let mut rect = RECT::default();
        if GetClientRect(hwnd, &mut rect) == 0 {
            return (0, 0);
        }
        (rect.right - rect.left, rect.bottom - rect.top)
    }
}

unsafe extern "system" fn shell_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let activate_msg = activation_message();
    if activate_msg != 0 && msg == activate_msg {
        ACTIVATION_PENDING.store(true, Ordering::SeqCst);
        return 0;
    }

    let info = hooks()
        .lock()
        .ok()
        .and_then(|map| map.get(&(hwnd as isize)).copied());

    if msg == WM_NCHITTEST {
        if let Some(info) = info {
            if info.drag_height > 0 {
                let screen_x = (lparam & 0xFFFF) as i16 as i32;
                let screen_y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
                let mut pt = POINT {
                    x: screen_x,
                    y: screen_y,
                };
                if ScreenToClient(hwnd, &mut pt) != 0
                    && pt.y >= 0
                    && pt.y < info.drag_height
                    && pt.x >= info.drag_exclude_left
                {
                    return HTCAPTION as LRESULT;
                }
            }
        }
    }

    if let Some(info) = info {
        if info.previous != 0 {
            let previous_proc: WNDPROC = std::mem::transmute(info.previous);
            return CallWindowProcW(previous_proc, hwnd, msg, wparam, lparam);
        }
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}
