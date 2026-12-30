// SPDX-License-Identifier: MIT
//! Creating archives.

use crate::out::{at, free_path};
use crate::{Error, Format, Progress, Result, time};
use std::cell::RefCell;
use std::fs::File;
use std::io::{BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::SystemTime;

/// Files share a 7z block up to this size: far smaller archives, and enough data for all threads.
const SOLID: u64 = 256 * 1024 * 1024;

struct Item {
    path: PathBuf,
    name: String,
    dir: bool,
    size: u64,
}

struct State<'a> {
    done: u64,
    total: u64,
    progress: Progress<'a>,
    /// What really went wrong; the libraries only pass on an i/o error.
    failed: Option<Error>,
}

/// Reads a source file, opened only when its turn comes (thousands can be waiting for the same block).
struct Source<'s, 'a> {
    path: PathBuf,
    file: Option<File>,
    finished: bool,
    read: u64,
    state: &'s RefCell<State<'a>>,
}

impl<'s, 'a> Source<'s, 'a> {
    fn new(item: &Item, state: &'s RefCell<State<'a>>) -> Self {
        Source { path: item.path.clone(), file: None, finished: false, read: 0, state }
    }

    fn fail(&self, e: Error) -> std::io::Error {
        let text = e.to_string();
        self.state.borrow_mut().failed.get_or_insert(e);
        std::io::Error::other(text)
    }
}

impl Read for Source<'_, '_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.finished || buf.is_empty() {
            return Ok(0);
        }
        if self.file.is_none() {
            self.file = Some(File::open(&self.path).map_err(|e| self.fail(at(&self.path.display().to_string(), e)))?);
        }
        let n = match self.file.as_mut().map(|f| f.read(buf)) {
            Some(Ok(n)) => n,
            Some(Err(e)) => return Err(self.fail(at(&self.path.display().to_string(), e))),
            None => 0,
        };
        if n == 0 {
            (self.finished, self.file) = (true, None);
        }
        self.read += n as u64;
        let go = {
            let s = &mut *self.state.borrow_mut();
            s.done += n as u64;
            (s.progress)(s.done.min(s.total) as usize, s.total as usize)
        };
        if go { Ok(n) } else { Err(self.fail(Error::Cancelled)) }
    }
}

/// Every file and folder below the sources, with its name inside the archive, and the links that were left out.
/// A folder that cannot be read is an error: an archive must not be incomplete without saying so.
fn walk(sources: &[PathBuf], dest: &Path) -> Result<(Vec<Item>, Vec<String>)> {
    let (mut out, mut links) = (Vec::new(), Vec::new());
    let mut used = std::collections::HashSet::new();
    for src in sources {
        let shown = src.display().to_string();
        let meta = std::fs::metadata(src).map_err(|e| at(&shown, e))?;
        // "D:\" has no name of its own.
        let own = src.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| shown.chars().filter(|c| c.is_alphanumeric()).collect());
        let mut base = own.clone();
        for i in 2.. {
            if used.insert(base.to_lowercase()) {
                break;
            }
            base = match own.rfind('.') {
                Some(d) if d > 0 && !meta.is_dir() => format!("{} ({i}){}", &own[..d], &own[d..]),
                _ => format!("{own} ({i})"),
            };
        }
        if !meta.is_dir() {
            out.push(Item { path: src.clone(), name: base, dir: false, size: meta.len() });
            continue;
        }
        let mut stack = vec![(src.clone(), base)];
        while let Some((dir, name)) = stack.pop() {
            let failed = |e| at(&dir.display().to_string(), e);
            let mut kids: Vec<_> = std::fs::read_dir(&dir).map_err(failed)?.collect::<std::io::Result<_>>().map_err(failed)?;
            kids.sort_by_key(|e| e.file_name());
            out.push(Item { path: dir.clone(), name: name.clone(), dir: true, size: 0 });
            for e in kids {
                let (path, n) = (e.path(), format!("{name}/{}", e.file_name().to_string_lossy()));
                let kind = e.file_type().map_err(failed)?;
                if kind.is_symlink() {
                    links.push(path.display().to_string());
                } else if kind.is_dir() {
                    stack.push((path, n));
                } else if path != dest {
                    // Not from the folder listing: that size is out of date while a file is being written.
                    let size = std::fs::metadata(&path).map_err(|e| at(&path.display().to_string(), e))?.len();
                    out.push(Item { path, name: n, dir: false, size });
                }
            }
        }
    }
    Ok((out, links))
}

