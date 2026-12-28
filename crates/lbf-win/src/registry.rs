// SPDX-License-Identifier: MIT
//! Minimal registry access (strings and DWORDs), enough for settings,
//! per-user shell integration and inventory tools.

use crate::wide::{from_wide, wide};
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, WIN32_ERROR};
use windows::Win32::System::Registry::*;
use windows::core::{PCWSTR, PWSTR};

pub use windows::Win32::System::Registry::{HKEY, HKEY_CLASSES_ROOT, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};

fn check(e: WIN32_ERROR) -> windows::core::Result<()> {
    if e == ERROR_SUCCESS { Ok(()) } else { Err(e.to_hresult().into()) }
}

/// An open registry key, closed on drop.
pub struct RegKey(HKEY);

/// Which registry view to use on 64-bit Windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum View {
    Default,
    Reg64,
    Reg32,
}

impl View {
    fn flag(self) -> REG_SAM_FLAGS {
        match self {
            View::Default => REG_SAM_FLAGS(0),
            View::Reg64 => KEY_WOW64_64KEY,
            View::Reg32 => KEY_WOW64_32KEY,
        }
    }
}

impl RegKey {
    /// Opens or creates `root\path` with read/write access.
    pub fn create(root: HKEY, path: &str) -> windows::core::Result<RegKey> {
        let p = wide(path);
        let mut hk = HKEY::default();
        // SAFETY: valid NUL-terminated path and out-pointer.
        check(unsafe { RegCreateKeyExW(root, PCWSTR(p.as_ptr()), None, PCWSTR::null(), REG_OPTION_NON_VOLATILE, KEY_READ | KEY_WRITE, None, &mut hk, None) })?;
        Ok(RegKey(hk))
    }

    /// Opens `root\path` read-only. Returns `Ok(None)` when it does not exist.
    pub fn open(root: HKEY, path: &str) -> windows::core::Result<Option<RegKey>> {
        Self::open_with(root, path, KEY_READ, View::Default)
    }

    /// Opens `root\path` with the given access and view.
    pub fn open_with(root: HKEY, path: &str, access: REG_SAM_FLAGS, view: View) -> windows::core::Result<Option<RegKey>> {
        let p = wide(path);
        let mut hk = HKEY::default();
        // SAFETY: valid NUL-terminated path and out-pointer.
        let e = unsafe { RegOpenKeyExW(root, PCWSTR(p.as_ptr()), None, access | view.flag(), &mut hk) };
        if e == ERROR_FILE_NOT_FOUND {
            return Ok(None);
        }
        check(e)?;
        Ok(Some(RegKey(hk)))
    }

    pub fn raw(&self) -> HKEY {
        self.0
    }

    /// Sets a REG_SZ value (`""` name = default value).
    pub fn set_string(&self, name: &str, value: &str) -> windows::core::Result<()> {
        self.set_string_typed(name, value, REG_SZ)
    }

    /// Sets a REG_EXPAND_SZ value.
    pub fn set_expand_string(&self, name: &str, value: &str) -> windows::core::Result<()> {
        self.set_string_typed(name, value, REG_EXPAND_SZ)
    }

    fn set_string_typed(&self, name: &str, value: &str, ty: REG_VALUE_TYPE) -> windows::core::Result<()> {
        let n = wide(name);
        let v = wide(value);
        // SAFETY: the byte view covers exactly the UTF-16 buffer including the terminator.
        let bytes = unsafe { std::slice::from_raw_parts(v.as_ptr() as *const u8, v.len() * 2) };
        // SAFETY: name is NUL-terminated; bytes describe the value buffer.
        check(unsafe { RegSetValueExW(self.0, PCWSTR(n.as_ptr()), None, ty, Some(bytes)) })
    }

    pub fn set_dword(&self, name: &str, value: u32) -> windows::core::Result<()> {
        let n = wide(name);
        let bytes = value.to_le_bytes();
        // SAFETY: valid name and 4-byte data buffer.
        check(unsafe { RegSetValueExW(self.0, PCWSTR(n.as_ptr()), None, REG_DWORD, Some(&bytes)) })
    }

    /// Reads a string value (REG_SZ / REG_EXPAND_SZ, unexpanded). `Ok(None)` if absent.
    pub fn get_string(&self, name: &str) -> windows::core::Result<Option<String>> {
        let n = wide(name);
        let mut ty = REG_VALUE_TYPE(0);
        let mut size = 0u32;
        // SAFETY: size query with null data pointer.
        let e = unsafe { RegQueryValueExW(self.0, PCWSTR(n.as_ptr()), None, Some(&mut ty), None, Some(&mut size)) };
        if e == ERROR_FILE_NOT_FOUND {
            return Ok(None);
        }
        check(e)?;
        if ty != REG_SZ && ty != REG_EXPAND_SZ {
            return Ok(None);
        }
        let mut buf = vec![0u16; (size as usize).div_ceil(2) + 1];
        let mut size2 = (buf.len() * 2) as u32;
        // SAFETY: buffer is large enough for `size2` bytes.
        check(unsafe { RegQueryValueExW(self.0, PCWSTR(n.as_ptr()), None, None, Some(buf.as_mut_ptr() as *mut u8), Some(&mut size2)) })?;
        Ok(Some(from_wide(&buf)))
    }

