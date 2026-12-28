// SPDX-License-Identifier: MIT
//! UTF-16 ("wide") string helpers.

use windows::core::PCWSTR;

/// Converts a Rust string into a NUL-terminated UTF-16 buffer.
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Converts an OS path into a NUL-terminated UTF-16 buffer.
pub fn wide_path(p: &std::path::Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    p.as_os_str().encode_wide().chain(std::iter::once(0)).collect()
}

/// Converts a UTF-16 slice (optionally NUL-terminated) into a `String`.
pub fn from_wide(s: &[u16]) -> String {
    let end = s.iter().position(|&c| c == 0).unwrap_or(s.len());
    String::from_utf16_lossy(&s[..end])
}

/// Reads a NUL-terminated UTF-16 string from a raw pointer.
///
/// # Safety
/// `p` must be null or point to a valid NUL-terminated UTF-16 string.
pub unsafe fn from_wide_ptr(p: *const u16) -> String {
    if p.is_null() {
        return String::new();
    }
    let mut len = 0usize;
    // SAFETY: the caller guarantees a NUL-terminated string.
    unsafe {
        while *p.add(len) != 0 {
            len += 1;
        }
        String::from_utf16_lossy(std::slice::from_raw_parts(p, len))
    }
}

/// Borrows a NUL-terminated UTF-16 buffer as a `PCWSTR`.
pub fn pcwstr(buf: &[u16]) -> PCWSTR {
    debug_assert!(buf.last() == Some(&0), "buffer must be NUL-terminated");
    PCWSTR(buf.as_ptr())
}
