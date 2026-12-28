// SPDX-License-Identifier: MIT
//! Generates simple, consistent app icons: an anti-aliased rounded square in
//! the tool's color with a centred glyph, at 16–256 px, packed as PNG-in-ICO.

use crate::png;
use lbf_win::wide;
use std::path::Path;
use windows::Win32::Foundation::{COLORREF, RECT};
use windows::Win32::Graphics::Gdi::*;
use windows::core::PCWSTR;

fn hex(s: &str) -> [u8; 3] {
    let v = u32::from_str_radix(s.trim_start_matches('#'), 16).unwrap_or(0x0067C0);
    [(v >> 16) as u8, (v >> 8) as u8, v as u8]
}

/// Renders `text` white-on-black at `size`×`size` and returns per-pixel coverage (0..=255).
fn glyph_mask(text: &str, font: &str, size: i32) -> Vec<u8> {
    // SAFETY: GDI objects are created and destroyed locally.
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
        let dib = CreateDIBSection(Some(dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0).expect("dib");
        let old = SelectObject(dc, HGDIOBJ(dib.0));
        let face = wide(font);
        let f = CreateFontW(
            -(size * 66 / 100),
            0,
            0,
            0,
            600,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_TT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            ANTIALIASED_QUALITY,
            0,
            PCWSTR(face.as_ptr()),
        );
        let oldf = SelectObject(dc, HGDIOBJ(f.0));
        SetBkMode(dc, TRANSPARENT);
        SetTextColor(dc, COLORREF(0x00FF_FFFF));
        let mut t: Vec<u16> = text.encode_utf16().collect();
        let mut r = RECT { left: 0, top: 0, right: size, bottom: size + size / 40 };
        DrawTextW(dc, &mut t, &mut r, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
        let px = std::slice::from_raw_parts(bits as *const u8, (size * size * 4) as usize);
        let mask = px.chunks(4).map(|p| p[1]).collect();
        SelectObject(dc, oldf);
        let _ = DeleteObject(HGDIOBJ(f.0));
        SelectObject(dc, old);
        let _ = DeleteObject(HGDIOBJ(dib.0));
        let _ = DeleteDC(dc);
        ReleaseDC(None, screen);
        mask
    }
}

fn render(size: u32, text: &str, font: &str, bg: [u8; 3], fg: [u8; 3]) -> Vec<u8> {
    const SS: u32 = 4; // supersampling factor
    let big = (size * SS) as i32;
    let mask = glyph_mask(text, font, big);
    let s = size as f32;
    let inset = (s * 0.04).max(0.5);
    let radius = s * 0.22;
    let mut out = vec![0u8; (size * size * 4) as usize];
    for y in 0..size {
        for x in 0..size {
            let (mut cov_bg, mut cov_fg) = (0u32, 0u32);
            for sy in 0..SS {
                for sx in 0..SS {
                    let px = x as f32 + (sx as f32 + 0.5) / SS as f32;
                    let py = y as f32 + (sy as f32 + 0.5) / SS as f32;
                    // Signed distance to a rounded rectangle.
                    let (lo, hi) = (inset, s - inset);
                    let cx = px.clamp(lo + radius, hi - radius);
                    let cy = py.clamp(lo + radius, hi - radius);
                    let inside = ((px - cx).powi(2) + (py - cy).powi(2)).sqrt() <= radius && px >= lo && px <= hi && py >= lo && py <= hi;
                    if inside {
                        cov_bg += 1;
                        cov_fg += mask[((y * SS + sy) * size * SS + x * SS + sx) as usize] as u32;
                    }
                }
            }
            let n = SS * SS;
            let a = cov_bg * 255 / n;
            let t = cov_fg as f32 / (n as f32 * 255.0);
            let i = ((y * size + x) * 4) as usize;
            if a > 0 {
                // Subtle vertical gradient for depth.
                let shade = 1.0 + 0.10 * (0.5 - y as f32 / s);
                for c in 0..3 {
                    let b = (bg[c] as f32 * shade).min(255.0);
                    out[i + c] = (b * (1.0 - t) + fg[c] as f32 * t).round() as u8;
                }
                out[i + 3] = a as u8;
            }
        }
    }
    out
}

pub fn cmd_icon(out: &Path, text: &str, bg: &str, fg: &str, font: &str) -> i32 {
    let (bg, fg) = (hex(bg), hex(fg));
    if out.extension().is_some_and(|e| e.eq_ignore_ascii_case("png")) {
        return match std::fs::write(out, png::encode_rgba(256, 256, &render(256, text, font, bg, fg))) {
            Ok(()) => 0,
            Err(e) => {
                eprintln!("{e}");
                1
            }
        };
    }
    let sizes = [16u32, 20, 24, 32, 40, 48, 64, 256];
    let images: Vec<Vec<u8>> = sizes.iter().map(|&s| png::encode_rgba(s, s, &render(s, text, font, bg, fg))).collect();
    let mut ico = Vec::new();
    ico.extend_from_slice(&[0, 0, 1, 0]);
    ico.extend_from_slice(&(sizes.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * sizes.len() as u32;
    for (s, img) in sizes.iter().zip(&images) {
        let d = if *s >= 256 { 0 } else { *s as u8 };
        ico.extend_from_slice(&[d, d, 0, 0]);
        ico.extend_from_slice(&1u16.to_le_bytes());
        ico.extend_from_slice(&32u16.to_le_bytes());
        ico.extend_from_slice(&(img.len() as u32).to_le_bytes());
        ico.extend_from_slice(&offset.to_le_bytes());
        offset += img.len() as u32;
    }
    for img in &images {
        ico.extend_from_slice(img);
    }
    match std::fs::write(out, ico) {
        Ok(()) => {
            println!("wrote {}", out.display());
            0
        }
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}
