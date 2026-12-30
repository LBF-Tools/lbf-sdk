// SPDX-License-Identifier: MIT
//! LBF Tools: image decoding with the Windows Imaging Component (WIC): every format Windows
//! has a codec for (JPEG, PNG, GIF, BMP, TIFF, ICO, JPEG-XR, and HEIC/AVIF/WebP/RAW
//! when their extensions are installed). Output is premultiplied BGRA for Direct2D.
//! Runs on worker threads (MTA); EXIF orientation is applied.

#[cfg(feature = "anim")]
mod anim;
mod color;

pub use color::{ColorTarget, is_srgb};

use std::path::Path;
use windows::Win32::Foundation::GENERIC_READ;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::core::{Interface, w};

/// File extensions offered for folder navigation.
pub const EXTENSIONS: &[&str] = &[
    "jpg", "jpeg", "jpe", "jfif", "png", "apng", "gif", "bmp", "dib", "tif", "tiff", "ico", "heic", "heif", "avif", "webp", "jxr", "wdp", "jxl", "dng", "cr2",
    "cr3", "nef", "arw", "raf", "orf", "rw2",
];

pub fn is_image(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| EXTENSIONS.iter().any(|x| x.eq_ignore_ascii_case(e)))
}

/// A decoded image in premultiplied BGRA (Direct2D's native format).
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
    /// Size before any downscaling (shown to the user).
    pub orig_width: u32,
    pub orig_height: u32,
}

fn orientation(frame: &IWICBitmapFrameDecode) -> u16 {
    // SAFETY: COM calls; PROPVARIANT owned and dropped here.
    unsafe {
        let Ok(reader) = frame.GetMetadataQueryReader() else { return 1 };
        let mut v = windows::Win32::System::Com::StructuredStorage::PROPVARIANT::default();
        if reader.GetMetadataByName(w!("System.Photo.Orientation"), &mut v).is_err() {
            return 1;
        }
        u16::try_from(&v).ok().unwrap_or(1)
    }
}

/// Turns a picture the way its EXIF orientation asks. In memory: WIC's own rotator fetches the picture again for
/// every few rows, which took 42 seconds for a 24-megapixel photo.
fn turn(px: &[u8], w: u32, h: u32, orientation: u16) -> (Vec<u8>, u32, u32) {
    let (w, h) = (w as usize, h as usize);
    let (nw, nh) = if orientation >= 5 { (h, w) } else { (w, h) };
    // Where the pixel shown at (x, y) is in the file.
    let from = |x: usize, y: usize| match orientation {
        2 => (w - 1 - x, y),
        3 => (w - 1 - x, h - 1 - y),
        4 => (x, h - 1 - y),
        5 => (y, x),
        6 => (y, h - 1 - x),
        7 => (w - 1 - y, h - 1 - x),
        8 => (w - 1 - y, x),
        _ => (x, y),
    };
    let src = px.as_chunks::<4>().0;
    let mut out = vec![0u8; nw * nh * 4];
    let dst = out.as_chunks_mut::<4>().0;
    // In small squares: a whole column at a time would miss the processor's cache with every pixel.
    const SQUARE: usize = 64;
    for top in (0..nh).step_by(SQUARE) {
        for left in (0..nw).step_by(SQUARE) {
            for y in top..(top + SQUARE).min(nh) {
                for x in left..(left + SQUARE).min(nw) {
                    let (sx, sy) = from(x, y);
                    dst[y * nw + x] = src[sy * w + sx];
                }
            }
        }
    }
    (out, nw as u32, nh as u32)
}

/// The picture to show: the first one, but the largest of an icon file (the first is often the smallest).
fn main_frame(decoder: &IWICBitmapDecoder) -> windows::core::Result<IWICBitmapFrameDecode> {
    // SAFETY: WIC calls with valid arguments.
    unsafe {
        let mut best = decoder.GetFrame(0)?;
        if decoder.GetContainerFormat().is_ok_and(|f| f == GUID_ContainerFormatIco) {
            let area = |f: &IWICBitmapFrameDecode| {
                let (mut w, mut h) = (0u32, 0u32);
                let _ = f.GetSize(&mut w, &mut h);
                u64::from(w) * u64::from(h)
            };
            for f in (1..decoder.GetFrameCount()?).filter_map(|i| decoder.GetFrame(i).ok()) {
                if area(&f) > area(&best) {
                    best = f;
                }
            }
        }
        Ok(best)
    }
}

