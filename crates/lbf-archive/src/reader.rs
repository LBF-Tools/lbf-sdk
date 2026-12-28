// SPDX-License-Identifier: MIT
//! Reading single files out of an archive that stays open (comic books, previews): nothing is written to disk.
//!
//! * zip: true random access.
//! * tar (uncompressed): random access through the offsets found while listing.
//! * 7z: a file can only be reached by decoding everything before it in its block, so files following the requested
//!   one are kept too, and reading in order decodes each block about once per [`READ_AHEAD`] bytes.

use crate::{Entry, Error, Format, Result, detect, zip_names};
use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::Path;

/// How much of a 7z block is kept after the requested file.
const READ_AHEAD: u64 = 32 * 1024 * 1024;

enum Kind {
    Zip(Box<zip::ZipArchive<BufReader<File>>>),
    SevenZ {
        archive: Box<sevenz_rust2::Archive>,
        password: sevenz_rust2::Password,
        source: BufReader<File>,
        /// Decoded files by index: the last request and what followed it.
        ahead: Vec<(usize, Vec<u8>)>,
    },
    Tar {
        source: BufReader<File>,
        offsets: Vec<u64>,
    },
}

/// An open archive whose files are read one at a time.
pub struct Reader {
    kind: Kind,
    entries: Vec<Entry>,
    password: Option<String>,
}

impl Reader {
    /// Opens a zip, 7z or uncompressed tar. Other formats cannot be read out of order: [`Error::Unsupported`].
    pub fn open(path: &Path, password: Option<&str>) -> Result<Reader> {
        let fmt = detect(path).ok_or_else(|| Error::Unsupported("unknown archive format".into()))?;
        let source = BufReader::new(File::open(path)?);
        let mut entries = Vec::new();
        let kind = match fmt {
            Format::Zip => {
                let mut a = zip::ZipArchive::new(source)?;
                for (i, name) in zip_names(&mut a).into_iter().enumerate() {
                    let f = a.by_index_raw(i)?;
                    entries.push(Entry { name, size: f.size(), packed: f.compressed_size(), is_dir: f.is_dir(), encrypted: f.encrypted() });
                }
                Kind::Zip(Box::new(a))
            }
            Format::SevenZ => {
                let mut source = source;
                let password = password.map(sevenz_rust2::Password::from).unwrap_or_else(sevenz_rust2::Password::empty);
                let a = sevenz_rust2::Archive::read(&mut source, &password)?;
                entries.extend(a.files.iter().map(|e| Entry {
                    name: e.name.clone(),
                    size: e.size,
                    packed: e.compressed_size,
                    is_dir: e.is_directory,
                    encrypted: false,
                }));
                Kind::SevenZ { archive: Box::new(a), password, source, ahead: vec![] }
            }
            Format::Tar => {
                let mut a = tar::Archive::new(source);
                let mut offsets = Vec::new();
                for e in a.entries_with_seek()? {
                    let e = e?;
                    let name = e.path()?.to_string_lossy().replace('\\', "/");
                    let is_dir = !e.header().entry_type().is_file();
                    entries.push(Entry { name, size: e.size(), packed: e.size(), is_dir, encrypted: false });
                    offsets.push(e.raw_file_position());
                }
                Kind::Tar { source: a.into_inner(), offsets }
            }
            other => return Err(Error::Unsupported(format!(".{} cannot be read out of order", other.extension()))),
        };
        Ok(Reader { kind, entries, password: password.map(str::to_string) })
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// The whole file at `index`. Refuses files larger than `max` (sizes in archives cannot be trusted, so this
    /// also holds while decoding).
    pub fn read(&mut self, index: usize, max: u64) -> Result<Vec<u8>> {
        let e = self.entries.get(index).ok_or_else(|| Error::Io("no such file in the archive".into()))?;
        if e.size > max {
            return Err(too_large());
        }
        let data = self.read_start(index, max.saturating_add(1))?;
        if data.len() as u64 > max { Err(too_large()) } else { Ok(data) }
    }

    /// At most the first `limit` bytes of the file at `index` (enough to read a picture's size, for example).
    pub fn read_start(&mut self, index: usize, limit: u64) -> Result<Vec<u8>> {
        let size = self.entries.get(index).ok_or_else(|| Error::Io("no such file in the archive".into()))?.size;
        match &mut self.kind {
            Kind::Zip(a) => {
                let f = match &self.password {
                    Some(pw) => a.by_index_decrypt(index, pw.as_bytes())?,
                    None => a.by_index(index)?,
                };
                take(f, size, limit)
            }
            Kind::Tar { source, offsets } => {
                source.seek(SeekFrom::Start(offsets[index]))?;
                take(source, size, limit.min(size))
            }
            Kind::SevenZ { archive, password, source, ahead } => {
                // Kept in full, or at least as much as asked for? (A shorter read_start may have cut it.)
                let enough = size.min(limit);
                if !ahead.iter().any(|(i, d)| *i == index && d.len() as u64 >= enough) {
                    ahead.clear();
                    let Some(block) = archive.stream_map.file_block_index.get(index).copied().flatten() else {
                        return Ok(vec![]); // an empty file
                    };
                    let mut at = archive.stream_map.block_first_file_index[block];
                    let (mut kept, mut failed) = (0u64, None);
                    sevenz_rust2::BlockDecoder::new(1, block, archive, password, source).for_each_entries(&mut |e, rd| {
                        let i = at;
                        at += 1;
                        if i < index {
                            std::io::copy(rd, &mut std::io::sink())?;
                            return Ok(true);
                        }
                        if i > index && kept + e.size > READ_AHEAD {
                            return Ok(false);
                        }
                        let cap = if i == index { limit } else { READ_AHEAD };
                        match take(rd, e.size, cap) {
                            Ok(d) => {
                                // A file cut at `limit` leaves the block in the middle: stop there.
                                let whole = d.len() as u64 >= e.size;
                                kept += d.len() as u64;
                                ahead.push((i, d));
                                Ok(whole)
                            }
                            Err(x) => {
                                // Trouble in a later file is reported when that file is asked for.
                                if i == index {
                                    failed = Some(x);
                                }
                                Ok(false)
                            }
                        }
                    })?;
                    if let Some(e) = failed {
                        return Err(e);
                    }
                }
                let Some(p) = ahead.iter().position(|(i, _)| *i == index) else { return Ok(vec![]) };
                let mut d = ahead[p].1.clone();
                d.truncate(usize::try_from(limit).unwrap_or(usize::MAX));
                Ok(d)
            }
        }
    }
}

fn too_large() -> Error {
    Error::Unsupported("the file in the archive is too large".into())
}

fn take(r: impl Read, size: u64, limit: u64) -> Result<Vec<u8>> {
    let mut v = Vec::with_capacity(size.min(limit).min(16 * 1024 * 1024) as usize);
    r.take(limit).read_to_end(&mut v)?;
    Ok(v)
}
