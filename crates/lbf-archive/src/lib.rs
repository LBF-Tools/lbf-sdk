// SPDX-License-Identifier: MIT
//! LBF Tools archives: list, extract and create zip / 7z / tar (+gz, xz, zst), single-file
//! gz / xz / zst, CAB and LZH. Extraction never writes outside the destination ("zip slip"),
//! zip names without the UTF-8 flag are decoded with encoding detection (no mojibake),
//! and passwords are supported for zip (AES-256 / ZipCrypto read) and 7z (AES-256).

use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::{Component, Path, PathBuf};

mod reader;
pub use reader::Reader;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Zip,
    SevenZ,
    Tar,
    TarGz,
    TarXz,
    TarZst,
    Gz,
    Xz,
    Zst,
    Cab,
    Lzh,
}

impl Format {
    pub fn extension(self) -> &'static str {
        match self {
            Format::Zip => "zip",
            Format::SevenZ => "7z",
            Format::Tar => "tar",
            Format::TarGz => "tar.gz",
            Format::TarXz => "tar.xz",
            Format::TarZst => "tar.zst",
            Format::Gz => "gz",
            Format::Xz => "xz",
            Format::Zst => "zst",
            Format::Cab => "cab",
            Format::Lzh => "lzh",
        }
    }

    /// Formats this crate can create.
    pub fn can_create(self) -> bool {
        matches!(self, Format::Zip | Format::SevenZ | Format::Tar | Format::TarGz | Format::TarXz | Format::TarZst)
    }

    pub fn supports_password(self) -> bool {
        matches!(self, Format::Zip | Format::SevenZ)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    Io(String),
    NeedPassword,
    WrongPassword,
    Unsupported(String),
    Corrupt(String),
    Cancelled,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Io(s) | Error::Unsupported(s) | Error::Corrupt(s) => write!(f, "{s}"),
            Error::NeedPassword => write!(f, "password required"),
            Error::WrongPassword => write!(f, "wrong password"),
            Error::Cancelled => write!(f, "cancelled"),
        }
    }
}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e.to_string())
    }
}

impl From<zip::result::ZipError> for Error {
    fn from(e: zip::result::ZipError) -> Self {
        use zip::result::ZipError;
        match e {
            ZipError::InvalidPassword => Error::WrongPassword,
            ZipError::UnsupportedArchive(m) if m.contains("assword") => Error::NeedPassword,
            ZipError::UnsupportedArchive(m) => Error::Unsupported(m.to_string()),
            ZipError::Io(e) => Error::Io(e.to_string()),
            other => Error::Corrupt(other.to_string()),
        }
    }
}

impl From<sevenz_rust2::Error> for Error {
    fn from(e: sevenz_rust2::Error) -> Self {
        match e {
            sevenz_rust2::Error::PasswordRequired => Error::NeedPassword,
            sevenz_rust2::Error::MaybeBadPassword(_) => Error::WrongPassword,
            other => Error::Corrupt(other.to_string()),
        }
    }
}

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Entry {
    /// Path inside the archive, with '/' separators.
    pub name: String,
    pub size: u64,
    pub packed: u64,
    pub is_dir: bool,
    pub encrypted: bool,
}

/// Progress callback: (items done, items total) → keep going?
pub type Progress<'a> = &'a mut dyn FnMut(usize, usize) -> bool;

/// Detects the format from the name, then from magic bytes.
pub fn detect(path: &Path) -> Option<Format> {
    let name = path.file_name()?.to_string_lossy().to_lowercase();
    let by_name = [
        (".tar.gz", Format::TarGz),
        (".tgz", Format::TarGz),
        (".tar.xz", Format::TarXz),
        (".txz", Format::TarXz),
        (".tar.zst", Format::TarZst),
        (".tzst", Format::TarZst),
        (".tar", Format::Tar),
        (".zip", Format::Zip),
        (".7z", Format::SevenZ),
        (".gz", Format::Gz),
        (".xz", Format::Xz),
        (".zst", Format::Zst),
        (".cab", Format::Cab),
        (".lzh", Format::Lzh),
        (".lha", Format::Lzh),
    ];
    if let Some((_, f)) = by_name.iter().find(|(s, _)| name.ends_with(s)) {
        return Some(*f);
    }
    let mut h = Vec::with_capacity(512);
    File::open(path).ok()?.take(512).read_to_end(&mut h).ok()?;
    if h.starts_with(b"PK\x03\x04") || h.starts_with(b"PK\x05\x06") {
        Some(Format::Zip)
    } else if h.starts_with(&[0x37, 0x7A, 0xBC, 0xAF, 0x27, 0x1C]) {
        Some(Format::SevenZ)
    } else if h.starts_with(b"MSCF") {
        Some(Format::Cab)
    } else if h.starts_with(&[0x1F, 0x8B]) {
        Some(Format::Gz)
    } else if h.starts_with(&[0xFD, b'7', b'z', b'X', b'Z', 0]) {
        Some(Format::Xz)
    } else if h.starts_with(&[0x28, 0xB5, 0x2F, 0xFD]) {
        Some(Format::Zst)
    } else if h.get(257..262) == Some(b"ustar") {
        Some(Format::Tar)
    } else {
        None
    }
}