/// The error for files that no decoder knows.
pub const NOT_A_PICTURE: &str = "not a picture, or in a format Windows cannot read";

fn message(e: windows::core::Error) -> String {
    // WINCODEC_ERR_COMPONENTNOTFOUND
    if e.code().0 as u32 == 0x8898_2F50 { NOT_A_PICTURE.into() } else { e.message() }
}

/// Where a picture comes from.
#[derive(Clone, Copy)]
pub enum Source<'a> {
    File(&'a Path),
    /// A whole file held in memory (a page of a comic book, a picture inside an e-mail).
    Bytes(&'a [u8]),
}

impl Source<'_> {
    /// Opens a WIC decoder. The second value is the memory the decoder reads from: keep it until the decoder is gone.
    fn decoder(&self, factory: &IWICImagingFactory) -> windows::core::Result<(IWICBitmapDecoder, Option<Vec<u8>>)> {
        // SAFETY: the path outlives the call; the caller keeps the memory block (its address does not change when moved).
        unsafe {
            match self {
                // Windows' decoders do not open longer paths.
                Source::File(p) if p.as_os_str().len() >= 260 => Source::Bytes(&std::fs::read(p)?).decoder(factory),
                Source::File(p) => {
                    let w = lbf_win::wide::wide_path(p);
                    Ok((factory.CreateDecoderFromFilename(windows::core::PCWSTR(w.as_ptr()), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)?, None))
                }
                Source::Bytes(b) => {
                    let data = b.to_vec();
                    let stream = factory.CreateStream()?;
                    stream.InitializeFromMemory(&data)?;
                    Ok((factory.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?, Some(data)))
                }
            }
        }
    }

    #[cfg(feature = "anim")]
    fn kind(&self) -> anim::Kind {
        match self {
            Source::File(p) => anim::sniff_file(p),
            Source::Bytes(b) => anim::sniff(b),
        }
    }

    #[cfg(feature = "anim")]
    fn bytes(&self) -> std::io::Result<std::borrow::Cow<'_, [u8]>> {
        Ok(match self {
            Source::File(p) => std::fs::read(p)?.into(),
            Source::Bytes(b) => (*b).into(),
        })
    }
}

/// How to decode.
#[derive(Clone, Copy)]
pub struct Options<'a> {
    /// The picture is scaled down to fit inside `max_w` × `max_h`.
    pub max_w: u32,
    pub max_h: u32,
    /// Convert colours for this screen; None leaves the pixel values as they are in the file.
    pub color: Option<&'a ColorTarget>,
}

fn wic() -> Result<IWICImagingFactory, String> {
    // SAFETY: plain COM activation.
    unsafe { CoCreateInstance(&CLSID_WICImagingFactory2, None, CLSCTX_INPROC_SERVER).map_err(|e| e.message()) }
}

/// Decodes `path`, downscaling so that neither side exceeds `max_side`.
pub fn decode(path: &Path, max_side: u32) -> Result<Image, String> {
    decode_box(path, max_side, max_side)
}

/// Decodes `path` to fit inside `max_w` × `max_h` (tall strips keep their full width).
pub fn decode_box(path: &Path, max_w: u32, max_h: u32) -> Result<Image, String> {
    decode_with(Source::File(path), &Options { max_w, max_h, color: None })
}

/// Decodes an image held in memory (e.g. a picture inside an e-mail).
pub fn decode_bytes(bytes: &[u8], max_side: u32) -> Result<Image, String> {
    decode_with(Source::Bytes(bytes), &Options { max_w: max_side, max_h: max_side, color: None })
}

