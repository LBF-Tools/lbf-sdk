// SPDX-License-Identifier: MIT
//! Colour management: a picture's own profile (ICC, or the EXIF colour space) → the profile of the screen.
//!
//! Almost every picture and most screens are sRGB, and converting sRGB to sRGB costs time for nothing, so both sides
//! are recognised first ([`is_srgb`]) and such pictures skip the conversion entirely.

use std::path::Path;
use windows::Win32::Graphics::Imaging::*;
use windows::core::Interface;

/// The colours to convert to.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ColorTarget {
    /// ICC profile; None = sRGB.
    icc: Option<Vec<u8>>,
}

impl ColorTarget {
    pub fn srgb() -> ColorTarget {
        ColorTarget::default()
    }

    /// The target for a screen's ICC profile. sRGB when the profile is sRGB itself or is not usable for a screen.
    pub fn from_icc(icc: Vec<u8>) -> ColorTarget {
        let usable = icc.get(36..40) == Some(b"acsp") && icc.get(16..20) == Some(b"RGB ");
        ColorTarget { icc: (usable && !is_srgb(&icc)).then_some(icc) }
    }

    /// Reads a profile file (e.g. what `GetICMProfile` names for a screen).
    pub fn from_file(path: &Path) -> ColorTarget {
        std::fs::read(path).map(ColorTarget::from_icc).unwrap_or_default()
    }

    pub fn is_srgb(&self) -> bool {
        self.icc.is_none()
    }
}

fn be32(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(at..at.checked_add(4)?)?.try_into().ok()?))
}

fn fixed(b: &[u8], at: usize) -> Option<f64> {
    Some(be32(b, at)? as i32 as f64 / 65536.0)
}

fn tag<'a>(icc: &'a [u8], sig: &[u8; 4]) -> Option<&'a [u8]> {
    let n = be32(icc, 128)?.min(256) as usize;
    (0..n).map(|i| 132 + i * 12).find(|&t| icc.get(t..t + 4) == Some(sig)).and_then(|t| {
        let (off, len) = (be32(icc, t + 4)? as usize, be32(icc, t + 8)? as usize);
        icc.get(off..off.checked_add(len)?)
    })
}

/// A tone curve (`curv` or `para`) at `x` (0…1).
fn curve(t: &[u8], x: f64) -> Option<f64> {
    match t.get(..4)? {
        b"curv" => {
            let n = be32(t, 8)? as usize;
            let at = |i: usize| t.get(12 + i * 2..14 + i * 2).map(|b| u16::from_be_bytes([b[0], b[1]]) as f64);
            match n {
                0 => Some(x),
                1 => Some(x.powf(at(0)? / 256.0)),
                _ => {
                    let p = x * (n - 1) as f64;
                    let i = (p as usize).min(n - 2);
                    let (a, b) = (at(i)?, at(i + 1)?);
                    Some((a + (b - a) * (p - i as f64)) / 65535.0)
                }
            }
        }
        b"para" => {
            let kind = u16::from_be_bytes([*t.get(8)?, *t.get(9)?]);
            let p = |i: usize| fixed(t, 12 + i * 4);
            let g = p(0)?;
            Some(match kind {
                0 => x.powf(g),
                1 | 2 => {
                    let (a, b, c) = (p(1)?, p(2)?, if kind == 2 { p(3)? } else { 0.0 });
                    if a * x + b >= 0.0 { (a * x + b).powf(g) + c } else { c }
                }
                3 | 4 => {
                    let (a, b, c, d) = (p(1)?, p(2)?, p(3)?, p(4)?);
                    let (e, f) = if kind == 4 { (p(5)?, p(6)?) } else { (0.0, 0.0) };
                    if x >= d { (a * x + b).powf(g) + e } else { c * x + f }
                }
                _ => return None,
            })
        }
        _ => None,
    }
}