/// Joins an archive path to `dest`, refusing absolute paths, drive prefixes and `..`.
pub fn safe_join(dest: &Path, name: &str) -> Option<PathBuf> {
    let norm = name.replace('\\', "/");
    let mut out = dest.to_path_buf();
    let mut any = false;
    for c in Path::new(&norm).components() {
        match c {
            Component::Normal(p) => {
                let s = p.to_string_lossy();
                // Windows-invalid characters become '_' instead of failing the whole extraction.
                let clean: String =
                    s.chars().map(|ch| if matches!(ch, ':' | '*' | '?' | '"' | '<' | '>' | '|') || (ch as u32) < 32 { '_' } else { ch }).collect();
                let clean = clean.trim_end_matches([' ', '.']).to_string();
                if clean.is_empty() {
                    continue;
                }
                out.push(clean);
                any = true;
            }
            Component::CurDir => {}
            _ => return None, // RootDir, Prefix, ParentDir
        }
    }
    any.then_some(out)
}

fn zip_names(archive: &mut zip::ZipArchive<BufReader<File>>) -> Vec<String> {
    // Names without the UTF-8 flag are often in a local code page (CP437 by spec, but in
    // practice GBK, Shift-JIS, CP1251, CP1256…): detect from all names together.
    let raws: Vec<Vec<u8>> = (0..archive.len()).map(|i| archive.by_index_raw(i).map(|f| f.name_raw().to_vec()).unwrap_or_default()).collect();
    let needs = raws.iter().any(|r| !r.is_ascii() && std::str::from_utf8(r).is_err());
    if !needs {
        return raws.into_iter().map(|r| String::from_utf8_lossy(&r).into_owned()).collect();
    }
    let joined: Vec<u8> = raws.iter().flat_map(|r| r.iter().copied().chain(*b"\n")).collect();
    let (_, enc) = lbf_text::encoding::decode(&joined);
    raws.into_iter()
        .map(|r| if std::str::from_utf8(&r).is_ok() { String::from_utf8_lossy(&r).into_owned() } else { lbf_text::encoding::decode_with(&r, enc) })
        .collect()
}

fn single_name(path: &Path) -> String {
    let n = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    n.rsplit_once('.').map(|(a, _)| a.to_string()).unwrap_or(n)
}

fn tar_reader(path: &Path, f: Format) -> Result<Box<dyn Read>> {
    let file = BufReader::new(File::open(path)?);
    Ok(match f {
        Format::Tar => Box::new(file),
        Format::TarGz | Format::Gz => Box::new(flate2::read::MultiGzDecoder::new(file)),
        Format::TarXz | Format::Xz => Box::new(lzma_rust2::XzReader::new(file, true)),
        Format::TarZst | Format::Zst => Box::new(zstd::stream::read::Decoder::new(file)?),
        _ => return Err(Error::Unsupported("not a tar stream".into())),
    })
}

