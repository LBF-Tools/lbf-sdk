// SPDX-License-Identifier: MIT
//! Checksum files: GNU coreutils (`<hex>  <path>` / `<hex> *<path>`),
//! BSD tagged (`SHA256 (<path>) = <hex>`) and SFV (`<path> <crc32>`).

use crate::algo::Algorithm;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChecksumFormat {
    /// `hex  path` (text mode) — what `sha256sum` writes.
    Gnu,
    /// `ALGO (path) = hex` — what `shasum --tag` / BSD tools write.
    Bsd,
    /// `path crc32` — Simple File Verification.
    Sfv,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChecksumEntry {
    pub algorithm: Algorithm,
    pub hex: String,
    /// Path as written in the file (relative paths are relative to the checksum file's folder).
    pub path: String,
}

/// Parses checksum-file text. `default_algo` is used for GNU lines (often implied
/// by the file name); when `None`, it is inferred from the digest length,
/// preferring SHA-256 over BLAKE3 for 64-char digests.
pub fn parse(text: &str, default_algo: Option<Algorithm>) -> Vec<ChecksumEntry> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut out = Vec::new();
    for raw in text.lines() {
        let line = raw.trim_end_matches('\r');
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') || t.starts_with(';') {
            continue;
        }
        if let Some(e) = parse_bsd(t) {
            out.push(e);
            continue;
        }
        if default_algo == Some(Algorithm::Crc32)
            && let Some(e) = parse_sfv(t)
        {
            out.push(e);
            continue;
        }
        if let Some(e) = parse_gnu(line, default_algo) {
            out.push(e);
            continue;
        }
        if let Some(e) = parse_sfv(t) {
            out.push(e);
        }
    }
    out
}

fn parse_bsd(t: &str) -> Option<ChecksumEntry> {
    let open = t.find(" (")?;
    let close = t.rfind(") = ")?;
    if close <= open {
        return None;
    }
    let algorithm = Algorithm::parse(&t[..open])?;
    let path = t[open + 2..close].to_string();
    let hex = t[close + 4..].trim().to_ascii_lowercase();
    valid(&hex, algorithm).then_some(ChecksumEntry { algorithm, hex, path })
}

fn parse_gnu(line: &str, default_algo: Option<Algorithm>) -> Option<ChecksumEntry> {
    // GNU escapes names containing '\' or newline by prefixing the line with '\'.
    let (escaped, line) = match line.strip_prefix('\\') {
        Some(rest) => (true, rest),
        None => (false, line),
    };
    let sp = line.find(' ')?;
    let hex = line[..sp].to_ascii_lowercase();
    let rest = &line[sp + 1..];
    let path = rest.strip_prefix(' ').or_else(|| rest.strip_prefix('*')).unwrap_or(rest);
    if path.is_empty() {
        return None;
    }
    let algorithm = match default_algo {
        Some(a) if a.hex_len() == hex.len() => a,
        _ => infer(&hex)?,
    };
    if !valid(&hex, algorithm) {
        return None;
    }
    let path = if escaped { path.replace("\\n", "\n").replace("\\\\", "\\") } else { path.to_string() };
    Some(ChecksumEntry { algorithm, hex, path })
}

fn parse_sfv(t: &str) -> Option<ChecksumEntry> {
    let sp = t.rfind(' ')?;
    let hex = t[sp + 1..].trim().to_ascii_lowercase();
    let path = t[..sp].trim().to_string();
    (valid(&hex, Algorithm::Crc32) && !path.is_empty()).then_some(ChecksumEntry { algorithm: Algorithm::Crc32, hex, path })
}

fn infer(hex: &str) -> Option<Algorithm> {
    match hex.len() {
        8 => Some(Algorithm::Crc32),
        16 => Some(Algorithm::Xxh3),
        32 => Some(Algorithm::Md5),
        40 => Some(Algorithm::Sha1),
        64 => Some(Algorithm::Sha256),
        128 => Some(Algorithm::Sha512),
        _ => None,
    }
}

