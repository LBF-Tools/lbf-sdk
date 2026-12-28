// SPDX-License-Identifier: MIT
//! Text recognition with the built-in Windows OCR engine (`Windows.Media.Ocr`, Windows 10+). Nothing leaves the
//! machine and nothing is downloaded: the engine uses the OCR languages Windows already has for the user's
//! languages. Shared by LBF Shot (text from a screen region) and LBF Clip (text from a copied picture).

use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::DataWriter;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OcrError {
    /// No OCR language is installed for the user's languages.
    NoLanguage,
    Failed(String),
}

/// Nearest-neighbour enlargement (small text recognizes much better when enlarged).
fn upscale(w: u32, h: u32, bgra: &[u8], f: u32) -> Vec<u8> {
    let (nw, nh) = (w * f, h * f);
    let mut out = vec![0u8; (nw * nh * 4) as usize];
    for y in 0..nh {
        for x in 0..nw {
            let s = (((y / f) * w + x / f) * 4) as usize;
            let d = ((y * nw + x) * 4) as usize;
            out[d..d + 4].copy_from_slice(&bgra[s..s + 4]);
        }
    }
    out
}

/// Recognizes text in top-down BGRA pixels; lines are separated by `\n`. Call from a background (MTA) thread.
pub fn recognize(w: u32, h: u32, bgra: &[u8]) -> Result<String, OcrError> {
    if w == 0 || h == 0 || bgra.len() < (w * h * 4) as usize {
        return Err(OcrError::Failed("empty image".into()));
    }
    let fail = |e: windows::core::Error| OcrError::Failed(e.message());
    let engine = OcrEngine::TryCreateFromUserProfileLanguages().map_err(|_| OcrError::NoLanguage)?;
    let max = OcrEngine::MaxImageDimension().map_err(fail)?;
    let f = if h < 160 && w * 3 <= max && h * 3 <= max {
        3
    } else if h < 400 && w * 2 <= max && h * 2 <= max {
        2
    } else {
        1
    };
    let owned;
    let (sw, sh, px) = if f > 1 {
        owned = upscale(w, h, bgra, f);
        (w * f, h * f, owned.as_slice())
    } else {
        (w, h, &bgra[..(w * h * 4) as usize])
    };
    if sw > max || sh > max {
        return Err(OcrError::Failed(format!("image larger than {max} px")));
    }
    let writer = DataWriter::new().map_err(fail)?;
    writer.WriteBytes(px).map_err(fail)?;
    let buffer = writer.DetachBuffer().map_err(fail)?;
    let bitmap = SoftwareBitmap::CreateCopyFromBuffer(&buffer, BitmapPixelFormat::Bgra8, sw as i32, sh as i32).map_err(fail)?;
    let result = engine.RecognizeAsync(&bitmap).map_err(fail)?.join().map_err(fail)?;
    let lines = result.Lines().map_err(fail)?;
    let mut out = Vec::new();
    for i in 0..lines.Size().map_err(fail)? {
        out.push(lines.GetAt(i).and_then(|l| l.Text()).map_err(fail)?.to_string_lossy());
    }
    Ok(out.join("\n"))
}