/// Lists the entries of an archive.
pub fn list(path: &Path, password: Option<&str>) -> Result<Vec<Entry>> {
    let fmt = detect(path).ok_or_else(|| Error::Unsupported("unknown archive format".into()))?;
    let mut out = Vec::new();
    match fmt {
        Format::Zip => {
            let mut a = zip::ZipArchive::new(BufReader::new(File::open(path)?))?;
            let names = zip_names(&mut a);
            for (i, name) in names.into_iter().enumerate() {
                let f = a.by_index_raw(i)?;
                out.push(Entry { name, size: f.size(), packed: f.compressed_size(), is_dir: f.is_dir(), encrypted: f.encrypted() });
            }
        }
        Format::SevenZ => {
            let pw = password.map(sevenz_rust2::Password::from).unwrap_or_else(sevenz_rust2::Password::empty);
            let a = sevenz_rust2::Archive::open_with_password(path, &pw)?;
            for e in &a.files {
                out.push(Entry { name: e.name.clone(), size: e.size, packed: e.compressed_size, is_dir: e.is_directory, encrypted: false });
            }
        }
        Format::Tar | Format::TarGz | Format::TarXz | Format::TarZst => {
            let mut a = tar::Archive::new(tar_reader(path, fmt)?);
            for e in a.entries()? {
                let e = e?;
                let name = e.path()?.to_string_lossy().replace('\\', "/");
                let is_dir = e.header().entry_type().is_dir();
                out.push(Entry { name, size: e.size(), packed: e.size(), is_dir, encrypted: false });
            }
        }
        Format::Gz | Format::Xz | Format::Zst => {
            let packed = std::fs::metadata(path)?.len();
            out.push(Entry { name: single_name(path), size: 0, packed, is_dir: false, encrypted: false });
        }
        Format::Cab => {
            let cab = cab::Cabinet::new(BufReader::new(File::open(path)?))?;
            for folder in cab.folder_entries() {
                for f in folder.file_entries() {
                    out.push(Entry { name: f.name().replace('\\', "/"), size: f.uncompressed_size() as u64, packed: 0, is_dir: false, encrypted: false });
                }
            }
        }
        Format::Lzh => {
            let mut r = delharc::LhaDecodeReader::new(BufReader::new(File::open(path)?)).map_err(|e| Error::Corrupt(e.to_string()))?;
            loop {
                let h = r.header();
                out.push(Entry {
                    name: h.parse_pathname_to_str().replace('\\', "/"),
                    size: h.original_size,
                    packed: h.compressed_size,
                    is_dir: h.is_directory(),
                    encrypted: false,
                });
                if !r.next_file().map_err(|e| Error::Corrupt(e.to_string()))? {
                    break;
                }
            }
        }
    }
    Ok(out)
}

/// The folder "smart extract" would use: `parent` itself when everything is inside one
/// top-level folder (or there is a single file), otherwise `parent/<archive name>`.
pub fn smart_dest(archive: &Path, entries: &[Entry], parent: &Path) -> PathBuf {
    let tops: std::collections::HashSet<&str> =
        entries.iter().filter_map(|e| e.name.trim_start_matches('/').split('/').next()).filter(|s| !s.is_empty()).collect();
    let single_dir = tops.len() == 1 && entries.iter().any(|e| e.name.trim_start_matches('/').contains('/') || e.is_dir);
    if single_dir || entries.len() == 1 {
        parent.to_path_buf()
    } else {
        let mut n = archive.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "archive".into());
        for ext in [".tar.gz", ".tar.xz", ".tar.zst", ".tgz", ".txz", ".zip", ".7z", ".tar", ".cab", ".lzh", ".lha"] {
            if n.to_lowercase().ends_with(ext) {
                n.truncate(n.len() - ext.len());
                break;
            }
        }
        parent.join(n)
    }
}

fn write_file(target: &Path, mut r: impl Read) -> Result<u64> {
    if let Some(p) = target.parent() {
        std::fs::create_dir_all(p)?;
    }
    let mut w = BufWriter::new(File::create(target)?);
    let n = std::io::copy(&mut r, &mut w)?;
    w.flush()?;
    Ok(n)
}

