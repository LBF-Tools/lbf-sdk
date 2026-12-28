// SPDX-License-Identifier: MIT
//! Text-file encodings: BOM sniffing, UTF-8 validation, UTF-16 heuristics and
//! legacy code-page detection (`chardetng`, the detector used by Firefox), plus
//! lossless re-encoding on save. Line-ending detection lives here too.

use encoding_rs::{Encoding, UTF_8, UTF_16BE, UTF_16LE};

/// How a file was (or will be) encoded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextEncoding {
    pub encoding: &'static Encoding,
    pub bom: bool,
}

impl Default for TextEncoding {
    fn default() -> Self {
        TextEncoding { encoding: UTF_8, bom: false }
    }
}

impl TextEncoding {
    /// Display name, e.g. `UTF-8`, `UTF-8 BOM`, `UTF-16 LE`, `windows-1256`.
    pub fn label(&self) -> String {
        let base = match self.encoding.name() {
            "UTF-16LE" => "UTF-16 LE".to_string(),
            "UTF-16BE" => "UTF-16 BE".to_string(),
            n => n.to_string(),
        };
        if self.bom && self.encoding == UTF_8 { format!("{base} BOM") } else { base }
    }

    /// Looks up an encoding by WHATWG label (`windows-1256`, `shift_jis`, `utf-16le`, ...).
    pub fn from_label(label: &str, bom: bool) -> Option<TextEncoding> {
        Encoding::for_label(label.trim().as_bytes()).map(|encoding| TextEncoding { encoding, bom })
    }
}

/// Encodings offered in "reopen / save with encoding" menus.
pub const COMMON: &[&str] = &[
    "UTF-8",
    "UTF-16LE",
    "UTF-16BE",
    "windows-1252",
    "windows-1256",
    "windows-1251",
    "ISO-8859-1",
    "Shift_JIS",
    "EUC-JP",
    "GBK",
    "gb18030",
    "Big5",
    "EUC-KR",
    "KOI8-R",
];

fn looks_like_utf16(bytes: &[u8]) -> Option<&'static Encoding> {
    if bytes.len() < 4 || !bytes.len().is_multiple_of(2) {
        return None;
    }
    let sample = &bytes[..bytes.len().min(4096)];
    let pairs = sample.len() / 2;
    let even_zero = sample.chunks(2).filter(|c| c[0] == 0).count();
    let odd_zero = sample.chunks(2).filter(|c| c[1] == 0).count();
    // Mostly-ASCII UTF-16 text has a zero in every other byte.
    if odd_zero * 10 > pairs * 7 && even_zero * 10 < pairs {
        Some(UTF_16LE)
    } else if even_zero * 10 > pairs * 7 && odd_zero * 10 < pairs {
        Some(UTF_16BE)
    } else {
        None
    }
}

/// Decodes file bytes, detecting the encoding.
pub fn decode(bytes: &[u8]) -> (String, TextEncoding) {
    if let Some((enc, bom_len)) = Encoding::for_bom(bytes) {
        let (text, _) = enc.decode_without_bom_handling(&bytes[bom_len..]);
        return (text.into_owned(), TextEncoding { encoding: enc, bom: true });
    }
    // BOM-less UTF-16 is also valid UTF-8 (NUL bytes), so check it first.
    if let Some(enc) = looks_like_utf16(bytes) {
        let (text, _) = enc.decode_without_bom_handling(bytes);
        return (text.into_owned(), TextEncoding { encoding: enc, bom: false });
    }
    if let Ok(s) = std::str::from_utf8(bytes) {
        return (s.to_string(), TextEncoding::default());
    }
    let mut det = chardetng::EncodingDetector::new(chardetng::Iso2022JpDetection::Allow);
    det.feed(bytes, true);
    let enc = det.guess(None, chardetng::Utf8Detection::Deny);
    let (text, _) = enc.decode_without_bom_handling(bytes);
    (text.into_owned(), TextEncoding { encoding: enc, bom: false })
}

/// Decodes bytes with a specific encoding (for "reopen with encoding").
pub fn decode_with(bytes: &[u8], enc: TextEncoding) -> String {
    let body = match Encoding::for_bom(bytes) {
        Some((e, n)) if e == enc.encoding => &bytes[n..],
        _ => bytes,
    };
    enc.encoding.decode_without_bom_handling(body).0.into_owned()
}

