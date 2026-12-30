// SPDX-License-Identifier: MIT
//! Where extracted files go. Rules: nothing outside the destination, nothing that exists is overwritten, and a file
//! that could not be written completely does not stay behind.

use crate::{Error, Progress, Result, clean_parts};
use std::cell::Cell;
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::SystemTime;

/// What an extraction did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    /// Files written.
    pub files: usize,
    /// Entries left out: links, and paths that point outside the destination.
    pub skipped: Vec<String>,
    /// Something of the same name was there already and was kept; the new one got a number.
    pub renamed: bool,
    /// The one file or folder that holds everything, if there is exactly one.
    pub top: Option<PathBuf>,
}

/// `path`, or `path (2)`, `path (3)`… (before the extension of a file) if something is there already.
pub fn free_path(path: &Path, is_dir: bool) -> PathBuf {
    if path.symlink_metadata().is_err() {
        return path.to_path_buf();
    }
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let (stem, ext) = match name.rfind('.') {
        Some(i) if i > 0 && !is_dir => name.split_at(i),
        _ => (name.as_str(), ""),
    };
    (2u32..).map(|i| path.with_file_name(format!("{stem} ({i}){ext}"))).find(|p| p.symlink_metadata().is_err()).unwrap_or_default()
}

/// Reads an archive and remembers how far: the only measure of progress for streams.
pub(crate) struct Counted<R> {
    pub inner: R,
    pub at: Rc<Cell<u64>>,
}

impl<R: Read> Read for Counted<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.at.set(self.at.get() + n as u64);
        Ok(n)
    }
}

pub(crate) struct Out<'a> {
    /// Without a destination everything is read and checked, but nothing written.
    dest: Option<PathBuf>,
    /// First part of a path in the archive (lower case) → where it went.
    tops: HashMap<String, PathBuf>,
    /// Files by name, for hard links in tar archives.
    written: HashMap<String, PathBuf>,
    keep_names: bool,
    /// "This came from the internet": passed on to every file, so that Windows warns as for the archive itself.
    zone: Option<Vec<u8>>,
    made: Vec<PathBuf>,
    progress: Progress<'a>,
    done: u64,
    total: u64,
    stream: Option<Rc<Cell<u64>>>,
    buf: Vec<u8>,
    pub report: Report,
}

fn zone_stream(p: &Path) -> PathBuf {
    let mut s = p.as_os_str().to_os_string();
    s.push(":Zone.Identifier");
    s.into()
}

pub(crate) fn at(name: &str, e: impl std::fmt::Display) -> Error {
    Error::Io(format!("{name}: {e}"))
}

