// SPDX-License-Identifier: MIT
//! Notification-area (tray) icons for resident tools.

use lbf_win::wide;
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NIM_SETVERSION, NOTIFYICON_VERSION_4, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos, HICON, MF_SEPARATOR, MF_STRING, RegisterWindowMessageW, SetForegroundWindow, TPM_RETURNCMD,
    TPM_RIGHTBUTTON, TrackPopupMenu,
};
use windows::core::{PCWSTR, w};

/// The message Explorer broadcasts when the taskbar is recreated (re-add icons then).
pub fn taskbar_created_message() -> u32 {
    // SAFETY: registering a well-known message name.
    unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) }
}

/// A tray icon owned by a window.
pub struct TrayIcon {
    hwnd: HWND,
    id: u32,
    callback: u32,
    serial: u64,
}

/// An icon that is there now: (window, id, callback message, which `TrayIcon` it belongs to).
type Live = (isize, u32, u32, u64);

thread_local! {
    static LIVE: std::cell::RefCell<Vec<Live>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Windows reports a click on a tray icon twice: as the plain mouse message and as `NIN_SELECT` or `WM_CONTEXTMENU`. Tools get
/// only the second one; otherwise a menu would open again as soon as it is closed.
pub(crate) fn is_echo(msg: u32, lparam: isize) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{WM_LBUTTONUP, WM_RBUTTONUP};
    matches!((lparam & 0xFFFF) as u32, WM_LBUTTONUP | WM_RBUTTONUP) && LIVE.with_borrow(|l| l.iter().any(|i| i.2 == msg))
}

fn data(hwnd: HWND, id: u32) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW { cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32, hWnd: hwnd, uID: id, ..Default::default() }
}

fn set_tip(d: &mut NOTIFYICONDATAW, tip: &str) {
    for (i, c) in tip.encode_utf16().take(d.szTip.len() - 1).enumerate() {
        d.szTip[i] = c;
    }
}

impl TrayIcon {
    /// Adds an icon; clicks arrive as `callback` messages (NOTIFYICON_VERSION_4 semantics).
    pub fn add(hwnd: HWND, id: u32, callback: u32, icon: HICON, tip: &str) -> TrayIcon {
        let serial = LIVE.with_borrow_mut(|l| {
            let serial = l.iter().map(|i| i.3).max().unwrap_or(0) + 1;
            l.retain(|i| (i.0, i.1) != (hwnd.0 as isize, id));
            l.push((hwnd.0 as isize, id, callback, serial));
            serial
        });
        let t = TrayIcon { hwnd, id, callback, serial };
        t.readd(icon, tip);
        t
    }

    /// (Re-)adds the icon, e.g. after `TaskbarCreated`.
    pub fn readd(&self, icon: HICON, tip: &str) {
        let mut d = data(self.hwnd, self.id);
        d.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP;
        d.uCallbackMessage = self.callback;
        d.hIcon = icon;
        set_tip(&mut d, tip);
        // SAFETY: fully initialised NOTIFYICONDATAW.
        unsafe {
            let _ = Shell_NotifyIconW(NIM_ADD, &d);
            d.Anonymous.uVersion = NOTIFYICON_VERSION_4;
            let _ = Shell_NotifyIconW(NIM_SETVERSION, &d);
        }
    }

    /// Shows a notification (toast on Windows 10/11) from this icon.
    pub fn notify(&self, title: &str, text: &str) {
        let mut d = data(self.hwnd, self.id);
        d.uFlags = windows::Win32::UI::Shell::NIF_INFO;
        for (i, c) in title.encode_utf16().take(d.szInfoTitle.len() - 1).enumerate() {
            d.szInfoTitle[i] = c;
        }
        for (i, c) in text.encode_utf16().take(d.szInfo.len() - 1).enumerate() {
            d.szInfo[i] = c;
        }
        d.dwInfoFlags = windows::Win32::UI::Shell::NIIF_INFO;
        // SAFETY: fully initialised NOTIFYICONDATAW.
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &d);
        }
    }

    pub fn update(&self, icon: Option<HICON>, tip: Option<&str>) {
        let mut d = data(self.hwnd, self.id);
        if let Some(i) = icon {
            d.uFlags |= NIF_ICON;
            d.hIcon = i;
        }
        if let Some(t) = tip {
            d.uFlags |= NIF_TIP | NIF_SHOWTIP;
            set_tip(&mut d, t);
        }
        // SAFETY: fully initialised NOTIFYICONDATAW.
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &d);
        }
    }
}

impl Drop for TrayIcon {
    fn drop(&mut self) {
        // After Explorer has restarted, tools add the icon again and only then let go of the old `TrayIcon`: that must not
        // take the new icon away.
        let mine = |i: &Live| i.0 == self.hwnd.0 as isize && i.1 == self.id && i.3 == self.serial;
        if !LIVE.with_borrow(|l| l.iter().any(mine)) {
            return;
        }
        LIVE.with_borrow_mut(|l| l.retain(|i| !mine(i)));
        let d = data(self.hwnd, self.id);
        // SAFETY: removal by owner/id.
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &d);
        }
    }
}

