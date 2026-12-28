// SPDX-License-Identifier: MIT
//! Animated PNG and WebP, which WIC only shows as their first frame, plus a WebP still fallback for machines
//! without the WebP codec. Decoded with the pure-Rust `png` and `image-webp` crates (MIT/Apache-2.0).

use crate::{Frame, Image};
use std::io::{Cursor, Read, Seek, SeekFrom};
use std::path::Path;

/// What a file's first bytes say about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    /// A PNG with an `acTL` chunk before its image data.
    Apng,
    /// A WebP with the animation flag.
    AnimatedWebp,
    Webp,
    Other,
}

/// Reads only chunk headers (seeking over chunk bodies), so a 50 MB still PNG costs a few reads.
pub(crate) fn sniff_file(path: &Path) -> Kind {
    let Ok(mut f) = std::fs::File::open(path) else { return Kind::Other };
    let mut head = [0u8; 32];
    let Ok(n) = read_up_to(&mut f, &mut head) else { return Kind::Other };
    let head = &head[..n];
    if head.starts_with(b"\x89PNG\r\n\x1a\n") {
        return if png_has_actl(&mut f) { Kind::Apng } else { Kind::Other };
    }
    webp_kind(head)
}

/// Same as [`sniff_file`] for bytes in memory.
pub(crate) fn sniff(bytes: &[u8]) -> Kind {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return if png_has_actl(&mut Cursor::new(bytes)) { Kind::Apng } else { Kind::Other };
    }
    webp_kind(&bytes[..bytes.len().min(32)])
}

fn read_up_to(r: &mut impl Read, buf: &mut [u8]) -> std::io::Result<usize> {
    let mut n = 0;
    while n < buf.len() {
        match r.read(&mut buf[n..])? {
            0 => break,
            k => n += k,
        }
    }
    Ok(n)
}

fn png_has_actl(r: &mut (impl Read + Seek)) -> bool {
    if r.seek(SeekFrom::Start(8)).is_err() {
        return false;
    }
    let mut hdr = [0u8; 8];
    for _ in 0..4096 {
        if read_up_to(r, &mut hdr).ok() != Some(8) {
            return false;
        }
        let len = u32::from_be_bytes([hdr[0], hdr[1], hdr[2], hdr[3]]) as i64;
        match &hdr[4..8] {
            b"acTL" => return true,
            b"IDAT" | b"IEND" => return false,
            _ => {}
        }
        if r.seek(SeekFrom::Current(len + 4)).is_err() {
            return false;
        }
    }
    false
}

fn webp_kind(head: &[u8]) -> Kind {
    if head.len() < 16 || &head[0..4] != b"RIFF" || &head[8..12] != b"WEBP" {
        return Kind::Other;
    }
    // VP8X header: flags byte right after the chunk size; bit 1 = animation.
    if &head[12..16] == b"VP8X" && head.len() > 20 && head[20] & 0x02 != 0 { Kind::AnimatedWebp } else { Kind::Webp }
}

/// Straight RGBA → premultiplied BGRA, in place.
fn premultiply_to_bgra(px: &mut [u8]) {
    for p in px.as_chunks_mut::<4>().0 {
        let a = p[3] as u32;
        let (r, g, b) = (p[0] as u32, p[1] as u32, p[2] as u32);
        if a == 255 {
            p[0] = b as u8;
            p[2] = r as u8;
        } else {
            p[0] = ((b * a + 127) / 255) as u8;
            p[1] = ((g * a + 127) / 255) as u8;
            p[2] = ((r * a + 127) / 255) as u8;
        }
    }
}

/// Any 8-bit layout the decoders produce → straight RGBA.
fn to_rgba(src: &[u8], samples: usize, w: usize, h: usize, stride: usize) -> Vec<u8> {
    let mut out = vec![0u8; w * h * 4];
    for y in 0..h {
        let row = &src[y * stride..y * stride + w * samples];
        let dst = &mut out[y * w * 4..(y + 1) * w * 4];
        for x in 0..w {
            let s = &row[x * samples..x * samples + samples];
            let d = &mut dst[x * 4..x * 4 + 4];
            match samples {
                1 => d.copy_from_slice(&[s[0], s[0], s[0], 255]),
                2 => d.copy_from_slice(&[s[0], s[0], s[0], s[1]]),
                3 => d.copy_from_slice(&[s[0], s[1], s[2], 255]),
                _ => d.copy_from_slice(&s[..4]),
            }
        }
    }
    out
}

