// SPDX-License-Identifier: MIT
//! Report-mode ListView wrapper with dark-mode support and per-row colors.

use crate::controls::{Ctl, create};
use crate::theme::{self, TextColor};
use crate::window::Win;
use lbf_win::{from_wide, wide};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::SetTextColor;
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{SendMessageW, WM_NOTIFY};
use windows::core::{PCWSTR, PWSTR};

/// A report-style list view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ListView(pub HWND);

fn send(h: HWND, msg: u32, w: usize, l: isize) -> isize {
    // SAFETY: list-view messages with valid arguments supplied by callers below.
    unsafe { SendMessageW(h, msg, Some(WPARAM(w)), Some(LPARAM(l))).0 }
}

/// Column alignment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Start,
    End,
}

impl ListView {
    pub fn create(parent: Win, id: u16) -> ListView {
        // LVS_REPORT | LVS_SHOWSELALWAYS
        let c = create(parent, "SysListView32", "", windows::Win32::UI::WindowsAndMessaging::WS_TABSTOP.0 | 0x1 | 0x8, 0x200 /*WS_EX_CLIENTEDGE*/, id);
        let lv = ListView(c.0);
        let ex = LVS_EX_FULLROWSELECT | LVS_EX_DOUBLEBUFFER | LVS_EX_LABELTIP | LVS_EX_INFOTIP;
        send(lv.0, LVM_SETEXTENDEDLISTVIEWSTYLE, ex as usize, ex as isize);
        // SAFETY: subclass with a static proc; removed automatically when the control is destroyed.
        unsafe {
            let _ = SetWindowSubclass(lv.0, Some(subclass), 0x4C42, 0);
        }
        lv.apply_theme();
        lv
    }

    /// A virtual (owner-data) report list: rows are not stored; the parent answers
    /// `LVN_GETDISPINFOW` (see [`ListView::fill_dispinfo`]) for visible rows only — millions of rows cost nothing.
    pub fn create_virtual(parent: Win, id: u16) -> ListView {
        // LVS_REPORT | LVS_SHOWSELALWAYS | LVS_OWNERDATA
        let c = create(parent, "SysListView32", "", windows::Win32::UI::WindowsAndMessaging::WS_TABSTOP.0 | 0x1 | 0x8 | 0x1000, 0x200, id);
        let lv = ListView(c.0);
        let ex = LVS_EX_FULLROWSELECT | LVS_EX_DOUBLEBUFFER | LVS_EX_LABELTIP;
        send(lv.0, LVM_SETEXTENDEDLISTVIEWSTYLE, ex as usize, ex as isize);
        // SAFETY: subclass with a static proc; removed automatically when the control is destroyed.
        unsafe {
            let _ = SetWindowSubclass(lv.0, Some(subclass), 0x4C42, 0);
        }
        lv.apply_theme();
        lv
    }

    /// Sets the row count of a virtual list (keeps scroll position).
    pub fn set_item_count(&self, n: usize) {
        send(self.0, LVM_SETITEMCOUNT, n, (LVSICF_NOINVALIDATEALL | LVSICF_NOSCROLL) as isize);
        // SAFETY: repaint our own control.
        unsafe {
            let _ = windows::Win32::Graphics::Gdi::InvalidateRect(Some(self.0), None, false);
        }
    }

    /// Answers `LVN_GETDISPINFOW` for a virtual list: `text(row, column)` supplies the cell.
    pub fn fill_dispinfo(lparam: LPARAM, text: impl Fn(usize, i32) -> String) {
        // SAFETY: lparam is the NMLVDISPINFOW of the notification being handled.
        unsafe {
            let di = &mut *(lparam.0 as *mut NMLVDISPINFOW);
            if di.item.mask.0 & LVIF_TEXT.0 != 0 && !di.item.pszText.is_null() && di.item.cchTextMax > 0 {
                let s = text(di.item.iItem as usize, di.item.iSubItem);
                let max = di.item.cchTextMax as usize - 1;
                let mut n = 0;
                for u in s.encode_utf16().take(max) {
                    *di.item.pszText.0.add(n) = u;
                    n += 1;
                }
                *di.item.pszText.0.add(n) = 0;
            }
        }
    }

    pub fn ctl(&self) -> Ctl {
        Ctl(self.0)
    }

    /// Applies light/dark colors (called on creation and theme change).
    pub fn apply_theme(&self) {
        let p = theme::palette();
        send(self.0, LVM_SETBKCOLOR, 0, p.bg.0 as isize);
        send(self.0, LVM_SETTEXTBKCOLOR, 0, p.bg.0 as isize);
        send(self.0, LVM_SETTEXTCOLOR, 0, p.fg.0 as isize);
        let header = HWND(send(self.0, LVM_GETHEADER, 0, 0) as *mut _);
        let app = wide(if theme::is_dark() { "DarkMode_ItemsView" } else { "ItemsView" });
        // SAFETY: theme strings live across the calls.
        unsafe {
            let _ = SetWindowTheme(header, PCWSTR(app.as_ptr()), PCWSTR::null());
            let lvapp = wide(if theme::is_dark() { "DarkMode_Explorer" } else { "Explorer" });
            let _ = SetWindowTheme(self.0, PCWSTR(lvapp.as_ptr()), PCWSTR::null());
        }
    }