/// A popup menu item: `Some((id, text))` or `None` for a separator.
pub type MenuItem<'a> = Option<(u16, &'a str)>;

/// Shows a context menu at the cursor (an "&" in a text is shown as it is); returns the chosen id.
pub fn popup_menu(owner: HWND, items: &[MenuItem]) -> Option<u16> {
    // SAFETY: menu created, shown modally and destroyed here.
    unsafe {
        let menu = CreatePopupMenu().ok()?;
        let texts: Vec<Vec<u16>> = items.iter().map(|i| wide(&i.map(|x| x.1.replace('&', "&&")).unwrap_or_default())).collect();
        for (item, t) in items.iter().zip(&texts) {
            match item {
                Some((id, _)) => {
                    let _ = AppendMenuW(menu, MF_STRING, *id as usize, PCWSTR(t.as_ptr()));
                }
                None => {
                    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
                }
            }
        }
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let _ = SetForegroundWindow(owner);
        let r = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, pt.x, pt.y, None, owner, None);
        let _ = DestroyMenu(menu);
        (r.0 != 0).then_some(r.0 as u16)
    }
}

/// Draws a square icon with `text` (e.g. today's day number) on a coloured tile.
/// `bg`/`fg` are COLORREF values (0x00BBGGRR). The caller owns the returned icon
/// (`DestroyIcon` when replacing it).
pub fn text_icon(text: &str, size: i32, bg: u32, fg: u32) -> HICON {
    use windows::Win32::Foundation::{COLORREF, RECT};
    use windows::Win32::Graphics::Gdi::*;
    use windows::Win32::UI::WindowsAndMessaging::{CreateIconIndirect, ICONINFO};
    // SAFETY: GDI objects are created, used and destroyed locally; the icon takes copies of the bitmaps.
    unsafe {
        let screen = GetDC(None);
        let dc = CreateCompatibleDC(Some(screen));
        let bmi = BITMAPINFO {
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
        let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
        let Ok(color) = CreateDIBSection(Some(dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0) else { return HICON::default() };
        let old = SelectObject(dc, HGDIOBJ(color.0));
        let rc = RECT { left: 0, top: 0, right: size, bottom: size };
        let brush = CreateSolidBrush(COLORREF(bg));
        FillRect(dc, &rc, brush);
        let _ = DeleteObject(HGDIOBJ(brush.0));
        let face = wide("Segoe UI Semibold");
        let h = if text.chars().count() > 2 { size * 55 / 100 } else { size * 72 / 100 };
        let font = CreateFontW(-h, 0, 0, 0, 600, 0, 0, 0, DEFAULT_CHARSET, OUT_TT_PRECIS, CLIP_DEFAULT_PRECIS, ANTIALIASED_QUALITY, 0, PCWSTR(face.as_ptr()));
        let oldf = SelectObject(dc, HGDIOBJ(font.0));
        SetBkMode(dc, TRANSPARENT);
        SetTextColor(dc, COLORREF(fg));
        let mut t: Vec<u16> = text.encode_utf16().collect();
        let mut r = rc;
        DrawTextW(dc, &mut t, &mut r, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
        SelectObject(dc, oldf);
        let _ = DeleteObject(HGDIOBJ(font.0));
        // GDI leaves alpha at 0; make every pixel opaque.
        let px = std::slice::from_raw_parts_mut(bits as *mut u8, (size * size * 4) as usize);
        for a in px.iter_mut().skip(3).step_by(4) {
            *a = 255;
        }
        SelectObject(dc, old);
        let mask = CreateBitmap(size, size, 1, 1, None);
        let info = ICONINFO { fIcon: true.into(), hbmMask: mask, hbmColor: color, ..Default::default() };
        let icon = CreateIconIndirect(&info).unwrap_or_default();
        let _ = DeleteObject(HGDIOBJ(mask.0));
        let _ = DeleteObject(HGDIOBJ(color.0));
        let _ = DeleteDC(dc);
        ReleaseDC(None, screen);
        icon
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_replaced_icon_stays_and_clicks_count_once() {
        // A window number that does not exist: Windows refuses the icon, only the bookkeeping is tested.
        let h = HWND(0x7FFF_FFF0 as *mut _);
        let live = || LIVE.with_borrow(|l| l.len());
        let mut tray = Some(TrayIcon::add(h, 1, 0x8201, HICON::default(), "a"));
        assert!(is_echo(0x8201, 0x0205) && is_echo(0x8201, 0x0001_0202));
        assert!(!is_echo(0x8201, 0x007B) && !is_echo(0x8201, 0x0400) && !is_echo(0x8202, 0x0205));
        // What every tool does when Explorer has restarted.
        tray = Some(TrayIcon::add(h, 1, 0x8201, HICON::default(), "a")).or(tray);
        assert_eq!(live(), 1, "the new icon is still there");
        drop(tray);
        assert_eq!(live(), 0);
    }
}