/// Compressors that only report a full disk if they are finished explicitly.
enum Sink<W: Write> {
    Plain(W),
    Gz(flate2::write::GzEncoder<W>),
    Xz(Box<lzma_rust2::XzWriterMt<W>>),
    Zst(zstd::stream::write::Encoder<'static, W>),
}

impl<W: Write> Write for Sink<W> {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        match self {
            Sink::Plain(w) => w.write(b),
            Sink::Gz(w) => w.write(b),
            Sink::Xz(w) => w.write(b),
            Sink::Zst(w) => w.write(b),
        }
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl<W: Write> Sink<W> {
    fn finish(self) -> std::io::Result<W> {
        match self {
            Sink::Plain(w) => Ok(w),
            Sink::Gz(w) => w.finish(),
            Sink::Xz(w) => w.finish(),
            Sink::Zst(w) => w.finish(),
        }
    }
}

fn threads() -> u32 {
    std::thread::available_parallelism().map_or(2, |n| n.get().clamp(1, 8)) as u32
}

fn write_zip(out: BufWriter<File>, items: &[Item], password: Option<&str>, state: &RefCell<State>) -> Result<BufWriter<File>> {
    let mut z = zip::ZipWriter::new(out);
    for it in items {
        let mut o = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated).large_file(it.size >= u32::MAX as u64);
        let changed = std::fs::metadata(&it.path).and_then(|m| m.modified()).ok();
        let modified = changed.and_then(time::to_local);
        if let Some(t) = modified.and_then(|(y, mo, d, h, mi, s)| zip::DateTime::from_date_and_time(y, mo, d, h, mi, s).ok()) {
            o = o.last_modified_time(t);
        }
        // Zip keeps local time in steps of two seconds; this field has the exact time.
        let mut o = o.into_full_options();
        if let Some(t) = changed.and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok()).and_then(|d| u32::try_from(d.as_secs()).ok()) {
            let mut field = vec![1];
            field.extend(t.to_le_bytes());
            o.add_extra_field(0x5455, field, false)?;
        }
        if it.dir {
            z.add_directory(it.name.as_str(), o)?;
            continue;
        }
        let o = match password {
            Some(pw) => o.with_aes_encryption(zip::AesMode::Aes256, pw),
            None => o,
        };
        z.start_file(it.name.as_str(), o)?;
        std::io::copy(&mut Source::new(it, state), &mut z)?;
    }
    Ok(z.finish()?)
}

fn write_7z(out: BufWriter<File>, items: &[Item], password: Option<&str>, state: &RefCell<State>) -> Result<BufWriter<File>> {
    use sevenz_rust2::{ArchiveEntry, ArchiveWriter, EncoderConfiguration, SourceReader, encoder_options as opt};
    let mut w = ArchiveWriter::new(out)?;
    let lzma: EncoderConfiguration = opt::Lzma2Options::from_level_mt(6, threads(), 16 * 1024 * 1024).into();
    let methods = match password {
        Some(pw) => vec![opt::AesEncoderOptions::new(sevenz_rust2::Password::from(pw)).into(), lzma],
        None => vec![lzma],
    };
    w.set_content_methods(methods);
    w.set_encrypt_header(password.is_some());
    // Same kind of file next to each other compresses best.
    let mut files: Vec<&Item> = items.iter().filter(|i| !i.dir && i.size > 0).collect();
    files.sort_by_cached_key(|i| (i.name.rsplit('/').next().and_then(|n| n.rsplit_once('.')).map(|(_, e)| e.to_lowercase()), i.name.clone()));
    let mut rest = &files[..];
    while !rest.is_empty() {
        let mut sum = 0;
        let n = rest.iter().take_while(|i| (sum == 0 || sum + i.size <= SOLID).then(|| sum += i.size).is_some()).count();
        let (block, more) = rest.split_at(n);
        let entries = block.iter().map(|i| ArchiveEntry::from_path(&i.path, i.name.clone())).collect();
        w.push_archive_entries(entries, block.iter().map(|i| SourceReader::new(Source::new(i, state))).collect())?;
        rest = more;
    }
    for it in items.iter().filter(|i| i.dir || i.size == 0) {
        w.push_archive_entry::<File>(ArchiveEntry::from_path(&it.path, it.name.clone()), None)?;
    }
    Ok(w.finish()?)
}

