//! Topmost per-pixel-alpha glass veils for the menu bar and Dock card.
//!
//! The transparent Slint chrome windows (`WD MenuBar`, `WD Dock`) use a black
//! chroma key and therefore cannot paint their own translucent tint: the
//! software rasterizer flattens alpha against black. Historically that tint
//! lived in the desktop wallpaper window, which works only while nothing sits
//! between the desktop and the chrome — as soon as a normal application window
//! is dragged under the Dock or menu bar, the veil disappears and the glass
//! turns into a bare cut-out.
//!
//! These tiny native layered windows paint the tint with `UpdateLayeredWindow`
//! per-pixel alpha and are kept topmost, directly below their Slint anchor
//! window. They are click-through (`WS_EX_TRANSPARENT`), never activate, do
//! not appear in the taskbar/Alt+Tab, and contain only the card/strip pixels
//! (e.g. 914x172 for the Dock at 200% DPI), so the tint stays above ordinary
//! windows regardless of what is behind the translucent Slint chrome.

#![allow(clippy::not_unsafe_ptr_arg_deref)]

use std::ffi::c_void;
use std::mem::size_of;
use std::ptr::{null, null_mut};
use std::sync::OnceLock;

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC, SelectObject,
    AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS,
    RGBQUAD,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, RegisterClassW, SetWindowPos, ShowWindow,
    UpdateLayeredWindow, HTTRANSPARENT, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_SHOWNOACTIVATE,
    ULW_ALPHA, WM_NCHITTEST, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

use crate::mod_utils::wide;

const VEIL_CLASS_NAME: &str = "WDGlassVeilWindow";

/// A vertical gradient stop: normalized position `t` in `0..=1`, RGB color and
/// 8-bit alpha (matching Slint's `#RRGGBBAA` notation).
#[derive(Clone, Copy, Debug)]
pub struct VeilStop {
    pub t: f32,
    pub rgb: (u8, u8, u8),
    pub alpha: u8,
}

/// Menu bar tint. The alpha is deliberately strong enough (~58-68%) that the
/// bar still reads as dark frosted glass with legible white menu titles even
/// when a bright application window is dragged underneath it.
pub const MENU_VEIL_STOPS: &[VeilStop] = &[
    VeilStop {
        t: 0.0,
        rgb: (10, 12, 26),
        alpha: 0x94,
    },
    VeilStop {
        t: 1.0,
        rgb: (10, 12, 26),
        alpha: 0xAD,
    },
];

/// Dock card tint: dark navy glass (~55% top, ~63% middle, ~72% bottom) so the
/// card silhouette never washes out over a pale window dragged under the Dock,
/// while the background still shows through as a frosted tint.
pub const DOCK_VEIL_STOPS: &[VeilStop] = &[
    VeilStop {
        t: 0.0,
        rgb: (12, 13, 26),
        alpha: 0x8C,
    },
    VeilStop {
        t: 0.55,
        rgb: (12, 13, 26),
        alpha: 0xA0,
    },
    VeilStop {
        t: 1.0,
        rgb: (6, 7, 16),
        alpha: 0xB8,
    },
];

/// Create the full-width topmost menu bar tint veil.
pub fn create_menu_veil(x: i32, y: i32, width: i32, height: i32) -> Option<HWND> {
    create_veil("WD Menu Veil", x, y, width, height, 0.0, MENU_VEIL_STOPS)
}

/// Create the rounded topmost Dock card tint veil.
pub fn create_dock_veil(x: i32, y: i32, width: i32, height: i32, radius: i32) -> Option<HWND> {
    create_veil(
        "WD Dock Veil",
        x,
        y,
        width,
        height,
        radius as f32,
        DOCK_VEIL_STOPS,
    )
}

/// Insert `veil` directly below `anchor` in the topmost z-order band. Both
/// windows must already carry the topmost extended style.
pub fn place_below(veil: HWND, anchor: HWND) -> bool {
    if veil.is_null() || anchor.is_null() {
        return false;
    }
    unsafe {
        SetWindowPos(
            veil,
            anchor,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        ) != 0
    }
}

/// Destroy a veil window created by this module.
pub fn destroy(veil: HWND) {
    if !veil.is_null() {
        unsafe {
            DestroyWindow(veil);
        }
    }
}