/// Extracts everything into `dest`. Returns the number of files written.
pub fn extract(path: &Path, dest: &Path, password: Option<&str>, progress: Progress) -> Result<usize> {
    let fmt = detect(path).ok_or_else(|| Error::Unsupported("unknown archive format".into()))?;
    std::fs::create_dir_all(dest)?;
    let mut files = 0usize;
    match fmt {
        Format::Zip => {
            let mut a = zip::ZipArchive::new(BufReader::new(File::open(path)?))?;
            let names = zip_names(&mut a);
            let total = names.len();
            for (i, name) in names.iter().enumerate() {
                if !progress(i, total) {
                    return Err(Error::Cancelled);
                }
                let Some(target) = safe_join(dest, name) else { continue };
                let f = match password {
                    Some(pw) => a.by_index_decrypt(i, pw.as_bytes())?,
                    None => a.by_index(i)?,
                };
                if f.is_dir() {
                    std::fs::create_dir_all(&target)?;
                } else {
                    write_file(&target, f)?;
                    files += 1;
                }
            }
        }
        Format::SevenZ => {
            let pw = password.map(sevenz_rust2::Password::from).unwrap_or_else(sevenz_rust2::Password::empty);
            let mut r = sevenz_rust2::ArchiveReader::open(path, pw)?;
            let total = r.archive().files.len();
            let mut i = 0;
            let mut err = None;
            r.for_each_entries(|e, rd| {
                i += 1;
                if !progress(i, total) {
                    err = Some(Error::Cancelled);
                    return Ok(false);
                }
                let Some(target) = safe_join(dest, &e.name) else { return Ok(true) };
                if e.is_directory {
                    std::fs::create_dir_all(&target).map_err(|x| sevenz_rust2::Error::Io(x, "extract".into()))?;
                } else {
                    if let Some(p) = target.parent() {
                        std::fs::create_dir_all(p).map_err(|x| sevenz_rust2::Error::Io(x, "extract".into()))?;
                    }
                    let mut w = BufWriter::new(File::create(&target).map_err(|x| sevenz_rust2::Error::Io(x, "extract".into()))?);
                    std::io::copy(rd, &mut w).map_err(|x| sevenz_rust2::Error::Io(x, "extract".into()))?;
                    files += 1;
                }
                Ok(true)
            })?;
            if let Some(e) = err {
                return Err(e);
            }
        }
        Format::Tar | Format::TarGz | Format::TarXz | Format::TarZst => {
            let mut a = tar::Archive::new(tar_reader(path, fmt)?);
            for (i, e) in a.entries()?.enumerate() {
                if !progress(i, 0) {
                    return Err(Error::Cancelled);
                }
                let mut e = e?;
                // unpack_in refuses paths that would escape `dest`.
                let is_file = e.header().entry_type().is_file();
                if e.unpack_in(dest)? && is_file {
                    files += 1;
                }
            }
        }
        Format::Gz | Format::Xz | Format::Zst => {
            let target = dest.join(single_name(path));
            write_file(&target, tar_reader(path, fmt)?)?;
            files = 1;
        }
        Format::Cab => {
            let mut cab = cab::Cabinet::new(BufReader::new(File::open(path)?))?;
            let names: Vec<String> = cab.folder_entries().flat_map(|f| f.file_entries().map(|e| e.name().to_string()).collect::<Vec<_>>()).collect();
            let total = names.len();
            for (i, n) in names.iter().enumerate() {
                if !progress(i, total) {
                    return Err(Error::Cancelled);
                }
                let Some(target) = safe_join(dest, n) else { continue };
                write_file(&target, cab.read_file(n)?)?;
                files += 1;
            }
        }
        Format::Lzh => {
            let mut r = delharc::LhaDecodeReader::new(BufReader::new(File::open(path)?)).map_err(|e| Error::Corrupt(e.to_string()))?;
            let mut i = 0;
            loop {
                if !progress(i, 0) {
                    return Err(Error::Cancelled);
                }
                i += 1;
                let h = r.header().clone();
                if let Some(target) = safe_join(dest, &h.parse_pathname_to_str()) {
                    if h.is_directory() {
                        std::fs::create_dir_all(&target)?;
                    } else if r.is_decoder_supported() {
                        write_file(&target, &mut r)?;
                        r.crc_check().map_err(|e| Error::Corrupt(e.to_string()))?;
                        files += 1;
                    } else {
                        return Err(Error::Unsupported(format!("LZH method of {}", h.parse_pathname_to_str())));
                    }
                }
                if !r.next_file().map_err(|e| Error::Corrupt(e.to_string()))? {
                    break;
                }
            }
        }
    }
    Ok(files)
}