    /// Replaces all columns: `(title, width_px, align)`.
    pub fn set_columns(&self, cols: &[(String, i32, Align)]) {
        while send(self.0, LVM_DELETECOLUMN, 0, 0) != 0 {}
        for (i, (title, width, align)) in cols.iter().enumerate() {
            let mut t = wide(title);
            let col = LVCOLUMNW {
                mask: LVCF_TEXT | LVCF_WIDTH | LVCF_FMT | LVCF_SUBITEM,
                fmt: if *align == Align::End { LVCFMT_RIGHT } else { LVCFMT_LEFT },
                cx: *width,
                pszText: PWSTR(t.as_mut_ptr()),
                iSubItem: i as i32,
                ..Default::default()
            };
            send(self.0, LVM_INSERTCOLUMNW, i, &col as *const _ as isize);
        }
    }

    pub fn column_count(&self) -> i32 {
        let header = HWND(send(self.0, LVM_GETHEADER, 0, 0) as *mut _);
        send(header, HDM_GETITEMCOUNT, 0, 0) as i32
    }

    pub fn set_column_width(&self, col: i32, width: i32) {
        send(self.0, LVM_SETCOLUMNWIDTH, col as usize, width as isize);
    }

    pub fn column_width(&self, col: i32) -> i32 {
        send(self.0, LVM_GETCOLUMNWIDTH, col as usize, 0) as i32
    }

    /// Appends a row; returns its index.
    pub fn push_row(&self, cells: &[&str]) -> i32 {
        let mut first = wide(cells.first().copied().unwrap_or(""));
        let item = LVITEMW { mask: LVIF_TEXT | LVIF_PARAM, iItem: i32::MAX, pszText: PWSTR(first.as_mut_ptr()), lParam: LPARAM(0), ..Default::default() };
        let row = send(self.0, LVM_INSERTITEMW, 0, &item as *const _ as isize) as i32;
        for (c, text) in cells.iter().enumerate().skip(1) {
            self.set_cell(row, c as i32, text);
        }
        row
    }

    pub fn set_cell(&self, row: i32, col: i32, text: &str) {
        let mut t = wide(text);
        let item = LVITEMW { mask: LVIF_TEXT, iItem: row, iSubItem: col, pszText: PWSTR(t.as_mut_ptr()), ..Default::default() };
        send(self.0, LVM_SETITEMTEXTW, row as usize, &item as *const _ as isize);
    }

    pub fn cell(&self, row: i32, col: i32) -> String {
        let mut buf = vec![0u16; 1024];
        let item = LVITEMW { iSubItem: col, pszText: PWSTR(buf.as_mut_ptr()), cchTextMax: buf.len() as i32, ..Default::default() };
        send(self.0, LVM_GETITEMTEXTW, row as usize, &item as *const _ as isize);
        from_wide(&buf)
    }

    pub fn row_count(&self) -> i32 {
        send(self.0, LVM_GETITEMCOUNT, 0, 0) as i32
    }

    pub fn clear(&self) {
        send(self.0, LVM_DELETEALLITEMS, 0, 0);
    }

    pub fn delete_row(&self, row: i32) {
        send(self.0, LVM_DELETEITEM, row as usize, 0);
    }

    /// Selected row indices.
    pub fn selected(&self) -> Vec<i32> {
        let mut v = Vec::new();
        let mut i = -1isize;
        loop {
            i = send(self.0, LVM_GETNEXTITEM, i as usize, LVNI_SELECTED as isize);
            if i < 0 {
                break;
            }
            v.push(i as i32);
        }
        v
    }

    /// Selects (and focuses) exactly one row and scrolls it into view.
    pub fn select_only(&self, row: i32) {
        let clear =
            LVITEMW { stateMask: LIST_VIEW_ITEM_STATE_FLAGS(LVIS_SELECTED.0 | LVIS_FOCUSED.0), state: LIST_VIEW_ITEM_STATE_FLAGS(0), ..Default::default() };
        send(self.0, LVM_SETITEMSTATE, usize::MAX, &clear as *const _ as isize);
        let set = LVITEMW {
            stateMask: LIST_VIEW_ITEM_STATE_FLAGS(LVIS_SELECTED.0 | LVIS_FOCUSED.0),
            state: LIST_VIEW_ITEM_STATE_FLAGS(LVIS_SELECTED.0 | LVIS_FOCUSED.0),
            ..Default::default()
        };
        send(self.0, LVM_SETITEMSTATE, row as usize, &set as *const _ as isize);
        send(self.0, LVM_ENSUREVISIBLE, row as usize, 0);
    }

