// SPDX-License-Identifier: MIT
//! Streaming engine: one sequential read pass feeding N hashers.
//!
//! With several algorithms selected, each hasher runs on its own thread and
//! receives shared read-only chunks, so the slowest algorithm (not the sum of
//! all) bounds throughput. Single-algorithm and small inputs hash inline.

use crate::algo::Algorithm;
use std::fs::File;
use std::io::{self, Read};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::sync_channel;

const CHUNK: usize = 1 << 20; // 1 MiB
const INLINE_LIMIT: u64 = 4 << 20; // below 4 MiB, threads cost more than they save

/// A computed digest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Digest {
    pub algorithm: Algorithm,
    /// Lowercase hex.
    pub hex: String,
}

#[derive(Debug)]
pub enum HashError {
    Io(io::Error),
    Cancelled,
}

impl std::fmt::Display for HashError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            HashError::Io(e) => write!(f, "{e}"),
            HashError::Cancelled => f.write_str("cancelled"),
        }
    }
}
impl std::error::Error for HashError {}
impl From<io::Error> for HashError {
    fn from(e: io::Error) -> Self {
        HashError::Io(e)
    }
}

/// Progress callback: called with the number of bytes processed so far.
pub type Progress<'a> = &'a (dyn Fn(u64) + Sync);

/// Hashes an in-memory buffer.
pub fn hash_bytes(data: &[u8], algos: &[Algorithm]) -> Vec<Digest> {
    algos
        .iter()
        .map(|&a| {
            let mut h = a.hasher();
            h.update(data);
            Digest { algorithm: a, hex: h.finish_hex() }
        })
        .collect()
}

/// Hashes a file with all `algos` in one read pass.
pub fn hash_file(path: &Path, algos: &[Algorithm], progress: Option<Progress>, cancel: Option<&AtomicBool>) -> Result<Vec<Digest>, HashError> {
    let file = File::open(path)?;
    let len = file.metadata().map(|m| m.len()).unwrap_or(u64::MAX);
    hash_reader_sized(file, len, algos, progress, cancel)
}

/// Hashes any reader with all `algos` in one pass.
pub fn hash_reader<R: Read>(reader: R, algos: &[Algorithm], progress: Option<Progress>, cancel: Option<&AtomicBool>) -> Result<Vec<Digest>, HashError> {
    hash_reader_sized(reader, u64::MAX, algos, progress, cancel)
}

fn cancelled(c: Option<&AtomicBool>) -> bool {
    c.is_some_and(|c| c.load(Ordering::Relaxed))
}

fn read_full<R: Read>(r: &mut R, buf: &mut [u8]) -> io::Result<usize> {
    let mut n = 0;
    while n < buf.len() {
        match r.read(&mut buf[n..]) {
            Ok(0) => break,
            Ok(k) => n += k,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(n)
}

fn hash_reader_sized<R: Read>(
    mut reader: R,
    len_hint: u64,
    algos: &[Algorithm],
    progress: Option<Progress>,
    cancel: Option<&AtomicBool>,
) -> Result<Vec<Digest>, HashError> {
    if algos.is_empty() {
        return Ok(vec![]);
    }
    if algos.len() == 1 || len_hint <= INLINE_LIMIT {
        let mut hashers: Vec<_> = algos.iter().map(|a| a.hasher()).collect();
        let mut buf = vec![0u8; CHUNK];
        let mut done = 0u64;
        loop {
            if cancelled(cancel) {
                return Err(HashError::Cancelled);
            }
            let n = read_full(&mut reader, &mut buf)?;
            if n == 0 {
                break;
            }
            for h in &mut hashers {
                h.update(&buf[..n]);
            }
            done += n as u64;
            if let Some(p) = progress {
                p(done);
            }
            if n < CHUNK {
                break;
            }
        }
        return Ok(algos.iter().zip(hashers).map(|(&a, h)| Digest { algorithm: a, hex: h.finish_hex() }).collect());
    }

    // Parallel path: one worker per algorithm, shared chunks via Arc.
    std::thread::scope(|scope| {
        let mut senders = Vec::new();
        let mut handles = Vec::new();
        for &a in algos {
            let (tx, rx) = sync_channel::<Arc<Vec<u8>>>(4);
            senders.push(tx);
            handles.push(scope.spawn(move || {
                let mut h = a.hasher();
                for chunk in rx {
                    h.update(&chunk);
                }
                Digest { algorithm: a, hex: h.finish_hex() }
            }));
        }
        let mut done = 0u64;
        let result: Result<(), HashError> = (|| {
            loop {
                if cancelled(cancel) {
                    return Err(HashError::Cancelled);
                }
                let mut buf = vec![0u8; CHUNK];
                let n = read_full(&mut reader, &mut buf)?;
                if n == 0 {
                    break;
                }
                buf.truncate(n);
                let chunk = Arc::new(buf);
                for tx in &senders {
                    // A worker only disconnects by panicking; the join below surfaces that.
                    let _ = tx.send(Arc::clone(&chunk));
                }
                done += n as u64;
                if let Some(p) = progress {
                    p(done);
                }
                if n < CHUNK {
                    break;
                }
            }
            Ok(())
        })();
        drop(senders);
        let digests: Vec<Digest> = handles.into_iter().map(|h| h.join().expect("hash worker panicked")).collect();
        result.map(|_| digests)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Algorithm::*;

    fn get(d: &[Digest], a: Algorithm) -> String {
        d.iter().find(|x| x.algorithm == a).unwrap().hex.clone()
    }

    #[test]
    fn known_vectors_abc() {
        let d = hash_bytes(b"abc", &Algorithm::ALL);
        assert_eq!(get(&d, Crc32), "352441c2");
        assert_eq!(get(&d, Md5), "900150983cd24fb0d6963f7d28e17f72");
        assert_eq!(get(&d, Sha1), "a9993e364706816aba3e25717850c26c9cd0d89d");
        assert_eq!(get(&d, Sha256), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(
            get(&d, Sha512),
            "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f"
        );
        assert_eq!(get(&d, Blake3), "6437b3ac38465133ffb63b75273a8db548c558465d79db03fd359c6cd5bd9d85");
        assert_eq!(get(&d, Xxh3), "78af5f94892f3950");
    }

    #[test]
    fn parallel_matches_inline() {
        let data: Vec<u8> = (0..(9 << 20)).map(|i| (i * 31 % 251) as u8).collect();
        let inline = hash_bytes(&data, &Algorithm::ALL);
        let streamed = hash_reader_sized(&data[..], data.len() as u64, &Algorithm::ALL, None, None).unwrap();
        assert_eq!(inline, streamed);
    }

    #[test]
    fn cancel_stops() {
        let data = vec![0u8; 9 << 20];
        let c = AtomicBool::new(true);
        assert!(matches!(hash_reader_sized(&data[..], data.len() as u64, &[Sha256, Md5], None, Some(&c)), Err(HashError::Cancelled)));
    }

    #[test]
    fn empty_input() {
        let d = hash_reader(&b""[..], &[Sha256], None, None).unwrap();
        assert_eq!(d[0].hex, "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
    }
}