/// Delays below ~20 ms are treated as 100 ms, the way browsers do.
fn clamp_delay(ms: u32) -> u32 {
    if ms <= 10 { 100 } else { ms }
}

/// Composes an APNG's frames (offsets, blend source/over, dispose none/background/previous).
pub(crate) fn apng_frames(bytes: &[u8], max_side: u32, max_bytes: usize) -> Result<Vec<Frame>, String> {
    let mut dec = png::Decoder::new(Cursor::new(bytes));
    dec.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = dec.read_info().map_err(|e| e.to_string())?;
    let (cw, ch) = (reader.info().width, reader.info().height);
    let Some(actl) = reader.info().animation_control else { return Ok(vec![]) };
    if actl.num_frames < 2 || cw == 0 || ch == 0 || cw > max_side || ch > max_side {
        return Ok(vec![]);
    }
    let per = (cw * ch * 4) as usize;
    let mut buf = vec![0u8; reader.output_buffer_size().ok_or("image too large")?];
    let mut canvas = vec![0u8; per]; // premultiplied BGRA
    let mut frames: Vec<Frame> = Vec::new();
    while frames.len() < actl.num_frames as usize {
        if (frames.len() + 1) * per > max_bytes {
            break;
        }
        let Ok(out) = reader.next_frame(&mut buf) else { break };
        // A default image without an fcTL in front is a fallback for old viewers, not part of the animation.
        let Some(fc) = reader.info().frame_control else { continue };
        let samples = out.color_type.samples();
        let mut px = to_rgba(&buf, samples, out.width as usize, out.height as usize, out.line_size);
        premultiply_to_bgra(&mut px);
        let first = frames.is_empty();
        let (left, top, fw, fh) = (fc.x_offset, fc.y_offset, out.width, out.height);
        let mut dispose = fc.dispose_op;
        if first && dispose == png::DisposeOp::Previous {
            dispose = png::DisposeOp::Background;
        }
        let previous = (dispose == png::DisposeOp::Previous).then(|| canvas.clone());
        let over = fc.blend_op == png::BlendOp::Over;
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
                if !over || a == 255 {
                    canvas[d..d + 4].copy_from_slice(&px[s..s + 4]);
                } else if a > 0 {
                    for k in 0..4 {
                        canvas[d + k] = (px[s + k] as u32 + canvas[d + k] as u32 * (255 - a) / 255).min(255) as u8;
                    }
                }
            }
        }
        let den = if fc.delay_den == 0 { 100 } else { fc.delay_den as u32 };
        let delay_ms = clamp_delay(fc.delay_num as u32 * 1000 / den);
        frames.push(Frame { image: Image { width: cw, height: ch, pixels: canvas.clone(), orig_width: cw, orig_height: ch }, delay_ms });
        match dispose {
            png::DisposeOp::Background => {
                for y in top..(top + fh).min(ch) {
                    let row = ((y * cw + left.min(cw)) * 4) as usize;
                    let end = ((y * cw + (left + fw).min(cw)) * 4) as usize;
                    canvas[row..end].fill(0);
                }
            }
            png::DisposeOp::Previous => {
                if let Some(p) = previous {
                    canvas = p;
                }
            }
            png::DisposeOp::None => {}
        }
    }
    Ok(if frames.len() < 2 { vec![] } else { frames })
}

/// An animated WebP's frames (the decoder composes them onto its canvas).
pub(crate) fn webp_frames(bytes: &[u8], max_side: u32, max_bytes: usize) -> Result<Vec<Frame>, String> {
    let mut dec = image_webp::WebPDecoder::new(Cursor::new(bytes)).map_err(|e| e.to_string())?;
    if !dec.is_animated() || dec.num_frames() < 2 {
        return Ok(vec![]);
    }
    let (cw, ch) = dec.dimensions();
    if cw == 0 || ch == 0 || cw > max_side || ch > max_side {
        return Ok(vec![]);
    }
    let samples = if dec.has_alpha() { 4 } else { 3 };
    let per = (cw * ch * 4) as usize;
    let mut buf = vec![0u8; dec.output_buffer_size().ok_or("image too large")?];
    let mut frames = Vec::new();
    for _ in 0..dec.num_frames() {
        if (frames.len() + 1) * per > max_bytes {
            break;
        }
        let Ok(ms) = dec.read_frame(&mut buf) else { break };
        let mut px = to_rgba(&buf, samples, cw as usize, ch as usize, cw as usize * samples);
        premultiply_to_bgra(&mut px);
        frames.push(Frame { image: Image { width: cw, height: ch, pixels: px, orig_width: cw, orig_height: ch }, delay_ms: clamp_delay(ms) });
    }
    Ok(if frames.len() < 2 { vec![] } else { frames })
}