fn valid(hex: &str, a: Algorithm) -> bool {
    hex.len() == a.hex_len() && hex.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Formats entries. Paths should use `/` or `\` as the caller prefers; GNU output
/// escapes names containing backslashes or newlines the way coreutils does.
pub fn format_entries(entries: &[ChecksumEntry], format: ChecksumFormat) -> String {
    let mut s = String::new();
    for e in entries {
        match format {
            ChecksumFormat::Gnu => {
                if e.path.contains(['\\', '\n']) {
                    s.push('\\');
                    s.push_str(&e.hex);
                    s.push_str(" *");
                    s.push_str(&e.path.replace('\\', "\\\\").replace('\n', "\\n"));
                } else {
                    s.push_str(&e.hex);
                    s.push_str(" *");
                    s.push_str(&e.path);
                }
            }
            ChecksumFormat::Bsd => s.push_str(&format!("{} ({}) = {}", e.algorithm.bsd_tag(), e.path, e.hex)),
            ChecksumFormat::Sfv => s.push_str(&format!("{} {}", e.path, e.hex.to_ascii_uppercase())),
        }
        s.push('\n');
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    const H256: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    #[test]
    fn gnu_text_and_binary() {
        let t = format!("{H256}  a file.txt\n{H256} *bin.iso\n# comment\n\n");
        let e = parse(&t, Some(Algorithm::Sha256));
        assert_eq!(e.len(), 2);
        assert_eq!(e[0].path, "a file.txt");
        assert_eq!(e[1].path, "bin.iso");
        assert!(e.iter().all(|x| x.algorithm == Algorithm::Sha256));
    }

    #[test]
    fn bsd_tagged() {
        let e = parse(&format!("SHA256 (dir/x (1).bin) = {}\nMD5 (y) = 900150983cd24fb0d6963f7d28e17f72\n", H256.to_uppercase()), None);
        assert_eq!(e.len(), 2);
        assert_eq!(e[0].path, "dir/x (1).bin");
        assert_eq!(e[0].hex, H256);
        assert_eq!(e[1].algorithm, Algorithm::Md5);
    }

    #[test]
    fn sfv() {
        let e = parse("; generated\nfile one.bin 352441C2\n", Some(Algorithm::Crc32));
        assert_eq!(e, vec![ChecksumEntry { algorithm: Algorithm::Crc32, hex: "352441c2".into(), path: "file one.bin".into() }]);
    }

    #[test]
    fn infer_from_length_and_blake3_hint() {
        assert_eq!(parse(&format!("{H256}  f"), None)[0].algorithm, Algorithm::Sha256);
        assert_eq!(parse(&format!("{H256}  f"), Some(Algorithm::Blake3))[0].algorithm, Algorithm::Blake3);
    }

    #[test]
    fn roundtrip_all_formats() {
        let entries = vec![
            ChecksumEntry { algorithm: Algorithm::Sha256, hex: H256.into(), path: "a b.txt".into() },
            ChecksumEntry { algorithm: Algorithm::Sha256, hex: H256.into(), path: "sub\\c.txt".into() },
        ];
        for f in [ChecksumFormat::Gnu, ChecksumFormat::Bsd] {
            let text = format_entries(&entries, f);
            assert_eq!(parse(&text, Some(Algorithm::Sha256)), entries, "format {f:?}\n{text}");
        }
        let crc = vec![ChecksumEntry { algorithm: Algorithm::Crc32, hex: "352441c2".into(), path: "x y.bin".into() }];
        assert_eq!(parse(&format_entries(&crc, ChecksumFormat::Sfv), Some(Algorithm::Crc32)), crc);
    }

    #[test]
    fn bom_and_crlf() {
        let e = parse(&format!("\u{feff}{H256} *f.bin\r\n"), None);
        assert_eq!(e[0].path, "f.bin");
    }

    #[test]
    fn file_name_hint() {
        assert_eq!(Algorithm::from_file_name("SHA256SUMS"), Some(Algorithm::Sha256));
        assert_eq!(Algorithm::from_file_name("x.iso.sha512"), Some(Algorithm::Sha512));
        assert_eq!(Algorithm::from_file_name("release.sfv"), Some(Algorithm::Crc32));
        assert_eq!(Algorithm::from_file_name("hashes.b3"), Some(Algorithm::Blake3));
        assert_eq!(Algorithm::from_file_name("readme.txt"), None);
    }
}
