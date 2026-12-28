// SPDX-License-Identifier: MIT
//! Hosting installed shell preview handlers (PDF, Office, …) out of process (prevhost surrogate) — shared by
//! LBF Glance and LBF Files.

use std::path::Path;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CLSCTX_LOCAL_SERVER, CLSIDFromString, CoCreateInstance, STGM_READ, STGM_SHARE_DENY_NONE};
use windows::Win32::UI::Shell::PropertiesSystem::{IInitializeWithFile, IInitializeWithStream};
use windows::Win32::UI::Shell::*;
use windows::core::{GUID, Interface, PCWSTR, w};

/// CLSID of the preview handler registered for `path`'s extension, if any.
pub fn handler_for(path: &Path) -> Option<GUID> {
    let ext = format!(".{}", path.extension()?.to_str()?);
    let wext = lbf_win::wide(&ext);
    let mut buf = [0u16; 64];
    let mut len = buf.len() as u32;
    // SAFETY: valid buffers; the IID string is the preview-handler shellex key.
    unsafe {
        AssocQueryStringW(
            ASSOCF_INIT_DEFAULTTOSTAR,
            ASSOCSTR_SHELLEXTENSION,
            PCWSTR(wext.as_ptr()),
            w!("{8895b1c6-b41f-4c1c-a562-0d564250836f}"),
            Some(windows::core::PWSTR(buf.as_mut_ptr())),
            &mut len,
        )
        .ok()
        .ok()?;
        CLSIDFromString(PCWSTR(buf.as_ptr())).ok()
    }
}

pub struct Hosted(IPreviewHandler);

impl Hosted {
    pub fn open(clsid: &GUID, path: &Path, parent: HWND, rect: RECT) -> Option<Hosted> {
        let wpath = lbf_win::wide::wide_path(path);
        // SAFETY: COM activation and initialization with local, valid arguments.
        unsafe {
            let ph: IPreviewHandler =
                CoCreateInstance(clsid, None, CLSCTX_LOCAL_SERVER).or_else(|_| CoCreateInstance(clsid, None, CLSCTX_INPROC_SERVER)).ok()?;
            let mut ok = false;
            if let Ok(i) = ph.cast::<IInitializeWithFile>() {
                ok = i.Initialize(PCWSTR(wpath.as_ptr()), STGM_READ.0).is_ok();
            }
            if !ok
                && let Ok(i) = ph.cast::<IInitializeWithStream>()
                && let Ok(stream) = SHCreateStreamOnFileEx(PCWSTR(wpath.as_ptr()), (STGM_READ | STGM_SHARE_DENY_NONE).0, 0, false, None)
            {
                ok = i.Initialize(&stream, STGM_READ.0).is_ok();
            }
            if !ok && let (Ok(i), Ok(item)) = (ph.cast::<IInitializeWithItem>(), SHCreateItemFromParsingName::<_, _, IShellItem>(PCWSTR(wpath.as_ptr()), None))
            {
                ok = i.Initialize(&item, STGM_READ.0).is_ok();
            }
            if !ok {
                return None;
            }
            ph.SetWindow(parent, &rect).ok()?;
            ph.DoPreview().ok()?;
            Some(Hosted(ph))
        }
    }

    pub fn set_rect(&self, r: RECT) {
        // SAFETY: valid interface.
        unsafe {
            let _ = self.0.SetRect(&r);
        }
    }
}

impl Drop for Hosted {
    fn drop(&mut self) {
        // SAFETY: valid interface.
        unsafe {
            let _ = self.0.Unload();
        }
        let _ = self.0.as_raw();
    }
}
