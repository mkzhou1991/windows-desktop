//! AppBar registration: reserve screen strips at the top (menu bar) and
//! bottom (Dock) so that maximized third-party windows stay inside the
//! remaining work area, exactly like the macOS menu bar + Dock do.

use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::UI::Shell::{
    SHAppBarMessage, ABE_BOTTOM, ABE_TOP, ABM_NEW, ABM_QUERYPOS, ABM_REMOVE, ABM_SETPOS, APPBARDATA,
};

use crate::window::screen_rect;

/// Private callback message id passed to `ABM_NEW`; Windows posts
/// `ABN_POSCHANGED` here if the taskbar moves. We keep our bars fixed, so the
/// default window procedure simply ignores it.
const APPBAR_CALLBACK_MESSAGE: u32 = 0x8000 + 0x2C;

/// Reserve a strip along an edge of the primary monitor. `edge` is `ABE_TOP`
/// or `ABE_BOTTOM`; `thickness` is in physical pixels. Returns `true` when
/// the AppBar was registered and positioned successfully.
pub fn reserve(hwnd: HWND, edge: u32, thickness: i32) -> bool {
    if hwnd.is_null() || thickness <= 0 {
        return false;
    }
    let (_, _, screen_w, screen_h) = screen_rect();
    let mut data = APPBARDATA {
        cbSize: std::mem::size_of::<APPBARDATA>() as u32,
        hWnd: hwnd,
        uCallbackMessage: APPBAR_CALLBACK_MESSAGE,
        uEdge: edge,
        rc: RECT {
            left: 0,
            top: if edge == ABE_TOP {
                0
            } else {
                screen_h - thickness
            },
            right: screen_w,
            bottom: if edge == ABE_TOP { thickness } else { screen_h },
        },
        lParam: 0,
    };
    unsafe {
        let registered = SHAppBarMessage(ABM_NEW, &mut data);
        if registered == 0 {
            return false;
        }
        SHAppBarMessage(ABM_QUERYPOS, &mut data);
        match edge {
            ABE_TOP => data.rc.bottom = data.rc.top + thickness,
            ABE_BOTTOM => data.rc.top = data.rc.bottom - thickness,
            _ => return false,
        }
        let set = SHAppBarMessage(ABM_SETPOS, &mut data);
        set != 0
    }
}

/// Convenience wrapper for the top menu bar strip.
pub fn reserve_top(hwnd: HWND, thickness: i32) -> bool {
    reserve(hwnd, ABE_TOP, thickness)
}

/// Convenience wrapper for the bottom Dock strip.
pub fn reserve_bottom(hwnd: HWND, thickness: i32) -> bool {
    reserve(hwnd, ABE_BOTTOM, thickness)
}

/// Unregister an AppBar, restoring the work area it occupied.
pub fn remove(hwnd: HWND) {
    if hwnd.is_null() {
        return;
    }
    let mut data = APPBARDATA {
        cbSize: std::mem::size_of::<APPBARDATA>() as u32,
        hWnd: hwnd,
        ..APPBARDATA::default()
    };
    unsafe {
        SHAppBarMessage(ABM_REMOVE, &mut data);
    }
}
