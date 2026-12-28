// SPDX-License-Identifier: MIT
//! Extracting file-system paths from shell data objects.

use std::path::PathBuf;
use windows::Win32::System::Com::{DVASPECT_CONTENT, FORMATETC, IDataObject, TYMED_HGLOBAL};
use windows::Win32::System::Memory::{GlobalLock, GlobalUnlock};
use windows::Win32::System::Ole::ReleaseStgMedium;
use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};

const CF_HDROP: u16 = 15;

/// Returns the file-system paths in `obj` (`CF_HDROP`), up to `limit`.
pub fn paths(obj: &IDataObject, limit: usize) -> Vec<PathBuf> {
    let fmt = FORMATETC { cfFormat: CF_HDROP, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 };
    let mut out = Vec::new();
    // SAFETY: GetData returns an STGMEDIUM we release; the HGLOBAL is locked while read.
    unsafe {
        let Ok(mut medium) = obj.GetData(&fmt) else {
            return out;
        };
        let hg = medium.u.hGlobal;
        let p = GlobalLock(hg);
        if !p.is_null() {
            let hdrop = HDROP(p);
            let n = DragQueryFileW(hdrop, u32::MAX, None) as usize;
            for i in 0..n.min(limit) {
                let len = DragQueryFileW(hdrop, i as u32, None);
                let mut buf = vec![0u16; len as usize + 1];
                DragQueryFileW(hdrop, i as u32, Some(&mut buf));
                out.push(PathBuf::from(lbf_win::from_wide(&buf)));
            }
            let _ = GlobalUnlock(hg);
        }
        ReleaseStgMedium(&mut medium);
    }
    out
}
