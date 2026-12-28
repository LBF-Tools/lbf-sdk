// SPDX-License-Identifier: MIT
//! Clipboard access: text, file lists and images (CF_DIB), privacy markers,
//! sequence numbers and owner process lookup.

use crate::wide::wide;
use windows::Win32::Foundation::{HANDLE, HGLOBAL, HWND, POINT};
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GMEM_ZEROINIT, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::UI::Shell::{DROPFILES, DragQueryFileW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;
use windows::core::PCWSTR;

pub const CF_UNICODETEXT: u32 = 13;
pub const CF_HDROP: u32 = 15;
pub const CF_DIB: u32 = 8;

/// RAII guard for an open clipboard.
pub struct Opened(());

impl Opened {
    /// Opens the clipboard, retrying briefly while another process holds it.
    pub fn open(owner: Option<HWND>) -> Option<Opened> {
        for _ in 0..20 {
            // SAFETY: OpenClipboard has no memory-safety preconditions.
            if unsafe { OpenClipboard(owner) }.is_ok() {
                return Some(Opened(()));
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        None
    }

    /// Empties the clipboard (required before setting data).
    pub fn empty(&self) -> bool {
        // SAFETY: clipboard is open.
        unsafe { EmptyClipboard().is_ok() }
    }

    /// Places a copy of `bytes` on the clipboard as `format`.
    pub fn set_bytes(&self, format: u32, bytes: &[u8]) -> bool {
        // SAFETY: we allocate a movable global block, fill it, and hand ownership to the clipboard.
        unsafe {
            let Ok(h) = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, bytes.len().max(1)) else { return false };
            let p = GlobalLock(h) as *mut u8;
            if p.is_null() {
                return false;
            }
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len());
            let _ = GlobalUnlock(h);
            SetClipboardData(format, Some(HANDLE(h.0))).is_ok()
        }
    }

    /// Copies the raw bytes of `format`, if present.
    pub fn get_bytes(&self, format: u32) -> Option<Vec<u8>> {
        // SAFETY: the handle belongs to the clipboard and is only read while locked.
        unsafe {
            let h = GetClipboardData(format).ok()?;
            let g = HGLOBAL(h.0);
            let p = GlobalLock(g) as *const u8;
            if p.is_null() {
                return None;
            }
            let v = std::slice::from_raw_parts(p, GlobalSize(g)).to_vec();
            let _ = GlobalUnlock(g);
            Some(v)
        }
    }

    pub fn get_text(&self) -> Option<String> {
        let b = self.get_bytes(CF_UNICODETEXT)?;
        let w: Vec<u16> = b.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        Some(crate::wide::from_wide(&w))
    }

    pub fn set_text(&self, text: &str) -> bool {
        let w = wide(text);
        let bytes: Vec<u8> = w.iter().flat_map(|c| c.to_le_bytes()).collect();
        self.set_bytes(CF_UNICODETEXT, &bytes)
    }

    /// File paths from `CF_HDROP`.
    pub fn get_files(&self) -> Option<Vec<String>> {
        // SAFETY: CF_HDROP handle is a valid HDROP while the clipboard is open.
        unsafe {
            let h = GetClipboardData(CF_HDROP).ok()?;
            let hdrop = HDROP(h.0);
            let n = DragQueryFileW(hdrop, u32::MAX, None);
            let mut out = Vec::with_capacity(n as usize);
            for i in 0..n {
                let len = DragQueryFileW(hdrop, i, None);
                let mut buf = vec![0u16; len as usize + 1];
                DragQueryFileW(hdrop, i, Some(&mut buf));
                out.push(crate::wide::from_wide(&buf));
            }
            Some(out)
        }
    }

    /// Puts file paths on the clipboard (`CF_HDROP`, so Explorer can paste them).
    pub fn set_files(&self, files: &[String]) -> bool {
        let header = std::mem::size_of::<DROPFILES>();
        let mut list: Vec<u16> = Vec::new();
        for f in files {
            list.extend(f.encode_utf16());
            list.push(0);
        }
        list.push(0);
        let df = DROPFILES { pFiles: header as u32, pt: POINT::default(), fNC: false.into(), fWide: true.into() };
        let mut bytes = vec![0u8; header + list.len() * 2];
        // SAFETY: DROPFILES is plain old data; we copy its bytes into the buffer header.
        unsafe { std::ptr::copy_nonoverlapping(&df as *const DROPFILES as *const u8, bytes.as_mut_ptr(), header) };
        for (i, c) in list.iter().enumerate() {
            bytes[header + i * 2..header + i * 2 + 2].copy_from_slice(&c.to_le_bytes());
        }
        self.set_bytes(CF_HDROP, &bytes)
    }
}

impl Drop for Opened {
    fn drop(&mut self) {
        // SAFETY: balances a successful OpenClipboard.
        unsafe {
            let _ = CloseClipboard();
        }
    }
}

/// True if `format` is currently on the clipboard.
pub fn has_format(format: u32) -> bool {
    // SAFETY: format probe has no preconditions.
    unsafe { IsClipboardFormatAvailable(format).is_ok() }
}

/// Registers (or looks up) a named clipboard format.
pub fn register_format(name: &str) -> u32 {
    let w = wide(name);
    // SAFETY: valid name.
    unsafe { RegisterClipboardFormatW(PCWSTR(w.as_ptr())) }
}

/// Changes whenever the clipboard content changes.
pub fn sequence_number() -> u32 {
    // SAFETY: no preconditions.
    unsafe { GetClipboardSequenceNumber() }
}

/// Starts delivering `WM_CLIPBOARDUPDATE` to `hwnd`.
pub fn add_listener(hwnd: HWND) -> bool {
    // SAFETY: valid window.
    unsafe { AddClipboardFormatListener(hwnd).is_ok() }
}

/// True when the source asked clipboard monitors to skip this content
/// (password managers, Windows "private" copies).
pub fn is_private_content() -> bool {
    if has_format(register_format("ExcludeClipboardContentFromMonitorProcessing")) || has_format(register_format("Clipboard Viewer Ignore")) {
        return true;
    }
    let can_include = register_format("CanIncludeInClipboardHistory");
    if has_format(can_include)
        && let Some(c) = Opened::open(None)
        && let Some(b) = c.get_bytes(can_include)
        && b.len() >= 4
        && u32::from_le_bytes([b[0], b[1], b[2], b[3]]) == 0
    {
        return true;
    }
    false
}

/// Image file name (e.g. `keepass.exe`) of the process that owns the clipboard.
pub fn owner_process_name() -> Option<String> {
    // SAFETY: plain queries; process handle closed below.
    unsafe {
        let hwnd = GetClipboardOwner().ok()?;
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        crate::process::image_name(pid)
    }
}

/// Replaces the clipboard contents with `text`.
pub fn set_text(owner: Option<HWND>, text: &str) -> bool {
    let Some(c) = Opened::open(owner) else { return false };
    c.empty() && c.set_text(text)
}

/// Returns the clipboard text, if any.
pub fn get_text(owner: Option<HWND>) -> Option<String> {
    if !has_format(CF_UNICODETEXT) {
        return None;
    }
    Opened::open(owner)?.get_text()
}