/// A WebP still (or an animation's first frame) as premultiplied BGRA: `(width, height, pixels)`.
pub(crate) fn webp_still(bytes: &[u8]) -> Result<(u32, u32, Vec<u8>), String> {
    let mut dec = image_webp::WebPDecoder::new(Cursor::new(bytes)).map_err(|e| e.to_string())?;
    let (w, h) = dec.dimensions();
    let samples = if dec.has_alpha() { 4 } else { 3 };
    let mut buf = vec![0u8; dec.output_buffer_size().ok_or("image too large")?];
    if dec.is_animated() {
        dec.read_frame(&mut buf).map_err(|e| e.to_string())?;
    } else {
        dec.read_image(&mut buf).map_err(|e| e.to_string())?;
    }
    let mut px = to_rgba(&buf, samples, w as usize, h as usize, w as usize * samples);
    premultiply_to_bgra(&mut px);
    Ok((w, h, px))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn crc(data: &[u8]) -> u32 {
        let mut c = 0xFFFF_FFFFu32;
        for &b in data {
            c ^= b as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
            }
        }
        !c
    }

    fn chunk(out: &mut Vec<u8>, kind: &[u8], body: &[u8]) {
        out.extend_from_slice(&(body.len() as u32).to_be_bytes());
        let mut t = kind.to_vec();
        t.extend_from_slice(body);
        out.extend_from_slice(&t);
        out.extend_from_slice(&crc(&t).to_be_bytes());
    }

    /// Stored (uncompressed) zlib stream.
    fn zlib_stored(raw: &[u8]) -> Vec<u8> {
        let mut z = vec![0x78, 0x01, 1];
        z.extend_from_slice(&(raw.len() as u16).to_le_bytes());
        z.extend_from_slice(&(!(raw.len() as u16)).to_le_bytes());
        z.extend_from_slice(raw);
        let (mut a, mut b) = (1u32, 0u32);
        for &x in raw {
            a = (a + x as u32) % 65521;
            b = (b + a) % 65521;
        }
        z.extend_from_slice(&((b << 16) | a).to_be_bytes());
        z
    }

    fn fctl(seq: u32, w: u32, h: u32, x: u32, delay: u16, dispose: u8, blend: u8) -> Vec<u8> {
        let mut f = vec![];
        for v in [seq, w, h, x, 0] {
            f.extend_from_slice(&v.to_be_bytes());
        }
        f.extend_from_slice(&delay.to_be_bytes());
        f.extend_from_slice(&100u16.to_be_bytes());
        f.extend_from_slice(&[dispose, blend]);
        f
    }

    /// A 2×1 RGBA APNG: frame 0 red over the whole canvas (50 ms), frame 1 a half-transparent blue pixel at x=1
    /// blended over (0 delay → 100 ms).
    fn sample_apng() -> Vec<u8> {
        let mut p = b"\x89PNG\r\n\x1a\n".to_vec();
        let mut ihdr = vec![];
        ihdr.extend_from_slice(&2u32.to_be_bytes());
        ihdr.extend_from_slice(&1u32.to_be_bytes());
        ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
        chunk(&mut p, b"IHDR", &ihdr);
        let mut actl = 2u32.to_be_bytes().to_vec();
        actl.extend_from_slice(&0u32.to_be_bytes());
        chunk(&mut p, b"acTL", &actl);
        chunk(&mut p, b"fcTL", &fctl(0, 2, 1, 0, 5, 0, 0));
        chunk(&mut p, b"IDAT", &zlib_stored(&[0, 255, 0, 0, 255, 255, 0, 0, 255]));
        chunk(&mut p, b"fcTL", &fctl(1, 1, 1, 1, 0, 0, 1));
        let mut fdat = 2u32.to_be_bytes().to_vec();
        fdat.extend_from_slice(&zlib_stored(&[0, 0, 0, 255, 128]));
        chunk(&mut p, b"fdAT", &fdat);
        chunk(&mut p, b"IEND", &[]);
        p
    }

    #[test]
    fn composes_apng() {
        let bytes = sample_apng();
        assert_eq!(sniff(&bytes), Kind::Apng);
        let frames = apng_frames(&bytes, 4096, 1 << 20).unwrap();
        assert_eq!(frames.len(), 2);
        assert_eq!(frames[0].delay_ms, 50);
        assert_eq!(frames[1].delay_ms, 100);
        assert_eq!(&frames[0].image.pixels, &[0, 0, 255, 255, 0, 0, 255, 255]);
        // Pixel 1: premultiplied blue (128) over red → B 128, R 255·127/255 = 127.
        assert_eq!(&frames[1].image.pixels[..4], &[0, 0, 255, 255]);
        assert_eq!(&frames[1].image.pixels[4..], &[128, 0, 127, 255]);
        // Too large for the caller's limit: shown still.
        assert!(apng_frames(&bytes, 1, 1 << 20).unwrap().is_empty());
    }

    #[test]
    fn sniffs_files_and_webp_headers() {
        let p = std::env::temp_dir().join(format!("lbf-apng-{}.png", std::process::id()));
        std::fs::write(&p, sample_apng()).unwrap();
        assert_eq!(sniff_file(&p), Kind::Apng);
        let _ = std::fs::remove_file(&p);
        let mut vp8x = b"RIFF\0\0\0\0WEBPVP8X\x0a\0\0\0".to_vec();
        vp8x.extend_from_slice(&[0x12, 0, 0, 0]);
        assert_eq!(sniff(&vp8x), Kind::AnimatedWebp);
        vp8x[20] = 0x10;
        assert_eq!(sniff(&vp8x), Kind::Webp);
        assert_eq!(sniff(b"GIF89a"), Kind::Other);
    }

    /// A solid-colour lossless (VP8L) image: every prefix code is a one-symbol "simple" code, so pixels take no bits.
    fn vp8l_solid(w: u32, h: u32, rgba: [u8; 4]) -> Vec<u8> {
        let mut bits: Vec<(u32, u32)> = vec![(w - 1, 14), (h - 1, 14), (1, 1), (0, 3), (0, 1), (0, 1), (0, 1)];
        for sym in [rgba[1], rgba[0], rgba[2], rgba[3], 0] {
            bits.extend_from_slice(&[(1, 1), (0, 1), (1, 1), (sym as u32, 8)]);
        }
        let mut out = vec![0x2f];
        let (mut acc, mut n) = (0u64, 0);
        for (v, len) in bits {
            acc |= (v as u64) << n;
            n += len;
            while n >= 8 {
                out.push(acc as u8);
                acc >>= 8;
                n -= 8;
            }
        }
        if n > 0 {
            out.push(acc as u8);
        }
        out
    }

    fn riff_chunk(out: &mut Vec<u8>, kind: &[u8], body: &[u8]) {
        out.extend_from_slice(kind);
        out.extend_from_slice(&(body.len() as u32).to_le_bytes());
        out.extend_from_slice(body);
        if body.len() % 2 == 1 {
            out.push(0);
        }
    }

    fn u24(v: u32) -> [u8; 3] {
        [v as u8, (v >> 8) as u8, (v >> 16) as u8]
    }

    /// A 2×1 animated WebP: red for 40 ms, then green (0 ms → 100 ms).
    fn sample_webp() -> Vec<u8> {
        let mut body = b"WEBP".to_vec();
        let mut vp8x = vec![0x12, 0, 0, 0];
        vp8x.extend_from_slice(&u24(1));
        vp8x.extend_from_slice(&u24(0));
        riff_chunk(&mut body, b"VP8X", &vp8x);
        riff_chunk(&mut body, b"ANIM", &[0, 0, 0, 0, 0, 0]);
        for (rgba, ms) in [([255, 0, 0, 255], 40), ([0, 255, 0, 255], 0)] {
            let mut f = vec![];
            for v in [0, 0, 1, 0, ms] {
                f.extend_from_slice(&u24(v));
            }
            f.push(0b10); // no blending, no disposal
            riff_chunk(&mut f, b"VP8L", &vp8l_solid(2, 1, rgba));
            riff_chunk(&mut body, b"ANMF", &f);
        }
        let mut out = b"RIFF".to_vec();
        out.extend_from_slice(&(body.len() as u32).to_le_bytes());
        out.extend_from_slice(&body);
        out
    }

    #[test]
    fn decodes_animated_webp() {
        let _c = lbf_win::com::ComGuard::mta();
        let bytes = sample_webp();
        assert_eq!(sniff(&bytes), Kind::AnimatedWebp);
        let frames = webp_frames(&bytes, 4096, 1 << 20).unwrap();
        assert_eq!(frames.len(), 2);
        assert_eq!((frames[0].delay_ms, frames[1].delay_ms), (40, 100));
        assert_eq!(&frames[0].image.pixels, &[0, 0, 255, 255, 0, 0, 255, 255]);
        assert_eq!(&frames[1].image.pixels[..4], &[0, 255, 0, 255]);
        let (w, h, px) = webp_still(&bytes).unwrap();
        assert_eq!((w, h, &px[..4]), (2, 1, &[0u8, 0, 255, 255][..]));
        // Still WebP fallback through the public API (WIC may or may not have the codec; either way it decodes).
        let img = crate::decode_bytes(&bytes, 4096).unwrap();
        assert_eq!((img.width, img.height), (2, 1));
    }

    /// Writes visible samples for a manual look: `LBF_ANIM_SAMPLES=<dir> cargo test -p lbf-imaging -- --ignored`.
    #[test]
    #[ignore]
    fn write_samples() {
        let Some(dir) = std::env::var_os("LBF_ANIM_SAMPLES").map(std::path::PathBuf::from) else { return };
        let (w, h) = (240u32, 160u32);
        let mut out = std::io::BufWriter::new(std::fs::File::create(dir.join("moving.png")).unwrap());
        let mut enc = png::Encoder::new(&mut out, w, h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.set_animated(8, 0).unwrap();
        enc.set_frame_delay(12, 100).unwrap();
        let mut wr = enc.write_header().unwrap();
        for i in 0..8u32 {
            let mut px = vec![0u8; (w * h * 4) as usize];
            for y in 0..h {
                for x in 0..w {
                    let d = ((y * w + x) * 4) as usize;
                    let inside = x >= i * 25 && x < i * 25 + 40 && (60..100).contains(&y);
                    px[d..d + 4].copy_from_slice(if inside { &[230, 60, 40, 255] } else { &[40, 90, 200, 255] });
                }
            }
            wr.write_image_data(&px).unwrap();
        }
        wr.finish().unwrap();
        drop(out);
        let mut body = b"WEBP".to_vec();
        let mut vp8x = vec![0x12, 0, 0, 0];
        vp8x.extend_from_slice(&u24(w - 1));
        vp8x.extend_from_slice(&u24(h - 1));
        riff_chunk(&mut body, b"VP8X", &vp8x);
        riff_chunk(&mut body, b"ANIM", &[0, 0, 0, 0, 0, 0]);
        for rgba in [[220, 40, 40, 255], [40, 180, 60, 255], [40, 80, 220, 255]] {
            let mut f = vec![];
            for v in [0, 0, w - 1, h - 1, 400] {
                f.extend_from_slice(&u24(v));
            }
            f.push(0b10);
            riff_chunk(&mut f, b"VP8L", &vp8l_solid(w, h, rgba));
            riff_chunk(&mut body, b"ANMF", &f);
        }
        let mut webp = b"RIFF".to_vec();
        webp.extend_from_slice(&(body.len() as u32).to_le_bytes());
        webp.extend_from_slice(&body);
        std::fs::write(dir.join("colours.webp"), webp).unwrap();
    }

    #[test]
    fn premultiplies() {
        let mut px = vec![255, 0, 0, 128, 10, 20, 30, 255];
        premultiply_to_bgra(&mut px);
        assert_eq!(px, vec![0, 0, 128, 128, 30, 20, 10, 255]);
    }
}