/// Decodes a picture: scaled to fit, EXIF orientation applied, colours converted if asked.
pub fn decode_with(src: Source, opts: &Options) -> Result<Image, String> {
    let factory = wic()?;
    let r = src.decoder(&factory).map_err(message).and_then(|(d, _data)| decode_from(&factory, &d, opts));
    #[cfg(feature = "anim")]
    if let Err(e) = &r
        && matches!(src.kind(), anim::Kind::Webp | anim::Kind::AnimatedWebp)
    {
        let bytes = src.bytes().map_err(|_| e.clone())?;
        return webp_fallback(&bytes, opts.max_w, opts.max_h).map_err(|_| e.clone());
    }
    r
}

#[cfg(feature = "anim")]
/// WebP without the Windows codec (the "WebP Image Extensions" are missing): pure-Rust decode, WIC scaling.
fn webp_fallback(bytes: &[u8], max_w: u32, max_h: u32) -> Result<Image, String> {
    let (w, h, px) = anim::webp_still(bytes)?;
    from_pixels(w, h, px, max_w, max_h)
}

#[cfg(feature = "anim")]
/// Premultiplied BGRA → [`Image`], downscaled with WIC's high-quality cubic filter when needed.
fn from_pixels(w: u32, h: u32, px: Vec<u8>, max_w: u32, max_h: u32) -> Result<Image, String> {
    if w <= max_w && h <= max_h {
        return Ok(Image { width: w, height: h, pixels: px, orig_width: w, orig_height: h });
    }
    let s = (max_w as f64 / w as f64).min(max_h as f64 / h as f64);
    let (nw, nh) = (((w as f64 * s).round() as u32).max(1), ((h as f64 * s).round() as u32).max(1));
    // SAFETY: WIC reads `px`, which outlives the bitmap (CreateBitmapFromMemory copies it).
    unsafe {
        let factory: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory2, None, CLSCTX_INPROC_SERVER).map_err(|e| e.message())?;
        let bmp = factory.CreateBitmapFromMemory(w, h, &GUID_WICPixelFormat32bppPBGRA, w * 4, &px).map_err(|e| e.message())?;
        let scaler = factory.CreateBitmapScaler().map_err(|e| e.message())?;
        scaler.Initialize(&bmp, nw, nh, WICBitmapInterpolationModeHighQualityCubic).map_err(|e| e.message())?;
        let mut pixels = vec![0u8; (nw * nh * 4) as usize];
        scaler.CopyPixels(std::ptr::null(), nw * 4, &mut pixels).map_err(|e| e.message())?;
        Ok(Image { width: nw, height: nh, pixels, orig_width: w, orig_height: h })
    }
}

/// Encodes straight (not premultiplied) BGRA pixels as PNG — 24-bit when every pixel is opaque (smaller, and what
/// older consumers such as RichEdit draw reliably).
pub fn encode_png(width: u32, height: u32, bgra: &[u8]) -> Result<Vec<u8>, String> {
    use windows::Win32::System::Com::StructuredStorage::{CreateStreamOnHGlobal, GetHGlobalFromStream};
    use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
    // SAFETY: WIC encoder writing into an HGLOBAL stream; the memory is read under GlobalLock.
    unsafe {
        let factory: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory2, None, CLSCTX_INPROC_SERVER).map_err(|e| e.message())?;
        let stream = CreateStreamOnHGlobal(Default::default(), true).map_err(|e| e.message())?;
        let enc = factory.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null()).map_err(|e| e.message())?;
        enc.Initialize(&stream, WICBitmapEncoderNoCache).map_err(|e| e.message())?;
        let mut frame = None;
        enc.CreateNewFrame(&mut frame, std::ptr::null_mut()).map_err(|e| e.message())?;
        let frame = frame.ok_or("no frame")?;
        frame.Initialize(None).map_err(|e| e.message())?;
        frame.SetSize(width, height).map_err(|e| e.message())?;
        let opaque = bgra.as_chunks::<4>().0.iter().all(|p| p[3] == 255);
        let want = if opaque { GUID_WICPixelFormat24bppBGR } else { GUID_WICPixelFormat32bppBGRA };
        let mut fmt = want;
        frame.SetPixelFormat(&mut fmt).map_err(|e| e.message())?;
        if fmt != want {
            return Err("PNG encoder refused the pixel format".into());
        }
        if opaque {
            let bgr: Vec<u8> = bgra.as_chunks::<4>().0.iter().flat_map(|p| [p[0], p[1], p[2]]).collect();
            frame.WritePixels(height, width * 3, &bgr).map_err(|e| e.message())?;
        } else {
            frame.WritePixels(height, width * 4, bgra).map_err(|e| e.message())?;
        }
        frame.Commit().map_err(|e| e.message())?;
        enc.Commit().map_err(|e| e.message())?;
        let h = GetHGlobalFromStream(&stream).map_err(|e| e.message())?;
        let n = GlobalSize(h);
        let p = GlobalLock(h) as *const u8;
        if p.is_null() {
            return Err("lock failed".into());
        }
        let out = std::slice::from_raw_parts(p, n).to_vec();
        let _ = GlobalUnlock(h);
        Ok(out)
    }
}

