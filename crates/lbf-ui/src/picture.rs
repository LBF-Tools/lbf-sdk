// SPDX-License-Identifier: MIT
//! Pictures in windows of right-to-left languages.
//!
//! Such windows are mirrored, and Windows then draws most pictures as a mirror image. What really appears on the screen
//! (see `tests/mirror.rs`): `BitBlt` and `StretchBlt` mirror unless [`keep`] was called, `StretchDIBits` always does,
//! `AlphaBlend` never does, and image lists do unless they are created with [`IMAGE_LIST`].

use windows::Win32::Graphics::Gdi::{DC_LAYOUT, GetLayout, HDC, LAYOUT_BITMAPORIENTATIONPRESERVED, LAYOUT_RTL, SetLayout};
use windows::Win32::UI::Controls::{ILC_COLOR32, ILC_MIRROR, IMAGELIST_CREATION_FLAGS};

/// How to create an image list for photographs and thumbnails.
pub const IMAGE_LIST: IMAGELIST_CREATION_FLAGS = IMAGELIST_CREATION_FLAGS(ILC_COLOR32.0 | ILC_MIRROR.0);

/// `BitBlt` and `StretchBlt` to `dc` keep pictures the right way round from now on; positions stay mirrored.
pub fn keep(dc: HDC) {
    // SAFETY: only changes a setting of the device context.
    unsafe {
        let layout = GetLayout(dc);
        if layout != u32::MAX && layout & LAYOUT_RTL.0 != 0 {
            SetLayout(dc, DC_LAYOUT(layout | LAYOUT_BITMAPORIENTATIONPRESERVED.0));
        }
    }
}
