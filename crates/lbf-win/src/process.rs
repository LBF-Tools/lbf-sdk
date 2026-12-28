// SPDX-License-Identifier: MIT
//! Process helpers: elevation, paths and launching.

use crate::wide::wide;
use std::path::PathBuf;
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND};
use windows::Win32::Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::Win32::UI::Shell::{SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, ShellExecuteExW};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::PCWSTR;

/// True when the current process runs with an elevated (administrator) token.
pub fn is_elevated() -> bool {
    // SAFETY: standard token query on the current process; handle closed below.
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return false;
        }
        let mut elev = TOKEN_ELEVATION::default();
        let mut len = 0u32;
        let ok =
            GetTokenInformation(token, TokenElevation, Some(&mut elev as *mut _ as *mut _), std::mem::size_of::<TOKEN_ELEVATION>() as u32, &mut len).is_ok();
        let _ = CloseHandle(token);
        ok && elev.TokenIsElevated != 0
    }
}

/// Path of the running executable.
pub fn current_exe() -> PathBuf {
    std::env::current_exe().unwrap_or_default()
}

/// Directory containing the running executable.
pub fn exe_dir() -> PathBuf {
    current_exe().parent().map(|p| p.to_path_buf()).unwrap_or_default()
}

/// Quotes a single command-line argument following the MSVC CRT rules.
pub fn quote_arg(arg: &str) -> String {
    if !arg.is_empty() && !arg.contains([' ', '\t', '"']) {
        return arg.to_string();
    }
    let mut out = String::from('"');
    let mut backslashes = 0usize;
    for c in arg.chars() {
        match c {
            '\\' => backslashes += 1,
            '"' => {
                out.extend(std::iter::repeat_n('\\', backslashes * 2 + 1));
                out.push('"');
                backslashes = 0;
            }
            _ => {
                out.extend(std::iter::repeat_n('\\', backslashes));
                out.push(c);
                backslashes = 0;
            }
        }
    }
    out.extend(std::iter::repeat_n('\\', backslashes * 2));
    out.push('"');
    out
}

/// Runs `exe args` through ShellExecuteEx with the given verb ("runas" to elevate, "open" otherwise).
pub fn shell_execute(owner: Option<HWND>, verb: &str, exe: &str, args: &[String]) -> windows::core::Result<()> {
    let verb_w = wide(verb);
    let exe_w = wide(exe);
    let params = args.iter().map(|a| quote_arg(a)).collect::<Vec<_>>().join(" ");
    let params_w = wide(&params);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOASYNC,
        hwnd: owner.unwrap_or_default(),
        lpVerb: PCWSTR(verb_w.as_ptr()),
        lpFile: PCWSTR(exe_w.as_ptr()),
        lpParameters: PCWSTR(params_w.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    // SAFETY: all strings outlive the call.
    unsafe { ShellExecuteExW(&mut info) }
}

/// Opens a file or URL with its default handler.
pub fn open_with_shell(target: &str) -> windows::core::Result<()> {
    shell_execute(None, "open", target, &[])
}

/// Full image path of process `pid` (needs only PROCESS_QUERY_LIMITED_INFORMATION).
pub fn image_path(pid: u32) -> Option<String> {
    use windows::Win32::System::Threading::{OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};
    // SAFETY: plain queries; the handle is closed before returning.
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, windows::core::PWSTR(buf.as_mut_ptr()), &mut len).is_ok();
        let _ = CloseHandle(h);
        ok.then(|| String::from_utf16_lossy(&buf[..len as usize]))
    }
}

/// Lower-case image file name of process `pid`, e.g. `keepass.exe`.
pub fn image_name(pid: u32) -> Option<String> {
    let full = image_path(pid)?;
    Some(full.rsplit('\\').next().unwrap_or(&full).to_ascii_lowercase())
}

#[cfg(test)]
mod tests {
    use super::quote_arg;
    #[test]
    fn quoting() {
        assert_eq!(quote_arg("abc"), "abc");
        assert_eq!(quote_arg("a b"), "\"a b\"");
        assert_eq!(quote_arg(r"C:\dir with space\"), "\"C:\\dir with space\\\\\"");
        assert_eq!(quote_arg("say \"hi\""), "\"say \\\"hi\\\"\"");
        assert_eq!(quote_arg(""), "\"\"");
    }
}