/// The rest of the pipeline once a decoder exists: scaling, EXIF rotation, PBGRA conversion.
fn decode_from(factory: &IWICImagingFactory, decoder: &IWICBitmapDecoder, opts: &Options) -> Result<Image, String> {
    // SAFETY: standard WIC pipeline; all interfaces are local to this call.
    unsafe {
        let frame = main_frame(decoder).map_err(message)?;
        let orientation = orientation(&frame);
        let turned = (5..=8).contains(&orientation);
        // The limits are for the picture as it is shown.
        let (max_w, max_h) = if turned { (opts.max_h, opts.max_w) } else { (opts.max_w, opts.max_h) };
        let (mut w, mut h) = (0u32, 0u32);
        frame.GetSize(&mut w, &mut h).map_err(|e| e.message())?;
        let (ow, oh) = (w, h);
        let mut source: IWICBitmapSource = frame.cast().map_err(|e| e.message())?;
        if w > max_w || h > max_h {
            let s = (max_w as f64 / w as f64).min(max_h as f64 / h as f64);
            let (nw, nh) = (((w as f64 * s).round() as u32).max(1), ((h as f64 * s).round() as u32).max(1));
            let scaler = factory.CreateBitmapScaler().map_err(|e| e.message())?;
            scaler.Initialize(&source, nw, nh, WICBitmapInterpolationModeHighQualityCubic).map_err(|e| e.message())?;
            source = scaler.cast().map_err(|e| e.message())?;
        }
        if let Some(converted) = opts.color.and_then(|c| color::convert(factory, &frame, &source, c)) {
            source = converted;
        }
        let conv = factory.CreateFormatConverter().map_err(|e| e.message())?;
        conv.Initialize(&source, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).map_err(|e| e.message())?;
        conv.GetSize(&mut w, &mut h).map_err(|e| e.message())?;
        let stride = w * 4;
        let mut pixels = vec![0u8; (stride * h) as usize];
        conv.CopyPixels(std::ptr::null(), stride, &mut pixels).map_err(|e| e.message())?;
        if (2..=8).contains(&orientation) {
            (pixels, w, h) = turn(&pixels, w, h, orientation);
        }
        let (orig_width, orig_height) = if turned { (oh, ow) } else { (ow, oh) };
        Ok(Image { width: w, height: h, pixels, orig_width, orig_height })
    }
}

/// Pixel size as shown (EXIF orientation applied) and EXIF "date taken" (`YYYY:MM:DD HH:MM:SS`) without decoding pixels.
pub fn info(path: &Path) -> Option<(u32, u32, Option<String>)> {
    info_of(Source::File(path))
}