/// True when an ICC profile describes sRGB (same primaries and practically the same tone curve), whoever made it.
pub fn is_srgb(icc: &[u8]) -> bool {
    const PRIMARIES: [(&[u8; 4], [f64; 3]); 3] =
        [(b"rXYZ", [0.4360, 0.2225, 0.0139]), (b"gXYZ", [0.3851, 0.7169, 0.0971]), (b"bXYZ", [0.1431, 0.0606, 0.7141])];
    let srgb = |x: f64| if x <= 0.04045 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) };
    let same = || -> Option<bool> {
        // Lookup tables win over primaries when present.
        if icc.get(16..20)? != b"RGB " || tag(icc, b"A2B0").is_some() {
            return Some(false);
        }
        for (sig, want) in PRIMARIES {
            let t = tag(icc, sig)?;
            for (i, w) in want.iter().enumerate() {
                if (fixed(t, 8 + i * 4)? - w).abs() > 0.003 {
                    return Some(false);
                }
            }
        }
        for sig in [b"rTRC", b"gTRC", b"bTRC"] {
            let t = tag(icc, sig)?;
            for x in [0.1, 0.25, 0.5, 0.75] {
                if (curve(t, x)? - srgb(x)).abs() > 0.004 {
                    return Some(false);
                }
            }
        }
        Some(true)
    };
    same().unwrap_or(false)
}

/// EXIF colour space values WIC knows.
const EXIF_SRGB: u32 = 1;
const EXIF_ADOBE_RGB: u32 = 2;

/// The profile a frame carries: an ICC profile, else Adobe RGB from EXIF. None: untagged or sRGB.
#[allow(non_upper_case_globals)] // WIC constant names in patterns
fn source_context(factory: &IWICImagingFactory, frame: &IWICBitmapFrameDecode) -> Option<IWICColorContext> {
    // SAFETY: WIC fills contexts we created; buffer sizes are taken from the first call.
    unsafe {
        let mut n = 0u32;
        frame.GetColorContexts(&mut [], &mut n).ok()?;
        if n == 0 {
            return None;
        }
        let mut list: Vec<Option<IWICColorContext>> = (0..n.min(8)).map(|_| factory.CreateColorContext().ok()).collect();
        frame.GetColorContexts(&mut list, &mut n).ok()?;
        let mut adobe = None;
        for c in list.into_iter().flatten() {
            match c.GetType() {
                Ok(WICColorContextProfile) => {
                    let mut len = 0u32;
                    let _ = c.GetProfileBytes(&mut [], &mut len);
                    let mut icc = vec![0u8; len as usize];
                    c.GetProfileBytes(&mut icc, &mut len).ok()?;
                    return (!is_srgb(&icc)).then_some(c);
                }
                Ok(WICColorContextExifColorSpace) if c.GetExifColorSpace() == Ok(EXIF_ADOBE_RGB) => adobe = Some(c),
                _ => {}
            }
        }
        adobe
    }
}

fn target_context(factory: &IWICImagingFactory, target: &ColorTarget) -> windows::core::Result<IWICColorContext> {
    // SAFETY: plain WIC calls; the profile bytes are copied by WIC.
    unsafe {
        let c = factory.CreateColorContext()?;
        match &target.icc {
            Some(icc) => c.InitializeFromMemory(icc)?,
            None => c.InitializeFromExifColorSpace(EXIF_SRGB)?,
        }
        Ok(c)
    }
}

