// SPDX-License-Identifier: MIT
//! The UI font (system message font) per DPI, cached for the process lifetime.

use std::cell::RefCell;
use std::collections::HashMap;
use windows::Win32::Graphics::Gdi::{CreateFontIndirectW, FW_SEMIBOLD, HFONT, LOGFONTW};
use windows::Win32::UI::HiDpi::SystemParametersInfoForDpi;
use windows::Win32::UI::WindowsAndMessaging::{NONCLIENTMETRICSW, SPI_GETNONCLIENTMETRICS};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FontKind {
    Normal,
    Bold,
    Heading,
    Mono,
}

thread_local! {
    static CACHE: RefCell<HashMap<(u32, FontKind), HFONT>> = RefCell::new(HashMap::new());
}

fn message_font(dpi: u32) -> LOGFONTW {
    let mut ncm = NONCLIENTMETRICSW { cbSize: std::mem::size_of::<NONCLIENTMETRICSW>() as u32, ..Default::default() };
    // SAFETY: ncm is a valid, correctly sized out-buffer.
    unsafe {
        let _ = SystemParametersInfoForDpi(SPI_GETNONCLIENTMETRICS.0, ncm.cbSize, Some(&mut ncm as *mut _ as *mut _), 0, dpi);
    }
    ncm.lfMessageFont
}

fn set_face(lf: &mut LOGFONTW, face: &str) {
    lf.lfFaceName = [0; 32];
    for (i, c) in face.encode_utf16().take(31).enumerate() {
        lf.lfFaceName[i] = c;
    }
}

/// Returns the UI font for `dpi`.
pub fn get(dpi: u32, kind: FontKind) -> HFONT {
    CACHE.with(|c| {
        *c.borrow_mut().entry((dpi, kind)).or_insert_with(|| {
            let mut lf = message_font(dpi);
            match kind {
                FontKind::Normal => {}
                FontKind::Bold => lf.lfWeight = FW_SEMIBOLD.0 as i32,
                FontKind::Heading => {
                    lf.lfWeight = FW_SEMIBOLD.0 as i32;
                    lf.lfHeight = lf.lfHeight * 4 / 3;
                }
                FontKind::Mono => set_face(&mut lf, "Consolas"),
            }
            // SAFETY: lf is a valid LOGFONTW.
            unsafe { CreateFontIndirectW(&lf) }
        })
    })
}