fn create_veil(
    title: &str,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    radius: f32,
    stops: &[VeilStop],
) -> Option<HWND> {
    if width <= 0 || height <= 0 || !ensure_veil_class() {
        return None;
    }
    let class_name = wide(VEIL_CLASS_NAME);
    let window_title = wide(title);
    let instance = unsafe { GetModuleHandleW(null()) };
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST,
            class_name.as_ptr(),
            window_title.as_ptr(),
            WS_POPUP,
            x,
            y,
            width,
            height,
            null_mut(),
            null_mut(),
            instance,
            null_mut(),
        )
    };
    if hwnd.is_null() {
        return None;
    }
    if !paint_veil(hwnd, x, y, width, height, radius, stops) {
        destroy(hwnd);
        return None;
    }
    unsafe {
        ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    }
    Some(hwnd)
}

fn ensure_veil_class() -> bool {
    static REGISTERED: OnceLock<bool> = OnceLock::new();
    *REGISTERED.get_or_init(|| unsafe {
        let class_name = wide(VEIL_CLASS_NAME);
        let instance = GetModuleHandleW(null());
        if instance.is_null() {
            return false;
        }
        let wc = WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(veil_wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: instance,
            hIcon: null_mut(),
            hCursor: null_mut(),
            hbrBackground: null_mut(),
            lpszMenuName: null(),
            lpszClassName: class_name.as_ptr(),
        };
        RegisterClassW(&wc) != 0
    })
}

unsafe extern "system" fn veil_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCHITTEST {
        return HTTRANSPARENT as LRESULT;
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

/// Render a premultiplied-BGRA gradient inside a rounded rectangle and push it
/// straight to DWM with `UpdateLayeredWindow`. The DIB is top-down 32 bpp.
fn paint_veil(
    hwnd: HWND,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
    radius: f32,
    stops: &[VeilStop],
) -> bool {
    if stops.is_empty() {
        return false;
    }
    let mut pixels = vec![0u8; width as usize * height as usize * 4];
    fill_veil_pixels(&mut pixels, width, height, radius, stops);

    unsafe {
        let screen_dc = GetDC(null_mut());
        if screen_dc.is_null() {
            return false;
        }
        let mem_dc = CreateCompatibleDC(screen_dc);
        if mem_dc.is_null() {
            ReleaseDC(null_mut(), screen_dc);
            return false;
        }
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                biSizeImage: 0,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            },
            bmiColors: [RGBQUAD {
                rgbBlue: 0,
                rgbGreen: 0,
                rgbRed: 0,
                rgbReserved: 0,
            }],
        };
        let mut bits: *mut c_void = null_mut();
        let dib = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if dib.is_null() || bits.is_null() {
            DeleteDC(mem_dc);
            ReleaseDC(null_mut(), screen_dc);
            return false;
        }
        std::ptr::copy_nonoverlapping(pixels.as_ptr(), bits as *mut u8, pixels.len());
        let old = SelectObject(mem_dc, dib as _);

        let dst = POINT { x, y };
        let src = POINT { x: 0, y: 0 };
        let size = SIZE {
            cx: width,
            cy: height,
        };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let ok = UpdateLayeredWindow(
            hwnd, screen_dc, &dst, &size, mem_dc, &src, 0, &blend, ULW_ALPHA,
        ) != 0;

        SelectObject(mem_dc, old);
        DeleteObject(dib as _);
        DeleteDC(mem_dc);
        ReleaseDC(null_mut(), screen_dc);
        ok
    }
}

/// Fill top-down premultiplied BGRA pixels for a rounded vertical gradient.
fn fill_veil_pixels(pixels: &mut [u8], width: i32, height: i32, radius: f32, stops: &[VeilStop]) {
    let w = width as usize;
    let h = height as usize;
    let wf = width as f32;
    let hf = height as f32;
    let denom = (height - 1).max(1) as f32;
    for row in 0..h {
        let py = row as f32 + 0.5;
        let t = (row as f32 / denom).clamp(0.0, 1.0);
        let (r, g, b, base_alpha) = sample_gradient(stops, t);
        let row_offset = row * w * 4;
        for col in 0..w {
            let coverage = rounded_coverage(col as f32 + 0.5, py, wf, hf, radius);
            let alpha = (base_alpha as f32 * coverage).round().clamp(0.0, 255.0) as u32;
            let idx = row_offset + col * 4;
            // Premultiplied BGRA for AC_SRC_ALPHA.
            pixels[idx] = ((b as u32 * alpha + 127) / 255) as u8;
            pixels[idx + 1] = ((g as u32 * alpha + 127) / 255) as u8;
            pixels[idx + 2] = ((r as u32 * alpha + 127) / 255) as u8;
            pixels[idx + 3] = alpha as u8;
        }
    }
}

