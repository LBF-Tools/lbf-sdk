// SPDX-License-Identifier: MIT
//! Scintilla 5.7 + Lexilla 5.6 (vendored, statically linked; HPND license, see
//! `vendor/*/License.txt`) with a thin Rust wrapper: create the control, send
//! messages, set lexers and styles.

pub mod languages;
pub mod msg;
pub mod style;

use std::ffi::{CString, c_char, c_void};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, HMENU, SendMessageW, WINDOW_EX_STYLE, WS_CHILD, WS_CLIPCHILDREN, WS_TABSTOP, WS_VISIBLE};
use windows::core::w;

unsafe extern "C" {
    fn Scintilla_RegisterClasses(hinstance: *mut c_void) -> i32;
    fn lbf_create_lexer(name: *const c_char) -> *mut c_void;
}

/// Registers the `Scintilla` window class (once per process).
pub fn register() -> bool {
    static ONCE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ONCE.get_or_init(|| {
        // SAFETY: registers window classes for our module instance.
        unsafe { GetModuleHandleW(None).map(|h| Scintilla_RegisterClasses(h.0) != 0).unwrap_or(false) }
    })
}

/// A Scintilla editor control.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Editor(pub HWND);

impl Editor {
    /// Creates an editor as a child of `parent`.
    pub fn create(parent: HWND, id: u16) -> Option<Editor> {
        if !register() {
            return None;
        }
        // SAFETY: standard child creation of a registered class.
        let hwnd = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("Scintilla"),
                w!(""),
                WS_CHILD | WS_VISIBLE | WS_TABSTOP | WS_CLIPCHILDREN,
                0,
                0,
                10,
                10,
                Some(parent),
                Some(HMENU(id as usize as *mut _)),
                GetModuleHandleW(None).ok().map(|h| h.into()),
                None,
            )
            .ok()?
        };
        let e = Editor(hwnd);
        e.send(msg::SCI_SETCODEPAGE, msg::SC_CP_UTF8, 0);
        Some(e)
    }

    /// Sends a Scintilla message.
    pub fn send(&self, m: u32, w: usize, l: isize) -> isize {
        // SAFETY: message to our own control; pointer arguments are the caller's responsibility
        // and only passed through the typed helpers below.
        unsafe { SendMessageW(self.0, m, Some(WPARAM(w)), Some(LPARAM(l))).0 }
    }

    /// Sends a message with a NUL-terminated UTF-8 string as `LPARAM`.
    pub fn send_str(&self, m: u32, w: usize, s: &str) -> isize {
        let c = CString::new(s.replace('\0', "")).unwrap_or_default();
        self.send(m, w, c.as_ptr() as isize)
    }

    pub fn set_text(&self, s: &str) {
        self.send_str(msg::SCI_SETTEXT, 0, s);
    }

    /// Whole document as UTF-8.
    pub fn text(&self) -> String {
        let len = self.send(msg::SCI_GETLENGTH, 0, 0).max(0) as usize;
        let mut buf = vec![0u8; len + 1];
        self.send(msg::SCI_GETTEXT, len + 1, buf.as_mut_ptr() as isize);
        buf.truncate(len);
        String::from_utf8(buf).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned())
    }

    /// Selected text as UTF-8.
    pub fn selected_text(&self) -> String {
        let n = self.send(msg::SCI_GETSELTEXT, 0, 0).max(0) as usize;
        let mut buf = vec![0u8; n + 1];
        self.send(msg::SCI_GETSELTEXT, 0, buf.as_mut_ptr() as isize);
        buf.truncate(n);
        String::from_utf8_lossy(&buf).into_owned()
    }

    /// Sets a Lexilla lexer by name (`cpp`, `python`, `rust`, `json`, ...). `None` = plain text.
    pub fn set_lexer(&self, name: Option<&str>) -> bool {
        let ptr = match name {
            Some(n) => {
                let c = CString::new(n).unwrap_or_default();
                // SAFETY: returns a new ILexer5* owned by Scintilla after SCI_SETILEXER, or null.
                unsafe { lbf_create_lexer(c.as_ptr()) }
            }
            None => std::ptr::null_mut(),
        };
        self.send(msg::SCI_SETILEXER, 0, ptr as isize);
        name.is_none() || !ptr.is_null()
    }

    pub fn set_keywords(&self, set: usize, words: &str) {
        self.send_str(msg::SCI_SETKEYWORDS, set, words);
    }

    pub fn style_fore(&self, style: usize, bgr: u32) {
        self.send(msg::SCI_STYLESETFORE, style, bgr as isize);
    }
    pub fn style_back(&self, style: usize, bgr: u32) {
        self.send(msg::SCI_STYLESETBACK, style, bgr as isize);
    }
    pub fn style_bold(&self, style: usize, on: bool) {
        self.send(msg::SCI_STYLESETBOLD, style, on as isize);
    }
    pub fn style_italic(&self, style: usize, on: bool) {
        self.send(msg::SCI_STYLESETITALIC, style, on as isize);
    }
}
