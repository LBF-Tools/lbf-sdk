// SPDX-License-Identifier: MIT
//! Multi-algorithm streaming hashing with one read pass per file,
//! hash detection from pasted strings, and checksum-file formats
//! (GNU coreutils, BSD tagged, SFV).

pub mod algo;
pub mod checksum_file;
pub mod engine;

pub use algo::Algorithm;
pub use checksum_file::{ChecksumEntry, ChecksumFormat, format_entries, parse};
pub use engine::{Digest, HashError, Progress, hash_bytes, hash_file, hash_reader};

/// Normalises a user-supplied hash string: trims, strips separators and an
/// optional `algo:` / `algo=` prefix, lowercases. Returns `None` if the remainder
/// is not hexadecimal.
pub fn normalize_hex(input: &str) -> Option<String> {
    let mut s = input.trim();
    if let Some(i) = s.find([':', '=']) {
        let (head, tail) = s.split_at(i);
        let head = head.trim();
        if head.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') && !head.is_empty() && head.len() <= 10 {
            s = tail[1..].trim();
        }
    }
    let cleaned: String = s.chars().filter(|c| !c.is_whitespace() && *c != '-' && *c != '_').collect();
    // Accept Persian/Arabic-Indic digits typed in RTL keyboards.
    let cleaned: String = cleaned
        .chars()
        .map(|c| match c {
            '\u{06F0}'..='\u{06F9}' => char::from(b'0' + (c as u32 - 0x06F0) as u8),
            '\u{0660}'..='\u{0669}' => char::from(b'0' + (c as u32 - 0x0660) as u8),
            _ => c,
        })
        .collect();
    if cleaned.is_empty() || !cleaned.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    Some(cleaned.to_ascii_lowercase())
}

/// Algorithms whose hex digest length matches `hex` (e.g. 64 chars → SHA-256 or BLAKE3).
pub fn candidates_for_hex(hex: &str) -> Vec<Algorithm> {
    Algorithm::ALL.iter().copied().filter(|a| a.hex_len() == hex.len()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn normalize() {
        assert_eq!(normalize_hex("  AB cd ").as_deref(), Some("abcd"));
        assert_eq!(normalize_hex("sha256:ABCD").as_deref(), Some("abcd"));
        assert_eq!(normalize_hex("SHA-256 = ab-cd").as_deref(), Some("abcd"));
        assert_eq!(normalize_hex("not hex"), None);
        assert_eq!(normalize_hex("۱۲ab").as_deref(), Some("12ab"));
    }
    #[test]
    fn candidates() {
        let c = candidates_for_hex(&"a".repeat(64));
        assert!(c.contains(&Algorithm::Sha256) && c.contains(&Algorithm::Blake3));
        assert_eq!(candidates_for_hex(&"a".repeat(32)), vec![Algorithm::Md5]);
    }
}
