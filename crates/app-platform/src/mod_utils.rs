//! Small Win32 helpers shared inside this crate.

/// Convert a Rust string to a NUL-terminated UTF-16 buffer for `PCWSTR` APIs.
pub(crate) fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}
