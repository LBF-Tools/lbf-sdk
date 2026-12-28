// SPDX-License-Identifier: MIT
//! Supported algorithms and incremental hasher dispatch.

use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Algorithm {
    Crc32,
    Md5,
    Sha1,
    Sha256,
    Sha512,
    Blake3,
    Xxh3,
}

impl Algorithm {
    pub const ALL: [Algorithm; 7] =
        [Algorithm::Crc32, Algorithm::Md5, Algorithm::Sha1, Algorithm::Sha256, Algorithm::Sha512, Algorithm::Blake3, Algorithm::Xxh3];

    /// Display name, e.g. `SHA-256`.
    pub fn name(self) -> &'static str {
        match self {
            Algorithm::Crc32 => "CRC32",
            Algorithm::Md5 => "MD5",
            Algorithm::Sha1 => "SHA-1",
            Algorithm::Sha256 => "SHA-256",
            Algorithm::Sha512 => "SHA-512",
            Algorithm::Blake3 => "BLAKE3",
            Algorithm::Xxh3 => "XXH3-64",
        }
    }

    /// Stable identifier for settings and CLI flags, e.g. `sha256`.
    pub fn id(self) -> &'static str {
        match self {
            Algorithm::Crc32 => "crc32",
            Algorithm::Md5 => "md5",
            Algorithm::Sha1 => "sha1",
            Algorithm::Sha256 => "sha256",
            Algorithm::Sha512 => "sha512",
            Algorithm::Blake3 => "blake3",
            Algorithm::Xxh3 => "xxh3",
        }
    }

    /// Tag used by BSD-style checksum lines (`SHA256 (file) = ...`).
    pub fn bsd_tag(self) -> &'static str {
        match self {
            Algorithm::Crc32 => "CRC32",
            Algorithm::Md5 => "MD5",
            Algorithm::Sha1 => "SHA1",
            Algorithm::Sha256 => "SHA256",
            Algorithm::Sha512 => "SHA512",
            Algorithm::Blake3 => "BLAKE3",
            Algorithm::Xxh3 => "XXH3",
        }
    }

    /// Conventional checksum-file extension (without dot).
    pub fn file_extension(self) -> &'static str {
        match self {
            Algorithm::Crc32 => "sfv",
            Algorithm::Md5 => "md5",
            Algorithm::Sha1 => "sha1",
            Algorithm::Sha256 => "sha256",
            Algorithm::Sha512 => "sha512",
            Algorithm::Blake3 => "b3",
            Algorithm::Xxh3 => "xxh3",
        }
    }

    /// Length of the lowercase hex digest.
    pub fn hex_len(self) -> usize {
        match self {
            Algorithm::Crc32 => 8,
            Algorithm::Md5 => 32,
            Algorithm::Sha1 => 40,
            Algorithm::Sha256 => 64,
            Algorithm::Sha512 => 128,
            Algorithm::Blake3 => 64,
            Algorithm::Xxh3 => 16,
        }
    }

    /// Parses ids, names and tags case-insensitively (`sha256`, `SHA-256`, `SHA256`).
    pub fn parse(s: &str) -> Option<Algorithm> {
        let k: String = s.trim().chars().filter(|c| *c != '-' && *c != '_').collect::<String>().to_ascii_lowercase();
        Some(match k.as_str() {
            "crc32" | "crc" | "sfv" => Algorithm::Crc32,
            "md5" => Algorithm::Md5,
            "sha1" => Algorithm::Sha1,
            "sha256" => Algorithm::Sha256,
            "sha512" => Algorithm::Sha512,
            "blake3" | "b3" => Algorithm::Blake3,
            "xxh3" | "xxh364" | "xxh" => Algorithm::Xxh3,
            _ => return None,
        })
    }

    /// Guesses the algorithm from a checksum-file extension (`.sha256`, `SHA256SUMS`, `.sfv`, ...).
    pub fn from_file_name(name: &str) -> Option<Algorithm> {
        let lower = name.to_ascii_lowercase();
        if lower.ends_with(".sfv") {
            return Some(Algorithm::Crc32);
        }
        for (key, a) in [
            ("sha512", Algorithm::Sha512),
            ("sha256", Algorithm::Sha256),
            ("sha1", Algorithm::Sha1),
            ("md5", Algorithm::Md5),
            ("b3", Algorithm::Blake3),
            ("blake3", Algorithm::Blake3),
            ("xxh3", Algorithm::Xxh3),
        ] {
            if lower.ends_with(&format!(".{key}")) || lower.starts_with(&format!("{key}sum")) || lower.contains(&format!("{key}sums")) {
                return Some(a);
            }
        }
        None
    }

    pub(crate) fn hasher(self) -> Hasher {
        match self {
            Algorithm::Crc32 => Hasher::Crc32(crc32fast::Hasher::new()),
            Algorithm::Md5 => Hasher::Md5(<md5::Md5 as md5::Digest>::new()),
            Algorithm::Sha1 => Hasher::Sha1(<sha1::Sha1 as sha1::Digest>::new()),
            Algorithm::Sha256 => Hasher::Sha256(<sha2::Sha256 as sha2::Digest>::new()),
            Algorithm::Sha512 => Hasher::Sha512(<sha2::Sha512 as sha2::Digest>::new()),
            Algorithm::Blake3 => Hasher::Blake3(Box::new(blake3::Hasher::new())),
            Algorithm::Xxh3 => Hasher::Xxh3(Box::new(xxhash_rust::xxh3::Xxh3::new())),
        }
    }
}

impl fmt::Display for Algorithm {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

pub(crate) enum Hasher {
    Crc32(crc32fast::Hasher),
    Md5(md5::Md5),
    Sha1(sha1::Sha1),
    Sha256(sha2::Sha256),
    Sha512(sha2::Sha512),
    Blake3(Box<blake3::Hasher>),
    Xxh3(Box<xxhash_rust::xxh3::Xxh3>),
}

impl Hasher {
    pub(crate) fn update(&mut self, data: &[u8]) {
        use sha2::Digest as _;
        match self {
            Hasher::Crc32(h) => h.update(data),
            Hasher::Md5(h) => h.update(data),
            Hasher::Sha1(h) => h.update(data),
            Hasher::Sha256(h) => h.update(data),
            Hasher::Sha512(h) => h.update(data),
            Hasher::Blake3(h) => {
                // Large chunks benefit from BLAKE3's internal SIMD; no extra threads here.
                h.update(data);
            }
            Hasher::Xxh3(h) => h.update(data),
        }
    }

    pub(crate) fn finish_hex(self) -> String {
        use sha2::Digest as _;
        match self {
            Hasher::Crc32(h) => format!("{:08x}", h.finalize()),
            Hasher::Md5(h) => to_hex(&h.finalize()),
            Hasher::Sha1(h) => to_hex(&h.finalize()),
            Hasher::Sha256(h) => to_hex(&h.finalize()),
            Hasher::Sha512(h) => to_hex(&h.finalize()),
            Hasher::Blake3(h) => h.finalize().to_hex().to_string(),
            Hasher::Xxh3(h) => format!("{:016x}", h.digest()),
        }
    }
}

pub(crate) fn to_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push(HEX[(b >> 4) as usize] as char);
        s.push(HEX[(b & 15) as usize] as char);
    }
    s
}
