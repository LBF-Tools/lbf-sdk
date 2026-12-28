// SPDX-License-Identifier: MIT
//! Cross-tool notifications through a registered window message.

use lbf_win::wide;
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{HWND_BROADCAST, PostMessageW, RegisterWindowMessageW};
use windows::core::PCWSTR;

/// The registered message id for "common settings changed".
pub fn settings_changed_message() -> u32 {
    static ID: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *ID.get_or_init(|| {
        let n = wide(crate::settings::SETTINGS_CHANGED_MESSAGE);
        // SAFETY: registering a message name (once per process).
        unsafe { RegisterWindowMessageW(PCWSTR(n.as_ptr())) }
    })
}

/// Posts "settings changed" to all top-level windows.
pub fn settings_changed() {
    // SAFETY: broadcast of a registered message without pointers.
    unsafe {
        let _ = PostMessageW(Some(HWND_BROADCAST), settings_changed_message(), WPARAM(0), LPARAM(0));
    }
}