/// `source` (made from `frame`) converted to the target's colours as straight BGRA, or None when nothing needs
/// converting (or the profile cannot be used: such pictures are shown as before).
pub(crate) fn convert(
    factory: &IWICImagingFactory,
    frame: &IWICBitmapFrameDecode,
    source: &IWICBitmapSource,
    target: &ColorTarget,
) -> Option<IWICBitmapSource> {
    let src = source_context(factory, frame);
    if src.is_none() && target.is_srgb() {
        return None;
    }
    // SAFETY: WIC calls on interfaces that live through this function.
    unsafe {
        let src = match src {
            Some(c) => c,
            None => {
                let c = factory.CreateColorContext().ok()?;
                c.InitializeFromExifColorSpace(EXIF_SRGB).ok()?;
                c
            }
        };
        let dst = target_context(factory, target).ok()?;
        let try_with = |s: &IWICBitmapSource| -> Option<IWICBitmapSource> {
            let t = factory.CreateColorTransformer().ok()?;
            t.Initialize(s, &src, &dst, &GUID_WICPixelFormat32bppBGRA).ok()?;
            t.cast().ok()
        };
        // CMYK and grey pictures must go in as they are (their profiles describe those channels); everything else
        // goes in as straight BGRA, which keeps transparency.
        let fmt = source.GetPixelFormat().ok()?;
        let as_is = [GUID_WICPixelFormat32bppCMYK, GUID_WICPixelFormat64bppCMYK, GUID_WICPixelFormat8bppGray, GUID_WICPixelFormat16bppGray];
        if as_is.contains(&fmt)
            && let Some(t) = try_with(source)
        {
            return Some(t);
        }
        let conv = factory.CreateFormatConverter().ok()?;
        conv.Initialize(source, &GUID_WICPixelFormat32bppBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
        try_with(&conv.cast().ok()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Options, Source, decode_with};
    use windows::Win32::System::Com::StructuredStorage::{CreateStreamOnHGlobal, GetHGlobalFromStream};
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
    use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};

    const SRGB: [[f64; 3]; 3] = [[0.4360, 0.2225, 0.0139], [0.3851, 0.7169, 0.0971], [0.1431, 0.0606, 0.7141]];
    const P3: [[f64; 3]; 3] = [[0.5151, 0.2412, -0.0011], [0.2920, 0.6922, 0.0419], [0.1571, 0.0666, 0.7841]];

    /// A minimal matrix profile (ICC v2) with a plain gamma curve, or the sRGB curve as a table when `gamma` is 0.
    fn profile(prim: [[f64; 3]; 3], gamma: f64) -> Vec<u8> {
        let s15 = |v: f64| ((v * 65536.0).round() as i32).to_be_bytes();
        let xyz = |v: [f64; 3]| [b"XYZ \0\0\0\0".to_vec(), v.iter().flat_map(|x| s15(*x)).collect()].concat();
        let trc = if gamma > 0.0 {
            [&b"curv\0\0\0\0\0\0\0\x01"[..], &((gamma * 256.0).round() as u16).to_be_bytes(), &[0, 0]].concat()
        } else {
            let f = |x: f64| if x <= 0.04045 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) };
            let table = (0..1024).flat_map(|i| ((f(i as f64 / 1023.0) * 65535.0).round() as u16).to_be_bytes());
            b"curv\0\0\0\0\0\0\x04\0".iter().copied().chain(table).collect()
        };
        let mut desc = b"desc\0\0\0\0\0\0\0\x05test\0".to_vec();
        desc.resize(desc.len() + 78, 0);
        desc.resize(desc.len().next_multiple_of(4), 0);
        let tags: Vec<(&[u8; 4], Vec<u8>)> = vec![
            (b"desc", desc),
            (b"cprt", b"text\0\0\0\0none\0\0\0\0".to_vec()),
            (b"wtpt", xyz([0.9642, 1.0, 0.8249])),
            (b"rXYZ", xyz(prim[0])),
            (b"gXYZ", xyz(prim[1])),
            (b"bXYZ", xyz(prim[2])),
            (b"rTRC", trc.clone()),
            (b"gTRC", trc.clone()),
            (b"bTRC", trc),
        ];
        let mut p = vec![0u8; 128];
        p[8..12].copy_from_slice(&[2, 0x10, 0, 0]);
        p[12..16].copy_from_slice(b"mntr");
        p[16..20].copy_from_slice(b"RGB ");
        p[20..24].copy_from_slice(b"XYZ ");
        p[24..36].copy_from_slice(&[7, 0xEA, 0, 1, 0, 1, 0, 0, 0, 0, 0, 0]);
        p[36..40].copy_from_slice(b"acsp");
        for (i, v) in [0.9642, 1.0, 0.8249].into_iter().enumerate() {
            p[68 + i * 4..72 + i * 4].copy_from_slice(&s15(v));
        }
        p.extend_from_slice(&(tags.len() as u32).to_be_bytes());
        let mut at = 132 + tags.len() * 12;
        let mut body = vec![];
        for (sig, data) in &tags {
            p.extend_from_slice(*sig);
            p.extend_from_slice(&(at as u32).to_be_bytes());
            p.extend_from_slice(&(data.len() as u32).to_be_bytes());
            at += data.len();
            body.extend_from_slice(data);
        }
        p.extend(body);
        let n = p.len() as u32;
        p[..4].copy_from_slice(&n.to_be_bytes());
        p
    }

    /// Encodes pixels with an embedded profile.
    fn encode(container: &windows::core::GUID, fmt: windows::core::GUID, w: u32, h: u32, stride: u32, px: &[u8], icc: &[u8]) -> Vec<u8> {
        // SAFETY: WIC encoder into an HGLOBAL stream, read back under GlobalLock.
        unsafe {
            let f: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory2, None, CLSCTX_INPROC_SERVER).unwrap();
            let stream = CreateStreamOnHGlobal(Default::default(), true).unwrap();
            let enc = f.CreateEncoder(container, std::ptr::null()).unwrap();
            enc.Initialize(&stream, WICBitmapEncoderNoCache).unwrap();
            let mut frame = None;
            enc.CreateNewFrame(&mut frame, std::ptr::null_mut()).unwrap();
            let frame = frame.unwrap();
            frame.Initialize(None).unwrap();
            frame.SetSize(w, h).unwrap();
            let mut got = fmt;
            frame.SetPixelFormat(&mut got).unwrap();
            assert_eq!(got, fmt);
            let c = f.CreateColorContext().unwrap();
            c.InitializeFromMemory(icc).unwrap();
            frame.SetColorContexts(&[Some(c)]).unwrap();
            frame.WritePixels(h, stride, px).unwrap();
            frame.Commit().unwrap();
            enc.Commit().unwrap();
            let m = GetHGlobalFromStream(&stream).unwrap();
            let out = std::slice::from_raw_parts(GlobalLock(m) as *const u8, GlobalSize(m)).to_vec();
            let _ = GlobalUnlock(m);
            out
        }
    }

    fn first_pixel(bytes: &[u8], target: Option<&ColorTarget>) -> [u8; 4] {
        let i = decode_with(Source::Bytes(bytes), &Options { max_w: 100, max_h: 100, color: target }).unwrap();
        i.pixels[..4].try_into().unwrap()
    }

    fn near(a: [u8; 4], b: [u8; 4], tol: i32) -> bool {
        a.iter().zip(b).all(|(x, y)| (*x as i32 - y as i32).abs() <= tol)
    }

    #[test]
    fn recognises_srgb() {
        assert!(is_srgb(&profile(SRGB, 0.0)));
        // A plain 2.2 gamma differs from sRGB by several levels in the shadows.
        assert!(!is_srgb(&profile(SRGB, 2.2)));
        assert!(!is_srgb(&profile(SRGB, 1.0)));
        assert!(!is_srgb(&profile(P3, 2.2)));
        for junk in [&b""[..], b"acsp", &[0xFF; 200], &profile(SRGB, 0.0)[..150]] {
            assert!(!is_srgb(junk));
        }
        // The profile every Windows PC has.
        if let Ok(p) = std::fs::read(r"C:\Windows\System32\spool\drivers\color\sRGB Color Space Profile.icm") {
            assert!(is_srgb(&p));
            assert!(ColorTarget::from_icc(p).is_srgb());
        }
        assert!(!ColorTarget::from_icc(profile(P3, 2.2)).is_srgb());
        assert!(ColorTarget::from_icc(b"junk".to_vec()).is_srgb());
    }

    #[test]
    fn converts_wide_gamut_pictures_and_screens() {
        let _c = lbf_win::com::ComGuard::mta();
        let png = |px: [u8; 4], icc: &[u8]| encode(&GUID_ContainerFormatPng, GUID_WICPixelFormat32bppBGRA, 1, 1, 4, &px, icc);
        let p3 = profile(P3, 2.2);
        // Display P3 (200, 100, 50): in sRGB the red gets stronger, green and blue weaker (BGRA below).
        let pic = png([50, 100, 200, 255], &p3);
        assert_eq!(first_pixel(&pic, None), [50, 100, 200, 255], "unmanaged");
        let s = first_pixel(&pic, Some(&ColorTarget::srgb()));
        assert!(near(s, [24, 92, 216, 255], 4), "{s:?}");
        // A P3 picture on a P3 screen comes out unchanged; an sRGB one is toned down.
        let screen = ColorTarget::from_icc(p3.clone());
        let same = first_pixel(&pic, Some(&screen));
        assert!(near(same, [50, 100, 200, 255], 2), "{same:?}");
        let srgb_pic = png([0, 0, 255, 255], &profile(SRGB, 0.0));
        let red = first_pixel(&srgb_pic, Some(&screen));
        assert!(red[2] < 245 && red[1] > 30, "{red:?}");
        assert_eq!(first_pixel(&srgb_pic, Some(&ColorTarget::srgb())), [0, 0, 255, 255], "sRGB → sRGB is skipped");
        // Transparency survives (premultiplied output).
        let half = first_pixel(&png([50, 100, 200, 128], &p3), Some(&ColorTarget::srgb()));
        assert_eq!(half[3], 128);
        assert!(near(half, [12, 46, 108, 128], 3), "{half:?}");
    }

    /// Files for trying colour management in LBF View, and the time a 24-megapixel conversion takes:
    /// `LBF_SAMPLES=<dir> cargo test --release -p lbf-imaging color -- --ignored --nocapture`
    #[test]
    #[ignore = "writes sample files"]
    fn write_color_samples() {
        let _c = lbf_win::com::ComGuard::mta();
        let dir = std::path::PathBuf::from(std::env::var_os("LBF_SAMPLES").expect("LBF_SAMPLES"));
        let p3 = profile(P3, 2.2);
        std::fs::write(dir.join("p3.icm"), &p3).unwrap();
        let (w, h) = (6000u32, 4000u32);
        for (name, icc) in [("p3.jpg", &p3), ("srgb.jpg", &profile(SRGB, 0.0))] {
            let px = [50u8, 100, 200].repeat((w * h) as usize);
            let jpg = encode(&GUID_ContainerFormatJpeg, GUID_WICPixelFormat24bppBGR, w, h, w * 3, &px, icc);
            std::fs::write(dir.join(name), &jpg).unwrap();
            for (label, target) in [("off", None), ("sRGB screen", Some(ColorTarget::srgb())), ("P3 screen", Some(ColorTarget::from_icc(p3.clone())))] {
                let t = std::time::Instant::now();
                let i = decode_with(Source::Bytes(&jpg), &Options { max_w: 8192, max_h: 8192, color: target.as_ref() }).unwrap();
                println!("{name} {label}: {:?} in {} ms", &i.pixels[..4], t.elapsed().as_millis());
            }
        }
    }

    #[test]
    fn converts_cmyk() {
        let Ok(icc) = std::fs::read(r"C:\Windows\System32\spool\drivers\color\RSWOP.icm") else { return };
        let _c = lbf_win::com::ComGuard::mta();
        let px: Vec<u8> = [255u8, 0, 0, 0].repeat(16 * 16); // solid cyan ink
        let tif = encode(&GUID_ContainerFormatTiff, GUID_WICPixelFormat32bppCMYK, 16, 16, 64, &px, &icc);
        let p = first_pixel(&tif, Some(&ColorTarget::srgb()));
        // Printed cyan is a darker, bluer colour than screen cyan (0, 255, 255).
        assert!(p[0] > 180 && p[1] > 120 && p[1] < 210 && p[2] < 60, "{p:?}");
    }
}