/// Pixels of a clipboard `CF_DIB` (24- or 32-bit, uncompressed or standard bit fields) as top-down opaque BGRA:
/// `(width, height, pixels)`. Other layouts (palettes, RLE, 16-bit) return `None`.
pub fn dib_pixels(dib: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let u32_at = |o: usize| dib.get(o..o + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    let header = u32_at(0)? as usize;
    let w = i32::from_le_bytes(dib.get(4..8)?.try_into().ok()?);
    let h = i32::from_le_bytes(dib.get(8..12)?.try_into().ok()?);
    let bits = u16::from_le_bytes(dib.get(14..16)?.try_into().ok()?);
    let compression = u32_at(16)?;
    if header < 40 || w <= 0 || h == 0 || !(bits == 24 || bits == 32) {
        return None;
    }
    // BI_RGB, or BI_BITFIELDS with the usual 8-8-8 masks (a 40-byte header is followed by the three masks).
    let masks_after = match compression {
        0 => 0,
        3 => {
            // The masks sit right after the 40-byte core header (inside V4/V5 headers, after it for V3).
            let at = 40;
            let masks = (u32_at(at)?, u32_at(at + 4)?, u32_at(at + 8)?);
            if masks != (0x00FF_0000, 0x0000_FF00, 0x0000_00FF) {
                return None;
            }
            if header == 40 { 12 } else { 0 }
        }
        _ => return None,
    };
    let (w, top_down, h) = (w as u32, h < 0, h.unsigned_abs());
    let bpp = bits as usize / 8;
    let stride = (w as usize * bpp).div_ceil(4) * 4;
    let start = header + masks_after;
    if dib.len() < start + stride * h as usize {
        return None;
    }
    let mut out = vec![0u8; (w * h * 4) as usize];
    for y in 0..h as usize {
        let src_row = if top_down { y } else { h as usize - 1 - y };
        let row = &dib[start + src_row * stride..];
        for x in 0..w as usize {
            let s = &row[x * bpp..x * bpp + 3];
            out[(y * w as usize + x) * 4..][..4].copy_from_slice(&[s[0], s[1], s[2], 255]);
        }
    }
    Some((w, h, out))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dib(w: i32, h: i32, bits: u16, compression: u32, masks: bool, rows: &[&[u8]]) -> Vec<u8> {
        let mut d = vec![];
        d.extend_from_slice(&40u32.to_le_bytes());
        d.extend_from_slice(&w.to_le_bytes());
        d.extend_from_slice(&h.to_le_bytes());
        d.extend_from_slice(&1u16.to_le_bytes());
        d.extend_from_slice(&bits.to_le_bytes());
        d.extend_from_slice(&compression.to_le_bytes());
        d.extend_from_slice(&[0; 20]);
        if masks {
            for m in [0x00FF_0000u32, 0x0000_FF00, 0x0000_00FF] {
                d.extend_from_slice(&m.to_le_bytes());
            }
        }
        for r in rows {
            d.extend_from_slice(r);
        }
        d
    }

    #[test]
    fn reads_dibs() {
        // 1×2 bottom-up 24-bit (rows padded to 4 bytes): bottom row blue, top row red.
        let d = dib(1, 2, 24, 0, false, &[&[255, 0, 0, 0], &[0, 0, 255, 0]]);
        let (w, h, px) = dib_pixels(&d).unwrap();
        assert_eq!((w, h), (1, 2));
        assert_eq!(px, vec![0, 0, 255, 255, 255, 0, 0, 255]);
        // Top-down 32-bit bit fields with alpha 0 (common on the clipboard) comes out opaque.
        let d = dib(2, -1, 32, 3, true, &[&[1, 2, 3, 0, 4, 5, 6, 0]]);
        assert_eq!(dib_pixels(&d).unwrap().2, vec![1, 2, 3, 255, 4, 5, 6, 255]);
        // Palettes and truncated data are refused.
        assert!(dib_pixels(&dib(1, 1, 8, 0, false, &[&[0, 0, 0, 0]])).is_none());
        assert!(dib_pixels(&dib(4, 4, 24, 0, false, &[&[0; 8]])).is_none());
    }

    #[test]
    fn upscales() {
        let px = upscale(1, 1, &[1, 2, 3, 4], 2);
        assert_eq!(px, [1, 2, 3, 4].repeat(4));
    }

    /// Draws "LBF Tools 2026" with GDI and reads it back. Skipped when Windows has no OCR language for the user.
    #[test]
    fn recognizes_drawn_text() {
        use windows::Win32::Graphics::Gdi::*;
        let _com = lbf_win::com::ComGuard::mta();
        let (w, h) = (420u32, 80u32);
        // SAFETY: a DIB section we own, drawn into and read back before it is freed.
        let px = unsafe {
            let dc = CreateCompatibleDC(None);
            let mut bmi = BITMAPINFO::default();
            bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            bmi.bmiHeader.biWidth = w as i32;
            bmi.bmiHeader.biHeight = -(h as i32);
            bmi.bmiHeader.biPlanes = 1;
            bmi.bmiHeader.biBitCount = 32;
            let mut bits = std::ptr::null_mut();
            let bmp = CreateDIBSection(Some(dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0).unwrap();
            let old = SelectObject(dc, HGDIOBJ(bmp.0));
            let rc = windows::Win32::Foundation::RECT { left: 0, top: 0, right: w as i32, bottom: h as i32 };
            FillRect(dc, &rc, HBRUSH(GetStockObject(WHITE_BRUSH).0));
            let font = CreateFontW(
                48,
                0,
                0,
                0,
                400,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                ANTIALIASED_QUALITY,
                0,
                windows::core::w!("Segoe UI"),
            );
            let of = SelectObject(dc, HGDIOBJ(font.0));
            let text: Vec<u16> = "LBF Tools 2026".encode_utf16().collect();
            let _ = TextOutW(dc, 12, 10, &text);
            let _ = GdiFlush();
            let px = std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize).to_vec();
            SelectObject(dc, of);
            let _ = DeleteObject(HGDIOBJ(font.0));
            SelectObject(dc, old);
            let _ = DeleteObject(HGDIOBJ(bmp.0));
            let _ = DeleteDC(dc);
            px
        };
        match recognize(w, h, &px) {
            Err(OcrError::NoLanguage) => eprintln!("no OCR language installed; skipped"),
            r => assert_eq!(r.unwrap().replace(' ', ""), "LBFTools2026"),
        }
    }
}