/// Every file and folder below the sources, with its name inside the archive.
fn walk(sources: &[PathBuf]) -> Vec<(PathBuf, String, bool)> {
    let mut out = Vec::new();
    for src in sources {
        let base = src.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if src.is_dir() {
            let mut stack = vec![(src.clone(), base)];
            while let Some((dir, name)) = stack.pop() {
                out.push((dir.clone(), name.clone(), true));
                if let Ok(rd) = std::fs::read_dir(&dir) {
                    let mut kids: Vec<_> = rd.flatten().collect();
                    kids.sort_by_key(|e| e.file_name());
                    for e in kids {
                        let n = format!("{name}/{}", e.file_name().to_string_lossy());
                        if e.file_type().is_ok_and(|t| t.is_dir()) {
                            stack.push((e.path(), n));
                        } else {
                            out.push((e.path(), n, false));
                        }
                    }
                }
            }
        } else if src.is_file() {
            out.push((src.clone(), base, false));
        }
    }
    out
}

/// Creates an archive of `sources` (files and folders) at `dest`.
pub fn create(sources: &[PathBuf], dest: &Path, fmt: Format, password: Option<&str>, progress: Progress) -> Result<()> {
    if !fmt.can_create() {
        return Err(Error::Unsupported(format!("cannot create .{}", fmt.extension())));
    }
    let items = walk(sources);
    let total = items.len();
    let tmp = dest.with_extension("lbfpart");
    let result = (|| -> Result<()> {
        let out = BufWriter::new(File::create(&tmp)?);
        match fmt {
            Format::Zip => {
                let mut z = zip::ZipWriter::new(out);
                let base = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated).large_file(true);
                let opts = match password {
                    Some(pw) => base.with_aes_encryption(zip::AesMode::Aes256, pw),
                    None => base,
                };
                for (i, (p, name, dir)) in items.iter().enumerate() {
                    if !progress(i, total) {
                        return Err(Error::Cancelled);
                    }
                    if *dir {
                        z.add_directory(name.as_str(), opts)?;
                    } else {
                        z.start_file(name.as_str(), opts)?;
                        std::io::copy(&mut BufReader::new(File::open(p)?), &mut z)?;
                    }
                }
                z.finish()?.flush()?;
            }
            Format::SevenZ => {
                let mut w = sevenz_rust2::ArchiveWriter::new(out)?;
                if let Some(pw) = password {
                    w.set_content_methods(vec![
                        sevenz_rust2::encoder_options::AesEncoderOptions::new(sevenz_rust2::Password::from(pw)).into(),
                        sevenz_rust2::EncoderMethod::LZMA2.into(),
                    ]);
                    w.set_encrypt_header(true);
                }
                for (i, (p, name, dir)) in items.iter().enumerate() {
                    if !progress(i, total) {
                        return Err(Error::Cancelled);
                    }
                    let entry = sevenz_rust2::ArchiveEntry::from_path(p, name.clone());
                    if *dir {
                        w.push_archive_entry::<File>(entry, None)?;
                    } else {
                        w.push_archive_entry(entry, Some(BufReader::new(File::open(p)?)))?;
                    }
                }
                w.finish()?.flush()?;
            }
            _ => {
                let sink: Box<dyn Write> = match fmt {
                    Format::TarGz => Box::new(flate2::write::GzEncoder::new(out, flate2::Compression::default())),
                    Format::TarXz => Box::new(lzma_rust2::XzWriter::new(out, lzma_rust2::XzOptions::with_preset(6))?.auto_finish()),
                    Format::TarZst => Box::new(zstd::stream::write::Encoder::new(out, 3)?.auto_finish()),
                    _ => Box::new(out),
                };
                let mut b = tar::Builder::new(sink);
                b.follow_symlinks(false);
                for (i, (p, name, dir)) in items.iter().enumerate() {
                    if !progress(i, total) {
                        return Err(Error::Cancelled);
                    }
                    if *dir {
                        let mut h = tar::Header::new_gnu();
                        h.set_entry_type(tar::EntryType::Directory);
                        h.set_mode(0o755);
                        h.set_size(0);
                        h.set_cksum();
                        b.append_data(&mut h, format!("{name}/"), std::io::empty())?;
                    } else {
                        b.append_path_with_name(p, name)?;
                    }
                }
                b.into_inner()?.flush()?;
            }
        }
        Ok(())
    })();
    match result {
        Ok(()) => {
            std::fs::rename(&tmp, dest)?;
            Ok(())
        }
        Err(e) => {
            let _ = std::fs::remove_file(&tmp);
            Err(e)
        }
    }
}

#[cfg(test)]
mod tests;
