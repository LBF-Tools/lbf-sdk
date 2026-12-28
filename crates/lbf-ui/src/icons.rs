// SPDX-License-Identifier: MIT
//! Symbol buttons (◀ ▶ ▲ ⟳ ☰ 🔍, B I U…) that screen readers can name: the button's text is the real name ("Back
//! (Alt+Left)") and the symbol is drawn as its icon. A tooltip shows the same name.

use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Controls::{TOOLTIPS_CLASSW, TTF_IDISHWND, TTF_SUBCLASS, TTM_ADDTOOLW, TTM_SETMAXTIPWIDTH, TTTOOLINFOW};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, PWSTR};

/// How a symbol is drawn (letters such as B, I, U show the formatting they stand for).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
}

/// A transparent icon with `symbol` drawn in colour `fg` (anti-aliased, alpha from the glyph's coverage).
pub fn symbol_icon(symbol: &str, size: i32, fg: COLORREF, style: Style) -> Option<HICON> {
    // SAFETY: GDI objects are created and released here; the icon copies the bitmaps.
    unsafe {
        let screen = GetDC(None);
        let bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size,
                biHeight: -size,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let color = CreateDIBSection(Some(screen), &bi, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
        let dc = CreateCompatibleDC(Some(screen));
        ReleaseDC(None, screen);
        let old = SelectObject(dc, HGDIOBJ(color.0));
        // White glyph on black: the brightness becomes the alpha.
        let face: Vec<u16> = "Segoe UI Symbol".encode_utf16().chain(std::iter::once(0)).collect();
        let font = CreateFontW(
            -(size * 3 / 4),
            0,
            0,
            0,
            if style.bold { 700 } else { 400 },
            style.italic as u32,
            style.underline as u32,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            ANTIALIASED_QUALITY,
            (DEFAULT_PITCH.0 | FF_DONTCARE.0) as u32,
            PCWSTR(face.as_ptr()),
        );
        let of = SelectObject(dc, HGDIOBJ(font.0));
        SetBkColor(dc, COLORREF(0));
        SetTextColor(dc, COLORREF(0x00FF_FFFF));
        let mut r = RECT { left: 0, top: 0, right: size, bottom: size };
        let mut t: Vec<u16> = symbol.encode_utf16().collect();
        let _ = ExtTextOutW(dc, 0, 0, ETO_OPAQUE, Some(&r), PCWSTR::null(), 0, None);
        DrawTextW(dc, &mut t, &mut r, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
        let _ = GdiFlush();
        let px = std::slice::from_raw_parts_mut(bits as *mut u32, (size * size) as usize);
        let (fr, fgc, fb) = (fg.0 & 0xFF, (fg.0 >> 8) & 0xFF, (fg.0 >> 16) & 0xFF);
        for p in px.iter_mut() {
            let a = ((*p & 0xFF) + ((*p >> 8) & 0xFF) + ((*p >> 16) & 0xFF)) / 3;
            // Premultiplied BGRA.
            *p = (a << 24) | ((fr * a / 255) << 16) | ((fgc * a / 255) << 8) | (fb * a / 255);
        }
        SelectObject(dc, of);
        SelectObject(dc, old);
        let _ = DeleteObject(HGDIOBJ(font.0));
        let _ = DeleteDC(dc);
        let mask = CreateBitmap(size, size, 1, 1, None);
        let ii = ICONINFO { fIcon: true.into(), hbmColor: color, hbmMask: mask, ..Default::default() };
        let icon = CreateIconIndirect(&ii).ok();
        let _ = DeleteObject(HGDIOBJ(color.0));
        let _ = DeleteObject(HGDIOBJ(mask.0));
        icon
    }
}

/// Turns each button into a named icon button and gives it a tooltip: (button, symbol, name).
pub fn name_and_tip(parent: HWND, buttons: &[(HWND, &str, String)], icon_size: i32) {
    let styled: Vec<(HWND, &str, Style, String)> = buttons.iter().map(|(h, s, n)| (*h, *s, Style::default(), n.clone())).collect();
    name_and_tip_styled(parent, &styled, icon_size);
}

/// Shows `icon` on a button and gives it a name for screen readers. The caller keeps the icon, so buttons that come
/// and go can share one.
pub fn set_icon(button: HWND, icon: HICON, name: &str) {
    // SAFETY: style, image and text of a button of ours; the string outlives the call.
    unsafe {
        let st = GetWindowLongW(button, GWL_STYLE) as u32 | 0x40 /* BS_ICON */;
        SetWindowLongW(button, GWL_STYLE, st as i32);
        SendMessageW(button, BM_SETIMAGE, Some(WPARAM(IMAGE_ICON.0 as usize)), Some(LPARAM(icon.0 as isize)));
        // The text is not shown (BS_ICON) but is what screen readers announce.
        let w = lbf_win::wide(name);
        let _ = SetWindowTextW(button, PCWSTR(w.as_ptr()));
    }
}

/// [`name_and_tip`] with a drawing style per symbol.
pub fn name_and_tip_styled(parent: HWND, buttons: &[(HWND, &str, Style, String)], icon_size: i32) {
    let fg = crate::theme::palette().fg;
    // SAFETY: window calls on our own controls; strings outlive each call; icons stay with the buttons.
    unsafe {
        for (h, symbol, style, name) in buttons {
            match symbol_icon(symbol, icon_size, fg, *style) {
                Some(icon) => set_icon(*h, icon, name),
                None => {
                    let w = lbf_win::wide(name);
                    let _ = SetWindowTextW(*h, PCWSTR(w.as_ptr()));
                }
            }
        }
        let Ok(tip) = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            TOOLTIPS_CLASSW,
            PCWSTR::null(),
            WINDOW_STYLE(0x01 /* TTS_ALWAYSTIP */),
            0,
            0,
            0,
            0,
            Some(parent),
            None,
            None,
            None,
        ) else {
            return;
        };
        SendMessageW(tip, TTM_SETMAXTIPWIDTH, None, Some(LPARAM(400)));
        for (h, _, _, name) in buttons {
            let mut w = lbf_win::wide(name);
            let ti = TTTOOLINFOW {
                cbSize: std::mem::size_of::<TTTOOLINFOW>() as u32,
                uFlags: TTF_IDISHWND | TTF_SUBCLASS,
                hwnd: parent,
                uId: h.0 as usize,
                lpszText: PWSTR(w.as_mut_ptr()),
                ..Default::default()
            };
            SendMessageW(tip, TTM_ADDTOOLW, Some(WPARAM(0)), Some(LPARAM(&ti as *const _ as isize)));
        }
    }
}