fn write_tar(out: BufWriter<File>, items: &[Item], fmt: Format, state: &RefCell<State>) -> Result<BufWriter<File>> {
    let sink = match fmt {
        Format::TarGz => Sink::Gz(flate2::write::GzEncoder::new(out, flate2::Compression::default())),
        Format::TarXz => {
            let mut o = lzma_rust2::XzOptions::with_preset(6);
            o.set_block_size(std::num::NonZeroU64::new(24 * 1024 * 1024));
            Sink::Xz(Box::new(lzma_rust2::XzWriterMt::new(out, o, threads())?))
        }
        Format::TarZst => {
            let mut z = zstd::stream::write::Encoder::new(out, 3)?;
            z.include_checksum(true)?; // or damage would go unnoticed
            Sink::Zst(z)
        }
        _ => Sink::Plain(out),
    };
    let mut b = tar::Builder::new(sink);
    for it in items {
        let shown = it.path.display().to_string();
        let mut h = tar::Header::new_gnu();
        h.set_metadata(&std::fs::metadata(&it.path).map_err(|e| at(&shown, e))?);
        if it.dir {
            h.set_size(0);
            b.append_data(&mut h, format!("{}/", it.name), std::io::empty())?;
        } else {
            // The size stands before the data: a log that grows meanwhile is cut there, one that shrinks is an error.
            h.set_size(it.size);
            let mut s = Source::new(it, state);
            b.append_data(&mut h, &it.name, (&mut s).take(it.size))?;
            if s.read != it.size {
                return Err(at(&shown, "changed while it was being packed"));
            }
        }
    }
    Ok(b.into_inner()?.finish()?)
}

/// Creates an archive of `sources` (files and folders) at `dest`, which appears only when it is complete.
/// Returns the links that were left out. Two sources of the same name get a number.
pub fn create(sources: &[PathBuf], dest: &Path, fmt: Format, password: Option<&str>, progress: Progress) -> Result<Vec<String>> {
    if !fmt.can_create() {
        return Err(Error::Unsupported(format!("cannot create .{}", fmt.extension())));
    }
    let (items, links) = walk(sources, dest)?;
    let state = Rc::new(RefCell::new(State { done: 0, total: items.iter().map(|i| i.size).sum(), progress, failed: None }));
    let mut part = dest.file_name().unwrap_or_default().to_os_string();
    part.push(".lbfpart");
    let part = free_path(&dest.with_file_name(part), false);
    let shown = dest.display().to_string();
    let out = BufWriter::with_capacity(256 * 1024, File::create_new(&part).map_err(|e| at(&shown, e))?);
    let result = match fmt {
        Format::Zip => write_zip(out, &items, password, &state),
        Format::SevenZ => write_7z(out, &items, password, &state),
        _ => write_tar(out, &items, fmt, &state),
    }
    .and_then(|w| w.into_inner().map(drop).map_err(|e| at(&shown, e.error())))
    .and_then(|()| std::fs::rename(&part, dest).map_err(|e| at(&shown, e)));
    if let Err(e) = result {
        let _ = std::fs::remove_file(&part);
        return Err(state.borrow_mut().failed.take().unwrap_or(e));
    }
    Ok(links)
}
