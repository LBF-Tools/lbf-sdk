// SPDX-License-Identifier: MIT
//! Sending typed payloads from worker threads to a window.

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

/// A `Send + Sync` handle to a window for cross-thread posting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UiHandle(isize);

impl UiHandle {
    pub fn new(hwnd: HWND) -> UiHandle {
        UiHandle(hwnd.0 as isize)
    }
    pub fn hwnd(&self) -> HWND {
        HWND(self.0 as *mut _)
    }

    /// Posts `payload` as `msg`. The receiver must call [`take`] with the same type.
    /// Returns false (and drops the payload) if the window is gone.
    pub fn post<T: Send + 'static>(&self, msg: u32, payload: T) -> bool {
        let raw = Box::into_raw(Box::new(payload));
        // SAFETY: on failure we reclaim the box; on success the receiver takes ownership.
        unsafe {
            if PostMessageW(Some(self.hwnd()), msg, WPARAM(0), LPARAM(raw as isize)).is_err() {
                drop(Box::from_raw(raw));
                return false;
            }
        }
        true
    }

    /// Posts a message without payload.
    pub fn signal(&self, msg: u32, wparam: usize) -> bool {
        // SAFETY: no pointers involved.
        unsafe { PostMessageW(Some(self.hwnd()), msg, WPARAM(wparam), LPARAM(0)).is_ok() }
    }
}

/// Takes ownership of a payload posted with [`UiHandle::post`].
///
/// # Safety
/// `lparam` must come from `UiHandle::post::<T>` for this exact `T`, and be taken once.
pub unsafe fn take<T>(lparam: LPARAM) -> T {
    // SAFETY: guaranteed by the caller.
    unsafe { *Box::from_raw(lparam.0 as *mut T) }
}