/// Linear interpolation of a vertical gradient (`t` in `0..=1`), returning
/// straight (non-premultiplied) RGB and 0..=255 alpha.
fn sample_gradient(stops: &[VeilStop], t: f32) -> (u8, u8, u8, u8) {
    if stops.len() == 1 || t <= stops[0].t {
        let s = stops[0];
        return (s.rgb.0, s.rgb.1, s.rgb.2, s.alpha);
    }
    let last = stops[stops.len() - 1];
    if t >= last.t {
        return (last.rgb.0, last.rgb.1, last.rgb.2, last.alpha);
    }
    for pair in stops.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        if t <= b.t {
            let span = (b.t - a.t).max(f32::EPSILON);
            let k = ((t - a.t) / span).clamp(0.0, 1.0);
            let mix = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * k).round() as u8;
            return (
                mix(a.rgb.0, b.rgb.0),
                mix(a.rgb.1, b.rgb.1),
                mix(a.rgb.2, b.rgb.2),
                mix(a.alpha, b.alpha),
            );
        }
    }
    (last.rgb.0, last.rgb.1, last.rgb.2, last.alpha)
}

/// Anti-aliased coverage (0..=1) of a rounded rectangle at pixel center
/// `(px, py)` using a signed distance field.
fn rounded_coverage(px: f32, py: f32, width: f32, height: f32, radius: f32) -> f32 {
    let radius = radius.max(0.0).min(width / 2.0).min(height / 2.0);
    if radius <= 0.0 {
        return 1.0;
    }
    let hx = width / 2.0 - radius;
    let hy = height / 2.0 - radius;
    let qx = (px - width / 2.0).abs() - hx;
    let qy = (py - height / 2.0).abs() - hy;
    let dist = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - radius;
    (0.5 - dist).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gradient_hits_endpoints_and_mid_stop() {
        assert_eq!(sample_gradient(DOCK_VEIL_STOPS, 0.0), (12, 13, 26, 0x8C));
        assert_eq!(sample_gradient(DOCK_VEIL_STOPS, 0.55), (12, 13, 26, 0xA0));
        assert_eq!(sample_gradient(DOCK_VEIL_STOPS, 1.0), (6, 7, 16, 0xB8));
        let mid = sample_gradient(MENU_VEIL_STOPS, 0.5);
        assert_eq!(mid, (10, 12, 26, 0xA1));
    }

    #[test]
    fn rounded_corners_are_transparent_and_center_is_solid() {
        assert_eq!(rounded_coverage(0.5, 0.5, 100.0, 80.0, 20.0), 0.0);
        assert_eq!(rounded_coverage(50.0, 40.0, 100.0, 80.0, 20.0), 1.0);
        assert_eq!(rounded_coverage(0.5, 40.0, 100.0, 80.0, 0.0), 1.0);
    }

    #[test]
    fn premultiplied_pixels_never_exceed_alpha() {
        let w = 32;
        let h = 24;
        let mut pixels = vec![0u8; w * h * 4];
        fill_veil_pixels(&mut pixels, w as i32, h as i32, 6.0, DOCK_VEIL_STOPS);
        for chunk in pixels.as_chunks::<4>().0 {
            let (b, g, r, a) = (chunk[0], chunk[1], chunk[2], chunk[3]);
            assert!(
                b <= a && g <= a && r <= a,
                "non-premultiplied pixel {chunk:?}"
            );
        }
        // Corner pixels are fully transparent, interior rows carry the gradient.
        assert_eq!(&pixels[..4], &[0, 0, 0, 0]);
        let center = ((h / 2) * w + w / 2) * 4;
        assert!(pixels[center + 3] > 0);
    }
}
