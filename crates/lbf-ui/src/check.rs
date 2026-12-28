// SPDX-License-Identifier: MIT
//! Dark-mode check boxes and radio buttons.
//!
//! Themed check boxes ignore `WM_CTLCOLORBTN` text colors, so in dark mode their labels came out black on
//! near-black. This subclass keeps the real `BUTTON` control (keyboard, UI Automation, BM_* messages,
//! mnemonic handling all stay native) and only replaces its painting while the UI is dark: the glyph comes
//! from the `DarkMode_Explorer` visual style, the label is drawn with the colors the parent hands out in
//! `WM_CTLCOLORBTN`. In light mode every message goes straight to the control.

use crate::theme;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, DT_CALCRECT, DT_HIDEPREFIX, DT_LEFT, DT_RTLREADING, DT_SINGLELINE, DT_VCENTER, DT_WORDBREAK, DrawFocusRect, DrawTextW, EndPaint, FillRect,
    GetLayout, GetTextColor, HBRUSH, HDC, HFONT, HGDIOBJ, InvalidateRect, PAINTSTRUCT, SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
};
use windows::Win32::UI::Controls::{CloseThemeData, DrawThemeBackground, GetThemePartSize, OpenThemeData, TS_DRAW};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetFocus, IsWindowEnabled};
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

const SUBCLASS_ID: usize = 0x4C44;
const WM_MOUSELEAVE: u32 = 0x02A3;
const BM_GETCHECK: u32 = 0x00F0;
const BM_SETCHECK: u32 = 0x00F1;
const BM_GETSTATE: u32 = 0x00F2;
const BM_SETSTATE: u32 = 0x00F3;
const BM_SETSTYLE: u32 = 0x00F4;
const BM_CLICK: u32 = 0x00F5;
const BST_PUSHED: usize = 0x0004;
const BST_HOT: usize = 0x0200;
const BP_RADIOBUTTON: i32 = 2;
const BP_CHECKBOX: i32 = 3;
const BS_MULTILINE: u32 = 0x2000;
const UISF_HIDEFOCUS: usize = 0x1;
const UISF_HIDEACCEL: usize = 0x2;

/// True for `BS_RADIOBUTTON` / `BS_AUTORADIOBUTTON`.
pub(crate) fn is_radio(style: u32) -> bool {
    matches!(style & 0xF, 4 | 9)
}

/// Theme state index for a check box or radio button (`CBS_*` / `RBS_*`).
pub(crate) fn state_index(radio: bool, check: usize, enabled: bool, pressed: bool, hot: bool) -> i32 {
    let base = match (radio, check) {
        (_, 0) => 1,
        (true, _) | (false, 1) => 5,
        (false, _) => 9, // indeterminate
    };
    base + if !enabled {
        3
    } else if pressed {
        2
    } else if hot {
        1
    } else {
        0
    }
}

/// Installs the painting subclass (idempotent).
pub(crate) fn install(hwnd: HWND) {
    // SAFETY: same id + proc just refreshes an existing subclass.
    unsafe {
        let _ = SetWindowSubclass(hwnd, Some(subclass), SUBCLASS_ID, 0);
    }
}

unsafe extern "system" fn subclass(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _id: usize, _data: usize) -> LRESULT {
    // SAFETY: standard subclass procedure; all calls target our own control.
    unsafe {
        if msg == WM_NCDESTROY {
            let _ = RemoveWindowSubclass(hwnd, Some(subclass), SUBCLASS_ID);
            return DefSubclassProc(hwnd, msg, wp, lp);
        }
        if !theme::is_dark() {
            return DefSubclassProc(hwnd, msg, wp, lp);
        }
        match msg {
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let hdc = BeginPaint(hwnd, &mut ps);
                paint(hwnd, hdc);
                let _ = EndPaint(hwnd, &ps);
                LRESULT(0)
            }
            WM_PRINTCLIENT => {
                paint(hwnd, HDC(wp.0 as *mut _));
                LRESULT(0)
            }
            WM_ERASEBKGND => LRESULT(1),
            // State changes the control would otherwise paint itself (classic code paths draw outside WM_PAINT).
            BM_SETCHECK | BM_SETSTATE | BM_SETSTYLE | BM_CLICK | WM_SETFOCUS | WM_KILLFOCUS | WM_ENABLE | WM_SETTEXT | WM_UPDATEUISTATE | WM_MOUSEMOVE
            | WM_MOUSELEAVE | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_LBUTTONDBLCLK | WM_CAPTURECHANGED | WM_KEYDOWN | WM_KEYUP => {
                let r = DefSubclassProc(hwnd, msg, wp, lp);
                let _ = InvalidateRect(Some(hwnd), None, false);
                r
            }
            _ => DefSubclassProc(hwnd, msg, wp, lp),
        }
    }
}

