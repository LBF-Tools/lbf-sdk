// SPDX-License-Identifier: MIT
//! Minimal layout helpers. Coordinates are physical pixels; inputs in
//! "logical" pixels (96-DPI units) are scaled with [`scale`].

use crate::controls::Ctl;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub fn new(x: i32, y: i32, w: i32, h: i32) -> Rect {
        Rect { x, y, w, h }
    }
    pub fn right(&self) -> i32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> i32 {
        self.y + self.h
    }
}

/// Scales a 96-DPI length to `dpi`.
pub fn scale(v: i32, dpi: u32) -> i32 {
    (v as i64 * dpi as i64 / 96) as i32
}

/// Left-to-right flow of controls in rows. In RTL processes the OS mirrors the
/// coordinates, so the same code produces a right-to-left layout.
pub struct Flow {
    pub dpi: u32,
    pub left: i32,
    pub x: i32,
    pub y: i32,
    pub right: i32,
    pub row_h: i32,
    pub gap: i32,
}

impl Flow {
    /// `area` in physical pixels; `margin` and `gap` in logical pixels.
    pub fn new(area: Rect, dpi: u32, margin: i32, gap: i32) -> Flow {
        let m = scale(margin, dpi);
        Flow { dpi, left: area.x + m, x: area.x + m, y: area.y + m, right: area.right() - m, row_h: 0, gap: scale(gap, dpi) }
    }

    pub fn s(&self, v: i32) -> i32 {
        scale(v, self.dpi)
    }

    /// Standard control height (logical 28 px at 96 DPI ≈ Windows 11 buttons).
    pub fn line_h(&self) -> i32 {
        self.s(28)
    }

    /// Places `ctl` at the cursor with physical width `w` and height `h`.
    pub fn place(&mut self, ctl: &Ctl, w: i32, h: i32) -> Rect {
        let r = Rect::new(self.x, self.y, w, h);
        ctl.set_rect(r);
        self.x += w + self.gap;
        self.row_h = self.row_h.max(h);
        r
    }

    /// Places a single-line edit: native edits draw text at the top, so use a
    /// text-sized height and centre it vertically within the row.
    pub fn place_edit(&mut self, ctl: &Ctl, w: i32) -> Rect {
        let lh = self.line_h();
        let eh = self.s(24);
        let r = Rect::new(self.x, self.y + (lh - eh) / 2, w, eh);
        ctl.set_rect(r);
        // An edit created tiny (10 px) with text in it stays scrolled to its end after growing: re-apply the selection
        // from the start so the text shows from its beginning when it fits.
        // SAFETY: plain edit-control messages to our own child.
        unsafe {
            use windows::Win32::Foundation::{LPARAM, WPARAM};
            use windows::Win32::UI::WindowsAndMessaging::SendMessageW;
            const EM_GETSEL: u32 = 0x00B0;
            const EM_SETSEL: u32 = 0x00B1;
            let (mut a, mut b) = (0u32, 0u32);
            SendMessageW(ctl.0, EM_GETSEL, Some(WPARAM(&mut a as *mut u32 as usize)), Some(LPARAM(&mut b as *mut u32 as isize)));
            SendMessageW(ctl.0, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(0)));
            SendMessageW(ctl.0, EM_SETSEL, Some(WPARAM(a as usize)), Some(LPARAM(b as isize)));
        }
        self.x += w + self.gap;
        self.row_h = self.row_h.max(lh);
        r
    }

    /// Places a control sized to its text plus padding.
    pub fn place_auto(&mut self, ctl: &Ctl) -> Rect {
        let w = ctl.preferred_width() + self.s(24);
        let h = self.line_h();
        self.place(ctl, w, h)
    }

    /// Places `ctl` taking the rest of the row.
    pub fn place_fill(&mut self, ctl: &Ctl, h: i32) -> Rect {
        let w = (self.right - self.x).max(self.s(20));
        self.place(ctl, w, h)
    }

    /// Remaining width on the current row.
    pub fn remaining(&self) -> i32 {
        self.right - self.x
    }

    /// Moves to the next row.
    pub fn newline(&mut self) {
        self.y += self.row_h + self.gap;
        self.x = self.left;
        self.row_h = 0;
    }

    /// Adds vertical space (logical px).
    pub fn space(&mut self, v: i32) {
        self.y += self.s(v);
    }
}