    pub fn select_all(&self) {
        let set = LVITEMW { stateMask: LVIS_SELECTED, state: LVIS_SELECTED, ..Default::default() };
        send(self.0, LVM_SETITEMSTATE, usize::MAX, &set as *const _ as isize);
    }

    /// Stores a semantic color for a row (used by [`ListView::custom_draw`]).
    pub fn set_row_color(&self, row: i32, color: TextColor) {
        let item = LVITEMW { mask: LVIF_PARAM, iItem: row, lParam: LPARAM(color as isize), ..Default::default() };
        send(self.0, LVM_SETITEMW, 0, &item as *const _ as isize);
        send(self.0, LVM_REDRAWITEMS, row as usize, row as isize);
    }

    /// Handles `NM_CUSTOMDRAW` for this list: colors `col` (or the whole row if `None`)
    /// with the row's stored color. Call from `Handler::on_notify`.
    fn is_selected(&self, row: i32) -> bool {
        // SAFETY: plain query of our own control.
        unsafe { SendMessageW(self.0, LVM_GETITEMSTATE, Some(WPARAM(row as usize)), Some(LPARAM(LVIS_SELECTED.0 as isize))).0 != 0 }
    }

    pub fn custom_draw(&self, lparam: LPARAM, col: Option<i32>) -> LRESULT {
        // SAFETY: NM_CUSTOMDRAW from a list view carries NMLVCUSTOMDRAW.
        let cd = unsafe { &mut *(lparam.0 as *mut NMLVCUSTOMDRAW) };
        let stage = cd.nmcd.dwDrawStage;
        if stage == CDDS_PREPAINT {
            return LRESULT(CDRF_NOTIFYITEMDRAW as isize);
        }
        if stage == CDDS_ITEMPREPAINT {
            // With the keyboard somewhere else (a search box above the list), Windows shows the selected row of a dark list
            // in a grey that is hardly different from the rest.
            // SAFETY: plain queries of our own control.
            let away = theme::is_dark() && unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetFocus() } != self.0;
            if away && self.is_selected(cd.nmcd.dwItemSpec as i32) {
                cd.nmcd.uItemState = NMCUSTOMDRAW_DRAW_STATE_FLAGS(cd.nmcd.uItemState.0 & !CDIS_SELECTED.0);
                cd.clrTextBk = windows::Win32::Foundation::COLORREF(0x0070_4A20);
            }
            if col.is_some() {
                return LRESULT(CDRF_NOTIFYSUBITEMDRAW as isize);
            }
            let c = TextColor::from_u8(cd.nmcd.lItemlParam.0 as u8);
            cd.clrText = theme::color(c);
            return LRESULT(CDRF_NEWFONT as isize);
        }
        if stage.0 == (CDDS_ITEMPREPAINT.0 | CDDS_SUBITEM.0) {
            let c = if Some(cd.iSubItem) == col { TextColor::from_u8(cd.nmcd.lItemlParam.0 as u8) } else { TextColor::Normal };
            cd.clrText = theme::color(c);
            return LRESULT(CDRF_NEWFONT as isize);
        }
        LRESULT(CDRF_DODEFAULT as isize)
    }
}

/// Subclass: colors the header text in dark mode (header notifications go to the list view).
unsafe extern "system" fn subclass(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM, _id: usize, _data: usize) -> LRESULT {
    // SAFETY: standard subclass procedure contract; NMHDR/NMCUSTOMDRAW pointers per WM_NOTIFY.
    unsafe {
        if msg == WM_NOTIFY && theme::is_dark() {
            let nm = &*(lparam.0 as *const NMHDR);
            if nm.code == NM_CUSTOMDRAW {
                let cd = &mut *(lparam.0 as *mut NMCUSTOMDRAW);
                if cd.dwDrawStage == CDDS_PREPAINT {
                    return LRESULT(CDRF_NOTIFYITEMDRAW as isize);
                }
                if cd.dwDrawStage == CDDS_ITEMPREPAINT {
                    SetTextColor(cd.hdc, theme::palette().fg);
                    return LRESULT(CDRF_DODEFAULT as isize);
                }
            }
        }
        DefSubclassProc(hwnd, msg, wparam, lparam)
    }
}

impl ListView {
    /// Hides the column header (`LVS_NOCOLUMNHEADER`), e.g. for single-list popups.
    pub fn hide_header(&self) {
        use windows::Win32::UI::WindowsAndMessaging::{GWL_STYLE, GetWindowLongW, SetWindowLongW};
        // SAFETY: style change on our own control.
        unsafe {
            let s = GetWindowLongW(self.0, GWL_STYLE);
            SetWindowLongW(self.0, GWL_STYLE, s | 0x4000);
        }
    }
}
