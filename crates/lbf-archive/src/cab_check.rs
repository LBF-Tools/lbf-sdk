// SPDX-License-Identifier: MIT
//! Cabinets: checks the tables (the `cab` crate panics when a file claims to start behind the data of its folder), and
//! reads each folder in one go. The crate decompresses a folder from its start for every file, which takes minutes for
//! a large cabinet; so it is shown a table in which the first file of a folder is the whole folder.

use crate::{Error, Result};
use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::Path;

fn le(b: &[u8]) -> u64 {
    b.iter().rev().fold(0, |a, x| a << 8 | u64::from(*x))
}

/// One compressed folder.
#[derive(Default)]
pub struct Folder {
    pub size: u64,
    /// Offset and size of each file, in the order of the table.
    pub files: Vec<(u64, u64)>,
    first_entry: u64,
}

pub fn check(path: &Path) -> Result<Vec<Folder>> {
    let bad = || Error::Corrupt("the cabinet's tables are damaged".into());
    let mut f = BufReader::new(File::open(path)?);
    let mut h = [0u8; 36];
    f.read_exact(&mut h).map_err(|_| bad())?;
    let (files_at, folders, files, flags) = (le(&h[16..20]), le(&h[26..28]), le(&h[28..30]), le(&h[30..32]));
    let (mut folder_reserve, mut data_reserve) = (0, 0);
    if flags & 4 != 0 {
        let mut r = [0u8; 4];
        f.read_exact(&mut r).map_err(|_| bad())?;
        (folder_reserve, data_reserve) = (u64::from(r[2]), u64::from(r[3]));
        f.seek_relative(le(&r[..2]) as i64)?;
    }
    // Names of the previous and next cabinet and their disks, each ending with a zero.
    for _ in 0..(flags & 1) * 2 + (flags & 2) {
        while f.by_ref().bytes().next().ok_or_else(bad)?? != 0 {}
    }
    let mut starts = vec![];
    for _ in 0..folders {
        let mut r = [0u8; 8];
        f.read_exact(&mut r).map_err(|_| bad())?;
        starts.push((le(&r[..4]), le(&r[4..6])));
        f.seek_relative(folder_reserve as i64)?;
    }
    let mut out: Vec<Folder> = vec![];
    for (at, blocks) in starts {
        f.seek(SeekFrom::Start(at))?;
        let mut size = 0;
        for _ in 0..blocks {
            let mut d = [0u8; 8];
            f.read_exact(&mut d).map_err(|_| bad())?;
            size += le(&d[6..8]);
            f.seek_relative((data_reserve + le(&d[4..6])) as i64)?;
        }
        out.push(Folder { size, ..Default::default() });
    }
    f.seek(SeekFrom::Start(files_at))?;
    for _ in 0..files {
        let entry_at = f.stream_position()?;
        let mut e = [0u8; 16];
        f.read_exact(&mut e).map_err(|_| bad())?;
        let (size, offset, folder) = (le(&e[..4]), le(&e[4..8]), le(&e[8..10]) as usize);
        if folder >= 0xFFFD {
            return Err(Error::Unsupported("this cabinet is one part of several".into()));
        }
        let Some(folder) = out.get_mut(folder).filter(|x| offset + size <= x.size) else { return Err(bad()) };
        if folder.files.is_empty() {
            folder.first_entry = entry_at;
        }
        folder.files.push((offset, size));
        while f.by_ref().bytes().next().ok_or_else(bad)?? != 0 {}
    }
    Ok(out)
}

/// The cabinet with the first file of every folder stretched over the whole folder.
pub struct Whole {
    file: BufReader<File>,
    at: u64,
    /// Position and new content of the size and offset fields.
    changes: Vec<(u64, [u8; 8])>,
}

impl Whole {
    pub fn open(path: &Path, folders: &[Folder]) -> Result<Whole> {
        let changes = folders.iter().filter(|f| !f.files.is_empty()).map(|f| (f.first_entry, f.size.to_le_bytes())).collect(); // size, then offset 0
        Ok(Whole { file: BufReader::new(File::open(path)?), at: 0, changes })
    }
}

impl Read for Whole {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.file.read(buf)?;
        for (at, new) in &self.changes {
            for (i, b) in new.iter().enumerate() {
                if let Some(x) = (at + i as u64).checked_sub(self.at).and_then(|p| buf[..n].get_mut(p as usize)) {
                    *x = *b;
                }
            }
        }
        self.at += n as u64;
        Ok(n)
    }
}

impl Seek for Whole {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        self.at = self.file.seek(to)?;
        Ok(self.at)
    }
}