    /// Reads a REG_BINARY value. `Ok(None)` if absent or of another type.
    pub fn get_binary(&self, name: &str) -> windows::core::Result<Option<Vec<u8>>> {
        let n = wide(name);
        let mut ty = REG_VALUE_TYPE(0);
        let mut size = 0u32;
        // SAFETY: size query with null data pointer.
        let e = unsafe { RegQueryValueExW(self.0, PCWSTR(n.as_ptr()), None, Some(&mut ty), None, Some(&mut size)) };
        if e == ERROR_FILE_NOT_FOUND {
            return Ok(None);
        }
        check(e)?;
        if ty != REG_BINARY {
            return Ok(None);
        }
        let mut buf = vec![0u8; size as usize];
        let mut size2 = size;
        // SAFETY: buffer holds `size2` bytes.
        check(unsafe { RegQueryValueExW(self.0, PCWSTR(n.as_ptr()), None, None, Some(buf.as_mut_ptr()), Some(&mut size2)) })?;
        buf.truncate(size2 as usize);
        Ok(Some(buf))
    }

    pub fn set_binary(&self, name: &str, value: &[u8]) -> windows::core::Result<()> {
        let n = wide(name);
        // SAFETY: valid name and data buffer.
        check(unsafe { RegSetValueExW(self.0, PCWSTR(n.as_ptr()), None, REG_BINARY, Some(value)) })
    }

    /// Reads a DWORD value. `Ok(None)` if absent or of another type.
    pub fn get_dword(&self, name: &str) -> windows::core::Result<Option<u32>> {
        let n = wide(name);
        let mut ty = REG_VALUE_TYPE(0);
        let mut data = 0u32;
        let mut size = 4u32;
        // SAFETY: 4-byte buffer for a DWORD.
        let e = unsafe { RegQueryValueExW(self.0, PCWSTR(n.as_ptr()), None, Some(&mut ty), Some(&mut data as *mut u32 as *mut u8), Some(&mut size)) };
        if e == ERROR_FILE_NOT_FOUND {
            return Ok(None);
        }
        check(e)?;
        Ok(if ty == REG_DWORD { Some(data) } else { None })
    }

    /// True if the named value exists.
    pub fn has_value(&self, name: &str) -> bool {
        let n = wide(name);
        // SAFETY: existence query without data.
        unsafe { RegQueryValueExW(self.0, PCWSTR(n.as_ptr()), None, None, None, None) == ERROR_SUCCESS }
    }

    pub fn delete_value(&self, name: &str) -> windows::core::Result<()> {
        let n = wide(name);
        // SAFETY: valid name.
        let e = unsafe { RegDeleteValueW(self.0, PCWSTR(n.as_ptr())) };
        if e == ERROR_FILE_NOT_FOUND { Ok(()) } else { check(e) }
    }

    /// Enumerates the names of direct subkeys.
    pub fn subkeys(&self) -> Vec<String> {
        let mut out = Vec::new();
        let mut i = 0u32;
        loop {
            let mut buf = [0u16; 512];
            let mut len = buf.len() as u32;
            // SAFETY: buffer and length describe the same storage.
            let e = unsafe { RegEnumKeyExW(self.0, i, Some(PWSTR(buf.as_mut_ptr())), &mut len, None, None, None, None) };
            if e != ERROR_SUCCESS {
                break;
            }
            out.push(String::from_utf16_lossy(&buf[..len as usize]));
            i += 1;
        }
        out
    }

    /// Enumerates value names.
    pub fn value_names(&self) -> Vec<String> {
        let mut out = Vec::new();
        let mut i = 0u32;
        loop {
            let mut buf = [0u16; 16384];
            let mut len = buf.len() as u32;
            // SAFETY: buffer and length describe the same storage.
            let e = unsafe { RegEnumValueW(self.0, i, Some(PWSTR(buf.as_mut_ptr())), &mut len, None, None, None, None) };
            if e != ERROR_SUCCESS {
                break;
            }
            out.push(String::from_utf16_lossy(&buf[..len as usize]));
            i += 1;
        }
        out
    }
}

impl Drop for RegKey {
    fn drop(&mut self) {
        // SAFETY: we own the handle.
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}

/// Deletes `root\path` and everything below it. Missing keys are not an error.
pub fn delete_tree(root: HKEY, path: &str) -> windows::core::Result<()> {
    let p = wide(path);
    // SAFETY: valid NUL-terminated path.
    let e = unsafe { RegDeleteTreeW(root, PCWSTR(p.as_ptr())) };
    if e == ERROR_FILE_NOT_FOUND { Ok(()) } else { check(e) }
}

/// Convenience: read a string value from `root\path`.
pub fn read_string(root: HKEY, path: &str, name: &str) -> Option<String> {
    RegKey::open(root, path).ok().flatten().and_then(|k| k.get_string(name).ok().flatten())
}

/// Convenience: read a DWORD value from `root\path`.
pub fn read_dword(root: HKEY, path: &str, name: &str) -> Option<u32> {
    RegKey::open(root, path).ok().flatten().and_then(|k| k.get_dword(name).ok().flatten())
}
