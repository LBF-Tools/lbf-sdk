// SPDX-License-Identifier: MIT
//! Console attachment for GUI-subsystem executables that also offer a CLI.

use windows::Win32::Foundation::{GENERIC_READ, GENERIC_WRITE, HANDLE};
use windows::Win32::Storage::FileSystem::{CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING};
use windows::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_ERROR_HANDLE, STD_HANDLE, STD_OUTPUT_HANDLE, SetStdHandle};
use windows::core::w;

/// Attaches to the parent's console (if any) so `println!` reaches the terminal.
///
/// Redirected handles (`> file`, pipes) are left untouched.
/// Returns true when a console or redirected output is available.
pub fn attach_parent_console() -> bool {
    let has = |h: STD_HANDLE| {
        // SAFETY: GetStdHandle has no preconditions.
        unsafe { GetStdHandle(h) }.map(|h| !h.is_invalid() && !h.0.is_null()).unwrap_or(false)
    };
    let out_ok = has(STD_OUTPUT_HANDLE);
    let err_ok = has(STD_ERROR_HANDLE);
    if out_ok && err_ok {
        return true;
    }
    // SAFETY: attaching to the parent console has no memory-safety preconditions.
    if unsafe { AttachConsole(ATTACH_PARENT_PROCESS) }.is_err() {
        return out_ok;
    }
    // SAFETY: opening the console output device; handle ownership moves to the std handle slot.
    unsafe {
        if let Ok(conout) = CreateFileW(
            w!("CONOUT$"),
            (GENERIC_READ | GENERIC_WRITE).0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            None::<HANDLE>,
        ) {
            if !out_ok {
                let _ = SetStdHandle(STD_OUTPUT_HANDLE, conout);
            }
            if !err_ok {
                let _ = SetStdHandle(STD_ERROR_HANDLE, conout);
            }
        }
    }
    true
}