/// Encodes `text`. Returns `None` if a character cannot be represented
/// (the caller should offer UTF-8 instead of silently losing text).
pub fn encode(text: &str, enc: TextEncoding) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() + 3);
    if enc.encoding == UTF_16LE || enc.encoding == UTF_16BE {
        let le = enc.encoding == UTF_16LE;
        if enc.bom {
            out.extend_from_slice(if le { &[0xFF, 0xFE] } else { &[0xFE, 0xFF] });
        }
        for u in text.encode_utf16() {
            out.extend_from_slice(&if le { u.to_le_bytes() } else { u.to_be_bytes() });
        }
        return Some(out);
    }
    if enc.encoding == UTF_8 {
        if enc.bom {
            out.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
        }
        out.extend_from_slice(text.as_bytes());
        return Some(out);
    }
    let (bytes, _, had_errors) = enc.encoding.encode(text);
    if had_errors { None } else { Some(bytes.into_owned()) }
}

/// Line-ending convention.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Eol {
    CrLf,
    Lf,
    Cr,
}

impl Eol {
    pub fn label(self) -> &'static str {
        match self {
            Eol::CrLf => "CRLF",
            Eol::Lf => "LF",
            Eol::Cr => "CR",
        }
    }
}

/// The dominant line ending (CRLF for files without line breaks, the Windows default).
pub fn detect_eol(text: &str) -> Eol {
    let (mut crlf, mut lf, mut cr) = (0usize, 0usize, 0usize);
    let b = text.as_bytes();
    let mut i = 0;
    while i < b.len().min(1 << 20) {
        match b[i] {
            b'\r' if b.get(i + 1) == Some(&b'\n') => {
                crlf += 1;
                i += 1;
            }
            b'\r' => cr += 1,
            b'\n' => lf += 1,
            _ => {}
        }
        i += 1;
    }
    if lf > crlf && lf >= cr {
        Eol::Lf
    } else if cr > crlf && cr > lf {
        Eol::Cr
    } else {
        Eol::CrLf
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf8_and_bom() {
        let (t, e) = decode("سلام".as_bytes());
        assert_eq!((t.as_str(), e.label().as_str()), ("سلام", "UTF-8"));
        let mut b = vec![0xEF, 0xBB, 0xBF];
        b.extend_from_slice(b"hi");
        let (t, e) = decode(&b);
        assert_eq!((t.as_str(), e.label().as_str()), ("hi", "UTF-8 BOM"));
        assert_eq!(encode("hi", e).unwrap(), b);
    }

    #[test]
    fn utf16_with_and_without_bom() {
        let enc = TextEncoding { encoding: UTF_16LE, bom: true };
        let bytes = encode("Hello, world", enc).unwrap();
        assert_eq!(decode(&bytes), ("Hello, world".to_string(), enc));
        let (t, e) = decode(&bytes[2..]);
        assert_eq!((t.as_str(), e.encoding), ("Hello, world", UTF_16LE));
    }

    #[test]
    fn legacy_persian_windows_1256() {
        // Legacy (pre-Unicode) Persian/Arabic text: windows-1256 has the Arabic yeh (ي), not the Persian one (ی).
        let text = "هذا نص عربي لاختبار اكتشاف الترميز. مرحبا بالعالم، الطقس جميل اليوم.";
        let w1256 = TextEncoding::from_label("windows-1256", false).unwrap();
        let bytes = encode(text, w1256).expect("representable");
        let (t, e) = decode(&bytes);
        assert_eq!(e.encoding.name(), "windows-1256");
        assert_eq!(t, text);
    }

    #[test]
    fn legacy_japanese_shift_jis() {
        let text = "これは日本語のテキストです。文字コードの判定を確認します。";
        let sjis = TextEncoding::from_label("shift_jis", false).unwrap();
        let (t, e) = decode(&encode(text, sjis).unwrap());
        assert_eq!(e.encoding.name(), "Shift_JIS");
        assert_eq!(t, text);
    }

    #[test]
    fn unrepresentable_is_refused() {
        assert!(encode("سلام", TextEncoding::from_label("windows-1252", false).unwrap()).is_none());
    }

    #[test]
    fn eol() {
        assert_eq!(detect_eol("a\r\nb\r\n"), Eol::CrLf);
        assert_eq!(detect_eol("a\nb\nc\r\n"), Eol::Lf);
        assert_eq!(detect_eol("one line"), Eol::CrLf);
    }
}
