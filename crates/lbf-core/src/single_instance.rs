// SPDX-License-Identifier: MIT
//! Single-instance support: the first process owns a named mutex; later
//! processes forward their arguments to its main window via `WM_COPYDATA`.

use lbf_win::wide;
use windows::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND, LPARAM, WPARAM};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow, FindWindowW, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_COPYDATA};
use windows::core::PCWSTR;

/// Marker in `COPYDATASTRUCT::dwData` ("LBF!").
pub const COPYDATA_ARGS: usize = 0x4C42_4621;

/// Holds the instance mutex for the process lifetime.
pub struct SingleInstance {
    handle: HANDLE,
    primary: bool,
}

impl SingleInstance {
    /// Creates/opens `Local\LBF.<id>`; `is_primary()` tells whether we are first.
    pub fn acquire(id: &str) -> SingleInstance {
        let name = wide(&format!("Local\\LBF.{id}.instance"));
        // SAFETY: valid name; handle closed on drop.
        unsafe {
            let handle = CreateMutexW(None, false, PCWSTR(name.as_ptr())).unwrap_or_default();
            let primary = GetLastError() != ERROR_ALREADY_EXISTS;
            SingleInstance { handle, primary }
        }
    }

    pub fn is_primary(&self) -> bool {
        self.primary
    }
}

impl Drop for SingleInstance {
    fn drop(&mut self) {
        if !self.handle.is_invalid() {
            // SAFETY: we own the handle.
            unsafe {
                let _ = CloseHandle(self.handle);
            }
        }
    }
}

/// Encodes arguments as NUL-separated UTF-16.
pub fn encode_args(args: &[String]) -> Vec<u16> {
    let mut v = Vec::new();
    for a in args {
        v.extend(a.encode_utf16());
        v.push(0);
    }
    v
}

/// Decodes a `WM_COPYDATA` payload produced by [`encode_args`].
///
/// # Safety
/// `lparam` must be the `LPARAM` of a `WM_COPYDATA` message being handled.
pub unsafe fn decode_copydata(lparam: LPARAM) -> Option<Vec<String>> {
    // SAFETY: per WM_COPYDATA contract the pointer is valid during message handling.
    let cds = unsafe { &*(lparam.0 as *const COPYDATASTRUCT) };
    if cds.dwData != COPYDATA_ARGS || cds.lpData.is_null() {
        return None;
    }
    // SAFETY: cbData bytes are readable at lpData.
    let data = unsafe { std::slice::from_raw_parts(cds.lpData as *const u16, cds.cbData as usize / 2) };
    Some(data.split(|&c| c == 0).filter(|s| !s.is_empty()).map(String::from_utf16_lossy).collect())
}

/// Sends `args` to the primary instance's window (class `window_class`).
/// Retries for up to ~3 s while the primary is still starting.
pub fn forward_to_primary(window_class: &str, args: &[String]) -> bool {
    let class = wide(window_class);
    let payload = encode_args(args);
    for _ in 0..60 {
        // SAFETY: valid class string; COPYDATASTRUCT points to `payload` for the call's duration.
        unsafe {
            if let Ok(hwnd) = FindWindowW(PCWSTR(class.as_ptr()), PCWSTR::null())
                && !hwnd.is_invalid()
            {
                let _ = AllowSetForegroundWindow(ASFW_ANY);
                let cds = COPYDATASTRUCT { dwData: COPYDATA_ARGS, cbData: (payload.len() * 2) as u32, lpData: payload.as_ptr() as *mut _ };
                let mut result = 0usize;
                let r = SendMessageTimeoutW(hwnd, WM_COPYDATA, WPARAM(0), LPARAM(&cds as *const _ as isize), SMTO_ABORTIFHUNG, 5000, Some(&mut result));
                return r.0 != 0;
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    false
}

/// Convenience used by primaries: `HWND` value for logging.
pub fn hwnd_value(h: HWND) -> isize {
    h.0 as isize
}