/// [`info`] for any source; the beginning of a file is usually enough.
pub fn info_of(src: Source) -> Option<(u32, u32, Option<String>)> {
    let factory = wic().ok()?;
    let (dec, _data) = src.decoder(&factory).ok()?;
    // SAFETY: WIC calls with valid arguments; interfaces are local.
    unsafe {
        let frame = main_frame(&dec).ok()?;
        let (mut w, mut h) = (0, 0);
        frame.GetSize(&mut w, &mut h).ok()?;
        if (5..=8).contains(&orientation(&frame)) {
            (w, h) = (h, w);
        }
        let mut date = None;
        if let Ok(reader) = frame.GetMetadataQueryReader() {
            for q in [w!("/app1/ifd/exif/{ushort=36867}"), w!("/ifd/exif/{ushort=36867}"), w!("System.Photo.DateTaken")] {
                let mut v = windows::Win32::System::Com::StructuredStorage::PROPVARIANT::default();
                if reader.GetMetadataByName(q, &mut v).is_ok() {
                    let s = v.to_string();
                    if !s.is_empty() {
                        date = Some(s);
                        break;
                    }
                }
            }
        }
        Some((w, h, date))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Writes a 3×2 BMP and decodes it through WIC.
    #[test]
    fn decodes_bmp() {
        let _com = lbf_win::com::ComGuard::mta();
        let (w, h) = (3u32, 2u32);
        let row = (w * 3).div_ceil(4) * 4;
        let mut bmp = Vec::new();
        let size = 54 + row * h;
        bmp.extend_from_slice(b"BM");
        bmp.extend_from_slice(&size.to_le_bytes());
        bmp.extend_from_slice(&[0, 0, 0, 0]);
        bmp.extend_from_slice(&54u32.to_le_bytes());
        bmp.extend_from_slice(&40u32.to_le_bytes());
        bmp.extend_from_slice(&(w as i32).to_le_bytes());
        bmp.extend_from_slice(&(h as i32).to_le_bytes());
        bmp.extend_from_slice(&1u16.to_le_bytes());
        bmp.extend_from_slice(&24u16.to_le_bytes());
        bmp.extend_from_slice(&[0; 24]);
        for _ in 0..h {
            for _ in 0..w {
                bmp.extend_from_slice(&[255, 0, 0]); // blue (BGR)
            }
            bmp.extend(std::iter::repeat_n(0, (row - w * 3) as usize));
        }
        let p = std::env::temp_dir().join(format!("lbfview-test-{}.bmp", std::process::id()));
        std::fs::write(&p, &bmp).unwrap();
        let img = decode(&p, 4096).unwrap();
        let _ = std::fs::remove_file(&p);
        assert_eq!((img.width, img.height), (3, 2));
        assert_eq!(&img.pixels[..4], &[255, 0, 0, 255]);
    }

    #[test]
    fn extension_filter() {
        assert!(is_image(Path::new("a.JPG")));
        assert!(!is_image(Path::new("a.txt")));
    }
}

#[cfg(test)]
mod memory_tests {
    use super::*;

    #[test]
    fn png_round_trip_in_memory() {
        let _c = lbf_win::com::ComGuard::mta();
        // 2×1: opaque red, opaque blue (BGRA).
        let png = encode_png(2, 1, &[0, 0, 255, 255, 255, 0, 0, 255]).unwrap();
        assert_eq!(&png[1..4], b"PNG");
        let img = decode_bytes(&png, 100).unwrap();
        assert_eq!((img.width, img.height), (2, 1));
        assert_eq!(&img.pixels[..4], &[0, 0, 255, 255]);
        assert!(decode_bytes(b"not an image", 100).is_err());
    }
}

/// One frame of an animation: the whole picture as it looks at that moment, and how long it stays.
pub struct Frame {
    pub image: Image,
    pub delay_ms: u32,
}

fn meta_u32(r: &IWICMetadataQueryReader, name: &str) -> Option<u32> {
    let w = lbf_win::wide(name);
    let mut v = windows::Win32::System::Com::StructuredStorage::PROPVARIANT::default();
    // SAFETY: metadata read into a PROPVARIANT we own.
    unsafe {
        r.GetMetadataByName(windows::core::PCWSTR(w.as_ptr()), &mut v).ok()?;
    }
    u32::try_from(&v).ok()
}

/// The frames of an animated picture (GIF; APNG and WebP with the `anim` feature), composed the way browsers show them: frame offsets,
/// transparency, delays and disposal. Empty when the file has one frame, or when it is larger than `max_side` (shown
/// still). Stops adding frames past `max_bytes` of pixels.
pub fn decode_frames(path: &Path, max_side: u32, max_bytes: usize) -> Result<Vec<Frame>, String> {
    decode_frames_of(Source::File(path), max_side, max_bytes)
}

/// [`decode_frames`] for any source.
pub fn decode_frames_of(src: Source, max_side: u32, max_bytes: usize) -> Result<Vec<Frame>, String> {
    #[cfg(feature = "anim")]
    match src.kind() {
        anim::Kind::Apng => return anim::apng_frames(&src.bytes().map_err(|e| e.to_string())?, max_side, max_bytes),
        anim::Kind::AnimatedWebp => return anim::webp_frames(&src.bytes().map_err(|e| e.to_string())?, max_side, max_bytes),
        anim::Kind::Webp => return Ok(vec![]),
        anim::Kind::Other => {}
    }
    let factory = wic()?;
    let (dec, _data) = src.decoder(&factory).map_err(|e| e.message())?;
    // SAFETY: standard WIC pipeline; interfaces and buffers are local.
    unsafe {
        let count = dec.GetFrameCount().map_err(|e| e.message())?;
        if count < 2 {
            return Ok(vec![]);
        }
        let first = dec.GetFrame(0).map_err(|e| e.message())?;
        let (mut fw0, mut fh0) = (0, 0);
        first.GetSize(&mut fw0, &mut fh0).map_err(|e| e.message())?;
        let gm = dec.GetMetadataQueryReader().ok();
        let (cw, ch) = match gm.as_ref() {
            Some(m) => (meta_u32(m, "/logscrdesc/Width").unwrap_or(fw0), meta_u32(m, "/logscrdesc/Height").unwrap_or(fh0)),
            None => (fw0, fh0),
        };
        if cw == 0 || ch == 0 || cw > max_side || ch > max_side {
            return Ok(vec![]);
        }
        let per = (cw * ch * 4) as usize;
        let mut canvas = vec![0u8; per];
        let mut frames = Vec::new();
        for i in 0..count {
            if (frames.len() + 1) * per > max_bytes {
                break;
            }
            let Ok(f) = dec.GetFrame(i) else { break };
            let m = f.GetMetadataQueryReader().ok();
            let get = |n: &str| m.as_ref().and_then(|m| meta_u32(m, n));
            let (left, top) = (get("/imgdesc/Left").unwrap_or(0), get("/imgdesc/Top").unwrap_or(0));
            let delay = get("/grctlext/Delay").unwrap_or(0);
            let disposal = get("/grctlext/Disposal").unwrap_or(0);
            let (mut fw, mut fh) = (0, 0);
            let _ = f.GetSize(&mut fw, &mut fh);
            let conv = factory.CreateFormatConverter().map_err(|e| e.message())?;
            conv.Initialize(&f, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).map_err(|e| e.message())?;
            let mut px = vec![0u8; (fw * fh * 4) as usize];
            conv.CopyPixels(std::ptr::null(), fw * 4, &mut px).map_err(|e| e.message())?;
            let previous = (disposal == 3).then(|| canvas.clone());
            // Premultiplied "over" onto the canvas, clipped to it.
            for y in 0..fh {
                let cy = top + y;
                if cy >= ch {
                    break;
                }
                for x in 0..fw {
                    let cx = left + x;
                    if cx >= cw {
                        break;
                    }
                    let s = ((y * fw + x) * 4) as usize;
                    let d = ((cy * cw + cx) * 4) as usize;
                    let a = px[s + 3] as u32;
                    if a == 255 {
                        canvas[d..d + 4].copy_from_slice(&px[s..s + 4]);
                    } else if a > 0 {
                        for k in 0..4 {
                            canvas[d + k] = (px[s + k] as u32 + canvas[d + k] as u32 * (255 - a) / 255).min(255) as u8;
                        }
                    }
                }
            }
            // Browsers treat 0–1 hundredths as "as fast as allowed": 100 ms.
            let delay_ms = if delay <= 1 { 100 } else { delay * 10 };
            frames.push(Frame { image: Image { width: cw, height: ch, pixels: canvas.clone(), orig_width: cw, orig_height: ch }, delay_ms });
            match disposal {
                2 => {
                    for y in top..(top + fh).min(ch) {
                        let row = ((y * cw + left.min(cw)) * 4) as usize;
                        let end = ((y * cw + (left + fw).min(cw)) * 4) as usize;
                        canvas[row..end].fill(0);
                    }
                }
                3 => {
                    if let Some(p) = previous {
                        canvas = p;
                    }
                }
                _ => {}
            }
        }
        Ok(frames)
    }
}

#[cfg(test)]
mod frame_tests {
    use super::*;

    /// A 2×1 GIF with two frames (red, then green) built by hand: GIF89a, a global palette, two graphic control
    /// extensions (20 ms and 0 = 100 ms) and two LZW-coded images.
    #[test]
    fn composes_gif_frames() {
        let _c = lbf_win::com::ComGuard::mta();
        let mut g: Vec<u8> = b"GIF89a".to_vec();
        g.extend_from_slice(&[2, 0, 1, 0, 0b1000_0000, 0, 0]); // 2×1, global table of 2 colours
        g.extend_from_slice(&[255, 0, 0, 0, 255, 0]); // red, green
        g.extend_from_slice(&[0x21, 0xFF, 11]);
        g.extend_from_slice(b"NETSCAPE2.0");
        g.extend_from_slice(&[3, 1, 0, 0, 0]); // loop forever
        for (delay, colour) in [(2u8, 0u8), (0, 1)] {
            g.extend_from_slice(&[0x21, 0xF9, 4, 0, delay, 0, 0, 0]); // graphic control: no disposal, delay
            g.extend_from_slice(&[0x2C, 0, 0, 0, 0, 2, 0, 1, 0, 0]); // image descriptor 2×1
            // LZW, min code size 2: clear(4), colour, colour, end(5) packed LSB-first in 3-bit codes.
            let codes = [4u32, colour as u32, colour as u32, 5];
            let mut bits = 0u32;
            let mut n = 0;
            let mut out = vec![];
            for c in codes {
                bits |= c << n;
                n += 3;
                while n >= 8 {
                    out.push((bits & 0xFF) as u8);
                    bits >>= 8;
                    n -= 8;
                }
            }
            if n > 0 {
                out.push(bits as u8);
            }
            g.push(2);
            g.push(out.len() as u8);
            g.extend_from_slice(&out);
            g.push(0);
        }
        g.push(0x3B);
        let p = std::env::temp_dir().join(format!("lbf-anim-{}.gif", std::process::id()));
        std::fs::write(&p, &g).unwrap();
        let frames = decode_frames(&p, 4096, 64 << 20).unwrap();
        let _ = std::fs::remove_file(&p);
        assert_eq!(frames.len(), 2);
        assert_eq!((frames[0].image.width, frames[0].image.height), (2, 1));
        assert_eq!(frames[0].delay_ms, 20);
        assert_eq!(frames[1].delay_ms, 100);
        assert_eq!(&frames[0].image.pixels[..4], &[0, 0, 255, 255]); // red (BGRA)
        assert_eq!(&frames[1].image.pixels[..4], &[0, 255, 0, 255]); // green
    }
}

#[cfg(test)]
mod orientation_tests {
    use super::*;
    use windows::Win32::System::Com::StructuredStorage::{CreateStreamOnHGlobal, GetHGlobalFromStream, PROPVARIANT};

    /// Red, green / blue, white, stored with an orientation.
    fn sample(container: &windows::core::GUID, key: windows::core::PCWSTR, orientation: u16) -> windows::core::Result<Vec<u8>> {
        use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
        let (w, h) = (128u32, 64u32);
        let px: Vec<u8> = (0..w * h)
            .flat_map(|i| match (i % w < w / 2, i / w < h / 2) {
                (true, true) => [0, 0, 255],
                (false, true) => [0, 255, 0],
                (true, false) => [255, 0, 0],
                _ => [255; 3],
            })
            .collect();
        // SAFETY: WIC encoder writing into memory that is copied under a lock.
        unsafe {
            let factory: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory2, None, CLSCTX_INPROC_SERVER)?;
            let stream = CreateStreamOnHGlobal(Default::default(), true)?;
            let enc = factory.CreateEncoder(container, std::ptr::null())?;
            enc.Initialize(&stream, WICBitmapEncoderNoCache)?;
            let mut frame = None;
            enc.CreateNewFrame(&mut frame, std::ptr::null_mut())?;
            let frame = frame.unwrap();
            frame.Initialize(None)?;
            frame.SetSize(w, h)?;
            let mut fmt = GUID_WICPixelFormat24bppBGR;
            frame.SetPixelFormat(&mut fmt)?;
            frame.GetMetadataQueryWriter()?.SetMetadataByName(key, &PROPVARIANT::from(orientation))?;
            let bmp = factory.CreateBitmapFromMemory(w, h, &GUID_WICPixelFormat24bppBGR, w * 3, &px)?;
            frame.WriteSource(&bmp, std::ptr::null())?;
            frame.Commit()?;
            enc.Commit()?;
            let g = GetHGlobalFromStream(&stream)?;
            let out = std::slice::from_raw_parts(GlobalLock(g) as *const u8, GlobalSize(g)).to_vec();
            let _ = GlobalUnlock(g);
            Ok(out)
        }
    }

    fn corners(i: &Image) -> String {
        let at = |x: u32, y: u32| {
            let o = ((y * i.width + x) * 4) as usize;
            match [i.pixels[o] > 128, i.pixels[o + 1] > 128, i.pixels[o + 2] > 128] {
                [false, false, true] => 'R',
                [false, true, false] => 'G',
                [true, false, false] => 'B',
                [true, true, true] => 'W',
                _ => '?',
            }
        };
        let (x, y) = (i.width / 4, i.height / 4);
        [at(x, y), at(3 * x, y), at(x, 3 * y), at(3 * x, 3 * y)].iter().collect()
    }

    /// Top left, top right, bottom left, bottom right after turning, by the EXIF definition.
    const SHOWN: [&str; 8] = ["RGBW", "GRWB", "WBGR", "BWRG", "RBGW", "BRWG", "WGBR", "GWRB"];

    #[test]
    fn every_orientation() {
        let _c = lbf_win::com::ComGuard::mta();
        for (o, want) in (1..=8u16).zip(SHOWN) {
            let jpg = sample(&GUID_ContainerFormatJpeg, w!("/app1/ifd/{ushort=274}"), o).unwrap();
            let size = if o < 5 { (128, 64) } else { (64, 128) };
            let i = decode_bytes(&jpg, 1000).unwrap();
            assert_eq!((corners(&i).as_str(), i.width, i.height, i.orig_width, i.orig_height), (want, size.0, size.1, size.0, size.1), "{o}");
            assert_eq!(info_of(Source::Bytes(&jpg)).map(|x| (x.0, x.1)), Some(size), "{o}");
            // The limit counts for the width as shown.
            let small = decode_with(Source::Bytes(&jpg), &Options { max_w: 32, max_h: 1000, color: Some(&ColorTarget::srgb()) }).unwrap();
            assert_eq!((small.width, small.orig_width), (32, size.0), "{o}");
        }
    }

    #[test]
    fn long_paths_and_no_pictures() {
        let _c = lbf_win::com::ComGuard::mta();
        let root = std::env::temp_dir().join(format!("lbf-imaging-{}", std::process::id()));
        let dir = (0..4).fold(root.clone(), |d, _| d.join("a folder with a long name ".repeat(3).trim()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("p.png"), encode_png(2, 1, &[0, 0, 255, 255, 255, 0, 0, 255]).unwrap()).unwrap();
        assert!(dir.as_os_str().len() > 260);
        assert_eq!(decode(&dir.join("p.png"), 100).map(|i| i.width), Ok(2));
        std::fs::write(root.join("x.jpg"), "no picture").unwrap();
        assert_eq!(decode(&root.join("x.jpg"), 100).map(|i| i.width), Err(NOT_A_PICTURE.to_string()));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// HEIC needs Windows extensions that build machines do not have.
    #[test]
    #[ignore = "needs the HEIF and HEVC extensions"]
    fn heic_orientation() {
        let _c = lbf_win::com::ComGuard::mta();
        for (o, want) in (1..=8u16).zip(SHOWN) {
            match sample(&GUID_ContainerFormatHeif, w!("System.Photo.Orientation"), o) {
                Ok(d) => {
                    let i = decode_bytes(&d, 1000).unwrap();
                    println!("{o}: shown {} {}x{}, wanted {want}", corners(&i), i.width, i.height);
                }
                Err(e) => println!("{o}: cannot write: {e}"),
            }
        }
    }
}