unsafe fn paint(hwnd: HWND, hdc: HDC) {
    // SAFETY: hdc is valid for the duration of the paint; every GDI object selected is restored.
    unsafe {
        let mut rc = RECT::default();
        let _ = GetClientRect(hwnd, &mut rc);
        let parent = GetParent(hwnd).unwrap_or_default();
        // The parent's WM_CTLCOLORBTN gives the background brush and sets the text color (custom colors too).
        let brush = HBRUSH(SendMessageW(parent, WM_CTLCOLORBTN, Some(WPARAM(hdc.0 as usize)), Some(LPARAM(hwnd.0 as isize))).0 as *mut _);
        let brush = if brush.is_invalid() { theme::bg_brush() } else { brush };
        FillRect(hdc, &rc, brush);
        let enabled = IsWindowEnabled(hwnd).as_bool();
        let text_color = if enabled { GetTextColor(hdc) } else { theme::color(theme::TextColor::Muted) };

        let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
        let radio = is_radio(style);
        let check = SendMessageW(hwnd, BM_GETCHECK, None, None).0 as usize;
        let st = SendMessageW(hwnd, BM_GETSTATE, None, None).0 as usize;
        let part = if radio { BP_RADIOBUTTON } else { BP_CHECKBOX };
        let state = state_index(radio, check, enabled, st & BST_PUSHED != 0, st & BST_HOT != 0);
        let dpi = GetDpiForWindow(hwnd).max(96) as i32;

        let th = OpenThemeData(Some(hwnd), w!("Button"));
        let mut glyph = (13 * dpi / 96, 13 * dpi / 96);
        if !th.is_invalid()
            && let Ok(sz) = GetThemePartSize(th, Some(hdc), part, state, None, TS_DRAW)
        {
            glyph = (sz.cx, sz.cy);
        }
        let gy = rc.top + (rc.bottom - rc.top - glyph.1) / 2;
        let grc = RECT { left: rc.left, top: gy, right: rc.left + glyph.0, bottom: gy + glyph.1 };
        if !th.is_invalid() {
            let _ = DrawThemeBackground(th, hdc, part, state, &grc, None);
            let _ = CloseThemeData(th);
        }

        let len = GetWindowTextLengthW(hwnd).max(0) as usize;
        let mut text = vec![0u16; len + 1];
        let n = GetWindowTextW(hwnd, &mut text) as usize;
        text.truncate(n);
        if text.is_empty() {
            return;
        }
        let font = HFONT(SendMessageW(hwnd, WM_GETFONT, None, None).0 as *mut _);
        let old = (!font.is_invalid()).then(|| SelectObject(hdc, HGDIOBJ(font.0)));
        SetBkMode(hdc, TRANSPARENT);
        SetTextColor(hdc, text_color);
        let ui = SendMessageW(hwnd, WM_QUERYUISTATE, None, None).0 as usize;
        let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        let mut flags = DT_LEFT;
        if ui & UISF_HIDEACCEL != 0 {
            flags |= DT_HIDEPREFIX;
        }
        // A mirrored DC already lays text out right-to-left; adding DT_RTLREADING there flips it back.
        if ex & WS_EX_RTLREADING.0 != 0 && GetLayout(hdc) & 1 == 0 {
            flags |= DT_RTLREADING;
        }
        let gap = 4 * dpi / 96;
        let mut trc = RECT { left: grc.right + gap, top: rc.top, right: rc.right, bottom: rc.bottom };
        // Measure first so the focus rectangle hugs the text.
        let mut calc = trc;
        if style & BS_MULTILINE != 0 {
            DrawTextW(hdc, &mut text.clone(), &mut calc, flags | DT_WORDBREAK | DT_CALCRECT);
            let h = calc.bottom - calc.top;
            trc.top = rc.top + (rc.bottom - rc.top - h).max(0) / 2;
            trc.bottom = trc.top + h;
            DrawTextW(hdc, &mut text.clone(), &mut trc, flags | DT_WORDBREAK);
        } else {
            DrawTextW(hdc, &mut text.clone(), &mut calc, flags | DT_SINGLELINE | DT_CALCRECT);
            DrawTextW(hdc, &mut text.clone(), &mut trc, flags | DT_SINGLELINE | DT_VCENTER);
            let h = calc.bottom - calc.top;
            calc.top = rc.top + (rc.bottom - rc.top - h) / 2;
            calc.bottom = calc.top + h;
        }
        if GetFocus() == hwnd && ui & UISF_HIDEFOCUS == 0 {
            let f = RECT { left: calc.left - 1, top: calc.top.max(rc.top), right: (calc.right + 1).min(rc.right), bottom: calc.bottom.min(rc.bottom) };
            let _ = DrawFocusRect(hdc, &f);
        }
        if let Some(o) = old {
            SelectObject(hdc, o);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn states() {
        assert_eq!(state_index(false, 0, true, false, false), 1); // CBS_UNCHECKEDNORMAL
        assert_eq!(state_index(false, 0, true, false, true), 2); // hot
        assert_eq!(state_index(false, 1, true, true, true), 7); // CBS_CHECKEDPRESSED
        assert_eq!(state_index(false, 1, false, false, false), 8); // CBS_CHECKEDDISABLED
        assert_eq!(state_index(false, 2, true, false, false), 9); // CBS_MIXEDNORMAL
        assert_eq!(state_index(true, 1, true, false, false), 5); // RBS_CHECKEDNORMAL
        assert_eq!(state_index(true, 2, true, false, false), 5); // radios have no mixed state
        assert!(is_radio(9) && is_radio(4) && !is_radio(3));
    }
}