impl<'a> Out<'a> {
    pub fn new(archive: &Path, dest: Option<&Path>, progress: Progress<'a>) -> Out<'a> {
        Out {
            dest: dest.map(Path::to_path_buf),
            tops: HashMap::new(),
            written: HashMap::new(),
            keep_names: false,
            zone: dest.and_then(|_| std::fs::read(zone_stream(archive)).ok()),
            made: vec![],
            progress,
            done: 0,
            total: 0,
            stream: None,
            buf: vec![0; 256 * 1024],
            report: Report::default(),
        }
    }

    /// Progress by the unpacked size.
    pub fn total(&mut self, bytes: u64) {
        self.total = bytes;
    }

    /// Progress by the position in the archive.
    pub fn stream(&mut self, at: Rc<Cell<u64>>, len: u64) {
        (self.stream, self.total, self.keep_names) = (Some(at), len, true);
    }

    fn tick(&mut self, bytes: usize) -> Result<()> {
        self.done += bytes as u64;
        let done = self.stream.as_ref().map_or(self.done, |s| s.get()).min(self.total);
        if (self.progress)(done as usize, self.total as usize) { Ok(()) } else { Err(Error::Cancelled) }
    }

    /// Creates `dir` and what is missing above it.
    fn mkdirs(&mut self, dir: &Path) -> Result<()> {
        let missing: Vec<PathBuf> = dir.ancestors().take_while(|p| !p.is_dir()).map(Path::to_path_buf).collect();
        for p in missing.into_iter().rev() {
            std::fs::create_dir(&p).map_err(|e| at(&p.display().to_string(), e))?;
            self.made.push(p);
        }
        Ok(())
    }

    fn target(&mut self, name: &str, is_dir: bool) -> Option<PathBuf> {
        let Some(parts) = clean_parts(name) else {
            self.report.skipped.push(name.to_string());
            return None;
        };
        let dest = self.dest.clone().unwrap_or_default();
        let Some((top, rest)) = parts.split_first() else { return Some(dest) };
        let key = top.to_lowercase();
        if !self.tops.contains_key(&key) {
            let mut p = dest.join(top);
            if self.dest.is_some() && p.symlink_metadata().is_ok() {
                p = free_path(&p, is_dir || !rest.is_empty());
                self.report.renamed = true;
            }
            self.report.top = self.tops.is_empty().then(|| p.clone());
            self.tops.insert(key.clone(), p);
        }
        let mut p = self.tops[&key].clone();
        p.extend(rest);
        Some(p)
    }

    pub fn dir(&mut self, name: &str) -> Result<()> {
        self.tick(0)?;
        match self.target(name, true) {
            Some(p) if self.dest.is_some() => self.mkdirs(&p),
            _ => Ok(()),
        }
    }

    pub fn skip(&mut self, name: &str) {
        self.report.skipped.push(name.to_string());
    }

    /// Writes one file. `r` is always read to its end, also when the file is left out: in a solid archive the next
    /// file starts where this one ends.
    pub fn file(&mut self, name: &str, modified: Option<SystemTime>, r: &mut dyn Read) -> Result<()> {
        self.tick(0)?;
        let target = self.target(name, false);
        let mut out = None;
        if let (Some(p), true) = (&target, self.dest.is_some()) {
            if let Some(dir) = p.parent() {
                self.mkdirs(dir)?;
            }
            // Two names can become one on Windows ("A" and "a", "x:y" and "x?y").
            let p = free_path(p, false);
            out = Some((File::create_new(&p).map_err(|e| at(name, e))?, p));
        }
        let mut buf = std::mem::take(&mut self.buf);
        let result = (|| {
            loop {
                let n = match r.read(&mut buf) {
                    Ok(0) => return Ok(()),
                    Ok(n) => n,
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(e) => return Err(Error::Corrupt(format!("{name}: {e}"))),
                };
                if let Some((f, _)) = &mut out {
                    f.write_all(&buf[..n]).map_err(|e| at(name, e))?;
                }
                self.tick(n)?;
            }
        })();
        self.buf = buf;
        let Some((f, p)) = out else {
            self.report.files += usize::from(target.is_some());
            return result;
        };
        if let Err(e) = result {
            drop(f);
            let _ = std::fs::remove_file(&p);
            return Err(e);
        }
        if let Some(z) = &self.zone {
            let _ = std::fs::write(zone_stream(&p), z);
        }
        if let Some(t) = modified {
            let _ = f.set_modified(t);
        }
        if self.keep_names {
            self.written.insert(name.to_string(), p);
        }
        self.report.files += 1;
        Ok(())
    }

    /// A second name for a file that was extracted before: a copy.
    pub fn copy_of(&mut self, name: &str, original: &str) -> Result<()> {
        if self.dest.is_none() {
            self.report.files += 1;
            return Ok(());
        }
        let Some(from) = self.written.get(original).cloned() else {
            self.skip(name);
            return Ok(());
        };
        let modified = from.metadata().and_then(|m| m.modified()).ok();
        let mut f = File::open(&from).map_err(|e| at(name, e))?;
        self.file(name, modified, &mut f)
    }

    /// After a failure: folders made here in which nothing arrived.
    pub fn remove_empty(&self) {
        for d in self.made.iter().rev() {
            let _ = std::fs::remove_dir(d);
        }
    }
}
