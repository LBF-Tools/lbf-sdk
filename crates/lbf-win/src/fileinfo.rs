// SPDX-License-Identifier: MIT
//! File metadata helpers: version-resource strings, environment expansion,
//! indirect (`@dll,-id`) string resolution and command-line → program path.

use crate::wide::{from_wide, wide};
use std::path::PathBuf;
use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows::Win32::UI::Shell::SHLoadIndirectString;
use windows::core::PCWSTR;

/// Expands `%VAR%` references.
pub fn expand_env(s: &str) -> String {
    if !s.contains('%') {
        return s.to_string();
    }
    let src = wide(s);
    // SAFETY: size query then a buffer of the reported size.
    unsafe {
        let n = ExpandEnvironmentStringsW(PCWSTR(src.as_ptr()), None);
        if n == 0 {
            return s.to_string();
        }
        let mut buf = vec![0u16; n as usize];
        ExpandEnvironmentStringsW(PCWSTR(src.as_ptr()), Some(&mut buf));
        from_wide(&buf)
    }
}

/// Resolves `@shell32.dll,-1234` style strings; other strings are returned unchanged.
pub fn load_indirect_string(s: &str) -> String {
    if !s.starts_with('@') {
        return s.to_string();
    }
    let src = wide(s);
    let mut buf = vec![0u16; 1024];
    // SAFETY: valid source and output buffer.
    match unsafe { SHLoadIndirectString(PCWSTR(src.as_ptr()), &mut buf, None) } {
        Ok(()) => from_wide(&buf),
        Err(_) => s.to_string(),
    }
}

/// Reads a `StringFileInfo` value (e.g. `CompanyName`, `FileDescription`) from a PE file.
pub fn version_string(path: &std::path::Path, key: &str) -> Option<String> {
    let p = crate::wide::wide_path(path);
    // SAFETY: buffers are sized from the API's own size query; returned pointers point into `data`.
    unsafe {
        let size = GetFileVersionInfoSizeW(PCWSTR(p.as_ptr()), None);
        if size == 0 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        GetFileVersionInfoW(PCWSTR(p.as_ptr()), None, size, data.as_mut_ptr() as *mut _).ok()?;
        let mut ptr: *mut core::ffi::c_void = std::ptr::null_mut();
        let mut len = 0u32;
        let tr = wide("\\VarFileInfo\\Translation");
        let mut langs: Vec<(u16, u16)> = Vec::new();
        if VerQueryValueW(data.as_ptr() as *const _, PCWSTR(tr.as_ptr()), &mut ptr, &mut len).as_bool() && len >= 4 {
            let pairs = std::slice::from_raw_parts(ptr as *const u16, (len / 2) as usize);
            langs.extend(pairs.chunks(2).map(|c| (c[0], c[1])));
        }
        langs.extend([(0x0409, 0x04B0), (0x0409, 0x04E4), (0x0000, 0x04B0)]);
        for (lang, cp) in langs {
            let q = wide(&format!("\\StringFileInfo\\{lang:04x}{cp:04x}\\{key}"));
            if VerQueryValueW(data.as_ptr() as *const _, PCWSTR(q.as_ptr()), &mut ptr, &mut len).as_bool() && len > 0 {
                let s = std::slice::from_raw_parts(ptr as *const u16, len as usize);
                let v = from_wide(s).trim().to_string();
                if !v.is_empty() {
                    return Some(v);
                }
            }
        }
        None
    }
}

/// Extracts the program path from a command line such as
/// `"C:\Program Files\App\app.exe" "%1"` or `C:\Windows\notepad.exe %1`.
pub fn program_from_command(cmd: &str) -> Option<PathBuf> {
    let cmd = expand_env(cmd.trim());
    if let Some(rest) = cmd.strip_prefix('"') {
        return rest.split('"').next().map(PathBuf::from);
    }
    let lower = cmd.to_ascii_lowercase();
    for ext in [".exe", ".com", ".bat", ".cmd", ".dll"] {
        if let Some(i) = lower.find(ext) {
            return Some(PathBuf::from(&cmd[..i + ext.len()]));
        }
    }
    cmd.split_whitespace().next().map(PathBuf::from)
}

/// Moves a file or folder to the Recycle Bin (Windows asks for confirmation as configured).
/// Returns true if it was moved.
pub fn recycle(owner: Option<windows::Win32::Foundation::HWND>, path: &std::path::Path) -> bool {
    use windows::Win32::UI::Shell::{FO_DELETE, FOF_ALLOWUNDO, FOF_WANTNUKEWARNING, SHFILEOPSTRUCTW, SHFileOperationW};
    let mut from = crate::wide::wide_path(path);
    from.push(0); // double NUL terminated list
    let mut op = SHFILEOPSTRUCTW {
        hwnd: owner.unwrap_or_default(),
        wFunc: FO_DELETE,
        pFrom: PCWSTR(from.as_ptr()),
        fFlags: (FOF_ALLOWUNDO.0 | FOF_WANTNUKEWARNING.0) as u16,
        ..Default::default()
    };
    // SAFETY: op points to valid, NUL-terminated buffers for the call's duration.
    let r = unsafe { SHFileOperationW(&mut op) };
    r == 0 && !op.fAnyOperationsAborted.as_bool() && !path.exists()
}

/// Opens the folder of `path` in Explorer with the item selected.
pub fn reveal(path: &std::path::Path) -> bool {
    use windows::Win32::UI::Shell::{ILCreateFromPathW, ILFree, SHOpenFolderAndSelectItems};
    let p = wide(&path.display().to_string());
    // SAFETY: the item list is created and freed here; COM is initialised on UI threads.
    unsafe {
        let item = ILCreateFromPathW(PCWSTR(p.as_ptr()));
        if item.is_null() {
            return false;
        }
        let ok = SHOpenFolderAndSelectItems(item, None, 0).is_ok();
        ILFree(Some(item));
        ok
    }
}

/// Year, month and day of a file time (100 ns since 1601, UTC) on the calendar here, as Explorer shows it.
pub fn local_date(ticks: u64) -> Option<(i64, u32, u32)> {
    use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
    let ft = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
    let (mut utc, mut local) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    // SAFETY: plain conversions between structures of ours.
    unsafe { FileTimeToSystemTime(&ft, &mut utc).and_then(|_| SystemTimeToTzSpecificLocalTime(None, &utc, &mut local)) }.ok()?;
    Some((local.wYear.into(), local.wMonth.into(), local.wDay.into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn program_paths() {
        assert_eq!(program_from_command(r#""C:\Program Files\App\app.exe" "%1""#), Some(PathBuf::from(r"C:\Program Files\App\app.exe")));
        assert_eq!(program_from_command(r"C:\Windows\notepad.exe %1"), Some(PathBuf::from(r"C:\Windows\notepad.exe")));
        assert_eq!(program_from_command(r"C:\Program Files\x y\tool.exe /a"), Some(PathBuf::from(r"C:\Program Files\x y\tool.exe")));
    }
    #[test]
    fn company_of_system_dll() {
        let p = PathBuf::from(expand_env(r"%SystemRoot%\System32\kernel32.dll"));
        assert_eq!(version_string(&p, "CompanyName").as_deref(), Some("Microsoft Corporation"));
    }
}
