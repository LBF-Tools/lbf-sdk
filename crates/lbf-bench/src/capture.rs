// SPDX-License-Identifier: MIT
//! Window capture to PNG (PrintWindow with PW_RENDERFULLCONTENT).

use crate::png;
use std::path::Path;
use windows::Win32::Foundation::{HWND, LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, HGDIOBJ, ReleaseDC, SelectObject,
};
use windows::Win32::Storage::Xps::{PRINT_WINDOW_FLAGS, PrintWindow};
use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, GetWindowRect, GetWindowTextW, IsWindowVisible, SetForegroundWindow};

/// Captures `hwnd` (including frame) into a PNG file. Returns the image size.
pub fn save_window_png(hwnd: HWND, out: &Path) -> Result<(u32, u32), String> {
    // SAFETY: GDI objects are created, used and released in this scope.
    unsafe {
        let _ = SetForegroundWindow(hwnd);
        let mut r = RECT::default();
        GetWindowRect(hwnd, &mut r).map_err(|e| e.to_string())?;
        let (w, h) = ((r.right - r.left) as u32, (r.bottom - r.top) as u32);
        let screen = GetDC(None);
        let mem = CreateCompatibleDC(Some(screen));
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w as i32,
                biHeight: -(h as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut core::ffi::c_void = std::ptr::null_mut();
        let dib = CreateDIBSection(Some(mem), &bmi, DIB_RGB_COLORS, &mut bits, None, 0).map_err(|e| e.to_string())?;
        let old = SelectObject(mem, HGDIOBJ(dib.0));
        let ok = PrintWindow(hwnd, mem, PRINT_WINDOW_FLAGS(2)).as_bool();
        let px = std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize);
        let mut rgba = Vec::with_capacity(px.len());
        for p in px.chunks(4) {
            rgba.extend_from_slice(&[p[2], p[1], p[0], 255]);
        }
        // RTL (mirrored) windows render flipped into a left-to-right DC; flip back.
        let ex = windows::Win32::UI::WindowsAndMessaging::GetWindowLongW(hwnd, windows::Win32::UI::WindowsAndMessaging::GWL_EXSTYLE) as u32;
        let style = windows::Win32::UI::WindowsAndMessaging::GetWindowLongW(hwnd, windows::Win32::UI::WindowsAndMessaging::GWL_STYLE) as u32;
        // Windows without a frame come out as they are.
        if ex & 0x0040_0000 != 0 && style & 0x00C4_0000 != 0 {
            for row in rgba.chunks_mut(w as usize * 4) {
                let px: &mut [[u8; 4]] = std::slice::from_raw_parts_mut(row.as_mut_ptr() as *mut [u8; 4], w as usize);
                px.reverse();
            }
        }
        SelectObject(mem, old);
        let _ = DeleteObject(HGDIOBJ(dib.0));
        let _ = DeleteDC(mem);
        ReleaseDC(None, screen);
        if !ok {
            return Err("PrintWindow failed".into());
        }
        std::fs::write(out, png::encode_rgba(w, h, &rgba)).map_err(|e| e.to_string())?;
        Ok((w, h))
    }
}

/// Captures the first visible top-level window whose title contains `title`.
pub fn cmd_capture(title: &str, out: &Path) -> i32 {
    struct S<'a> {
        title: &'a str,
        found: Option<HWND>,
    }
    unsafe extern "system" fn cb(h: HWND, l: LPARAM) -> windows::core::BOOL {
        // SAFETY: l points to S during enumeration.
        unsafe {
            let s = &mut *(l.0 as *mut S);
            let mut buf = [0u16; 512];
            let n = GetWindowTextW(h, &mut buf) as usize;
            if IsWindowVisible(h).as_bool() && String::from_utf16_lossy(&buf[..n]).contains(s.title) {
                s.found = Some(h);
                return false.into();
            }
        }
        true.into()
    }
    let mut s = S { title, found: None };
    for _ in 0..100 {
        // SAFETY: callback only touches `s`.
        unsafe {
            let _ = EnumWindows(Some(cb), LPARAM(&mut s as *mut _ as isize));
        }
        if s.found.is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    let Some(h) = s.found else {
        eprintln!("no window titled *{title}*");
        return 2;
    };
    std::thread::sleep(std::time::Duration::from_millis(300));
    match save_window_png(h, out) {
        Ok((w, hh)) => {
            println!("saved {} ({w}x{hh})", out.display());
            0
        }
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}
