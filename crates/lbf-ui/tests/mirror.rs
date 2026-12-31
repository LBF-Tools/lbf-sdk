// SPDX-License-Identifier: MIT
//! What pictures really look like on the screen in a right-to-left program. Shows a small window for a moment, so it only
//! runs when asked: `LBF_NO_ACTIVATE=1 cargo test -p lbf-ui --test mirror -- --ignored --nocapture`
#![cfg(windows)]
#![allow(clippy::undocumented_unsafe_blocks)] // only own windows and memory in this test

use lbf_ui::window::{self, WindowSpec};
use lbf_ui::{Handler, LPARAM, LRESULT, WPARAM, Win};
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const W: i32 = 60;
const H: i32 = 20;

/// A picture that is red on the left and blue on the right.
unsafe fn picture() -> (HDC, HBITMAP, Vec<u32>) {
    unsafe {
        let px: Vec<u32> = (0..W * H).map(|i| if i % W < W / 2 { 0xFFFF_0000 } else { 0xFF00_00FF }).collect();
        let screen = GetDC(None);
        let dc = CreateCompatibleDC(Some(screen));
        let mut bits = std::ptr::null_mut();
        let bmp = CreateDIBSection(Some(screen), &info(), DIB_RGB_COLORS, &mut bits, None, 0).unwrap();
        std::ptr::copy_nonoverlapping(px.as_ptr(), bits as *mut u32, px.len());
        SelectObject(dc, HGDIOBJ(bmp.0));
        ReleaseDC(None, screen);
        (dc, bmp, px)
    }
}

fn info() -> BITMAPINFO {
    BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: 40, biWidth: W, biHeight: -H, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() }
}

struct Show;

unsafe fn draw_all(dc: HDC, y: i32) {
    unsafe {
        let (src, _bmp, px) = picture();
        let _ = BitBlt(dc, 10, y, W, H, Some(src), 0, 0, SRCCOPY);
        let _ = StretchBlt(dc, 90, y, W, H, Some(src), 0, 0, W, H, SRCCOPY);
        StretchDIBits(dc, 10, y + 25, W, H, 0, 0, W, H, Some(px.as_ptr() as *const _), &info(), DIB_RGB_COLORS, SRCCOPY);
        let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
        let _ = AlphaBlend(dc, 10, y + 50, W, H, src, 0, 0, W, H, blend);
        let _ = DeleteDC(src);
    }
}

impl Handler for Show {
    fn on_message(&mut self, w: Win, msg: u32, _: WPARAM, _: LPARAM) -> Option<LRESULT> {
        if msg != WM_PAINT {
            return None;
        }
        // SAFETY: standard paint cycle.
        unsafe {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(w.hwnd, &mut ps);
            draw_all(dc, 10);
            lbf_ui::picture::keep(dc);
            draw_all(dc, 90);
            let _ = EndPaint(w.hwnd, &ps);
        }
        Some(LRESULT(0))
    }
}

/// Left and right half of the picture at client position (x, y) as they are on the screen.
unsafe fn seen(h: HWND, x: i32, y: i32) -> [&'static str; 2] {
    unsafe {
        let mut r = windows::Win32::Foundation::RECT::default();
        let _ = GetWindowRect(h, &mut r);
        // The window is mirrored: x counts from its right edge.
        let left = r.right - x - W;
        let s = GetDC(None);
        let out = [8, W - 8].map(|dx| {
            let p = POINT { x: left + dx, y: r.top + y + H / 2 };
            if GetAncestor(WindowFromPoint(p), GA_ROOT) != h {
                return "covered";
            }
            match GetPixel(s, p.x, p.y).0 {
                0x0000FF => "red",
                0xFF0000 => "blue",
                _ => "other",
            }
        });
        ReleaseDC(None, s);
        out
    }
}

#[test]
#[ignore]
fn pictures_on_the_screen() {
    lbf_i18n::init(&[("en", ""), ("fa", "")], Some("fa"));
    lbf_ui::init(lbf_core::ThemePref::Light);
    let spec = WindowSpec {
        class: "LBF.Mirror.Test".into(),
        title: "t".into(),
        width: 200,
        height: 300,
        min_width: 1,
        min_height: 1,
        accept_files: false,
        main: false,
        popup: true,
    };
    let w = window::create(spec, Box::new(Show)).unwrap_or_else(|_| panic!("no window"));
    // SAFETY: own windows only.
    unsafe {
        let style = GetWindowLongW(w.hwnd, GWL_STYLE) as u32 & !WS_THICKFRAME.0;
        SetWindowLongW(w.hwnd, GWL_STYLE, style as i32);
        // Icon views like the one of LBF Files.
        let lists = [ILC_COLOR32, lbf_ui::picture::IMAGE_LIST].map(|flags| {
            let list = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                windows::core::w!("SysListView32"),
                None,
                WS_CHILD | WINDOW_STYLE(LVS_ICON),
                0,
                180,
                200,
                110,
                Some(w.hwnd),
                None,
                None,
                None,
            )
            .unwrap();
            let il = ImageList_Create(W, H, flags, 1, 1);
            let (dc, bmp, _) = picture();
            let _ = DeleteDC(dc);
            ImageList_Add(il, bmp, None);
            SendMessageW(list, LVM_SETIMAGELIST, Some(WPARAM(LVSIL_NORMAL as usize)), Some(LPARAM(il.0)));
            let it = LVITEMW { mask: LVIF_IMAGE, ..Default::default() };
            SendMessageW(list, LVM_INSERTITEMW, None, Some(LPARAM(&it as *const _ as isize)));
            list
        });
        let _ = SetWindowPos(w.hwnd, Some(HWND_TOPMOST), 20, 20, 200, 300, SWP_SHOWWINDOW | SWP_FRAMECHANGED | SWP_NOACTIVATE);
        let _ = UpdateWindow(w.hwnd);
        std::thread::sleep(std::time::Duration::from_millis(300));
        for (i, name) in ["BitBlt", "StretchDIBits", "AlphaBlend"].iter().enumerate() {
            let y = 10 + 25 * i as i32;
            println!("SEEN {name}: plain {:?}, after keep {:?}", seen(w.hwnd, 10, y), seen(w.hwnd, 10, y + 80));
        }
        println!("SEEN StretchBlt: plain {:?}, after keep {:?}", seen(w.hwnd, 90, 10), seen(w.hwnd, 90, 90));
        assert_eq!([seen(w.hwnd, 10, 90), seen(w.hwnd, 90, 90)], [["red", "blue"]; 2]);
        let mut icons = vec![];
        for (list, name) in lists.iter().zip(["plain", "IMAGE_LIST"]) {
            let _ = ShowWindow(*list, SW_SHOWNA);
            let _ = UpdateWindow(*list);
            std::thread::sleep(std::time::Duration::from_millis(150));
            let mut r = windows::Win32::Foundation::RECT { left: LVIR_ICON as i32, ..Default::default() };
            SendMessageW(*list, LVM_GETITEMRECT, None, Some(LPARAM(&mut r as *mut _ as isize)));
            icons.push(seen(w.hwnd, r.left + (r.right - r.left - W) / 2, 180 + r.top + (r.bottom - r.top - H) / 2));
            println!("SEEN image list {name}: {:?}", icons[icons.len() - 1]);
            let _ = ShowWindow(*list, SW_HIDE);
        }
        assert_eq!(icons[1], ["red", "blue"]);
        let _ = DestroyWindow(w.hwnd);
    }
}
