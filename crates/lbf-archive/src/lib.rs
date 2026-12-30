// SPDX-License-Identifier: MIT
//! LBF Tools archives: list, extract and create zip / 7z / tar (+gz, xz, zst), single-file
//! gz / xz / zst, CAB and LZH. Extraction never writes outside the destination ("zip slip"),
//! never overwrites a file and never leaves half of one; names in old encodings are detected,
//! and passwords are supported for zip (AES-256 / ZipCrypto read) and 7z (AES-256).

use std::cell::Cell;
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::{Component, Path, PathBuf};
use std::rc::Rc;
use std::time::SystemTime;

mod cab_check;
mod out;
mod pack;
mod reader;
mod time;
use out::{Counted, Out};
pub use out::{Report, free_path};
pub use pack::create;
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

/// Progress callback: (bytes done, bytes in total, 0 if unknown) → keep going?
pub type Progress<'a> = &'a mut dyn FnMut(usize, usize) -> bool;

/// Detects the format from the content, then from the name (many files have a wrong or no extension).
pub fn detect(path: &Path) -> Option<Format> {
    let name = path.file_name()?.to_string_lossy().to_lowercase();
    let tar = |ends: &[&str]| ends.iter().any(|e| name.ends_with(e));
    let mut h = Vec::with_capacity(512);
    if let Ok(f) = File::open(path) {
        let _ = f.take(512).read_to_end(&mut h);
    }
    if h.starts_with(b"PK\x03\x04") || h.starts_with(b"PK\x05\x06") {
        return Some(Format::Zip);
    } else if h.starts_with(&[0x37, 0x7A, 0xBC, 0xAF, 0x27, 0x1C]) {
        return Some(Format::SevenZ);
    } else if h.starts_with(b"MSCF") {
        return Some(Format::Cab);
    } else if h.starts_with(&[0x1F, 0x8B]) {
        return Some(if tar(&[".tar.gz", ".tgz"]) { Format::TarGz } else { Format::Gz });
    } else if h.starts_with(&[0xFD, b'7', b'z', b'X', b'Z', 0]) {
        return Some(if tar(&[".tar.xz", ".txz"]) { Format::TarXz } else { Format::Xz });
    } else if h.starts_with(&[0x28, 0xB5, 0x2F, 0xFD]) {
        return Some(if tar(&[".tar.zst", ".tzst"]) { Format::TarZst } else { Format::Zst });
    } else if h.get(257..262) == Some(b"ustar") {
        return Some(Format::Tar);
    } else if h.len() > 21 && h[2..5] == *b"-lh" && h[6] == b'-' {
        return Some(Format::Lzh);
    }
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
    by_name.iter().find(|(s, _)| name.ends_with(s)).map(|(_, f)| *f)
}

/// Names Windows reserves for devices, also with an extension: "NUL", "com1.log".
fn is_device(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
    matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
        || (stem.starts_with("COM") || stem.starts_with("LPT")) && matches!(stem[3..].chars().collect::<Vec<_>>()[..], ['1'..='9' | '¹' | '²' | '³'])
}

/// The parts of a path in an archive as Windows can store them; `None` if it is absolute or goes up (`..`).
pub(crate) fn clean_parts(name: &str) -> Option<Vec<String>> {
    let norm = name.replace('\\', "/");
    let mut out = Vec::new();
    for c in Path::new(&norm).components() {
        match c {
            Component::Normal(p) => {
                let s = p.to_string_lossy();
                // Windows-invalid characters become '_' instead of failing the whole extraction.
                let clean: String =
                    s.chars().map(|ch| if matches!(ch, ':' | '*' | '?' | '"' | '<' | '>' | '|') || (ch as u32) < 32 { '_' } else { ch }).collect();
                let clean = clean.trim_end_matches([' ', '.']);
                out.push(if clean.is_empty() || is_device(clean) { format!("_{clean}") } else { clean.to_string() });
            }
            Component::CurDir => {}
            _ => return None, // RootDir, Prefix, ParentDir
        }
    }
    Some(out)
}

/// Joins an archive path to `dest`, refusing absolute paths, drive prefixes and `..`.
pub fn safe_join(dest: &Path, name: &str) -> Option<PathBuf> {
    let parts = clean_parts(name).filter(|p| !p.is_empty())?;
    Some(parts.iter().fold(dest.to_path_buf(), |d, p| d.join(p)))
}

/// The upper half of code page 437, which zip names use by default.
const CP437: &str = "ÇüéâäàåçêëèïîìÄÅÉæÆôöòûùÿÖÜ¢£¥₧ƒáíóúñÑªº¿⌐¬½¼¡«»░▒▓│┤╡╢╖╕╣║╗╝╜╛┐└┴┬├─┼╞╟╚╔╩╦╠═╬╧╨╤╥╙╘╒╓╫╪┘┌█▄▌▐▀αßΓπΣσµτΦΘΩδ∞φε∩≡±≥≤⌠⌡÷≈°∙·√ⁿ²■\u{a0}";

/// Names that are not UTF-8 are in some local code page (CP437 by the zip specification, but in practice GBK,
/// Shift-JIS, CP1251, CP1256…): detected from all names together.
fn decode_names(raws: Vec<Vec<u8>>) -> Vec<String> {
    let joined: Vec<u8> = raws.iter().filter(|r| std::str::from_utf8(r).is_err()).flat_map(|r| r.iter().copied().chain(*b"\n")).collect();
    let (_, enc) = lbf_text::encoding::decode(&joined);
    let guess: Vec<String> =
        raws.iter().map(|r| std::str::from_utf8(r).map(str::to_string).unwrap_or_else(|_| lbf_text::encoding::decode_with(r, enc))).collect();
    // Control characters are never part of a name: the guess was wrong.
    if !guess.iter().any(|s| s.chars().any(|c| matches!(c, '\u{80}'..='\u{9f}' | '\u{fffd}'))) {
        return guess;
    }
    let cp437 = |b: u8| if b < 128 { b as char } else { CP437.chars().nth(b as usize - 128).unwrap_or('_') };
    raws.into_iter().map(|r| String::from_utf8(r).unwrap_or_else(|e| e.into_bytes().into_iter().map(cp437).collect())).collect()
}

fn zip_names(archive: &mut zip::ZipArchive<BufReader<File>>) -> Vec<String> {
    let raws = (0..archive.len()).map(|i| archive.by_index_raw(i).map(|f| f.name_raw().to_vec()).unwrap_or_default()).collect();
    decode_names(raws).into_iter().map(|n| n.replace('\\', "/")).collect()
}

/// When the file was changed: exact UTC time if the archive has it, else local time in steps of two seconds.
fn zip_time<R: Read>(f: &zip::read::ZipFile<'_, R>) -> Option<SystemTime> {
    let utc = f.extra_data_fields().find_map(|x| if let zip::ExtraField::ExtendedTimestamp(t) = x { t.mod_time() } else { None });
    match utc {
        Some(t) => time::from_unix(t.into()),
        None => f.last_modified().and_then(|t| time::from_local((t.year(), t.month(), t.day(), t.hour(), t.minute(), t.second()))),
    }
}

/// The raw path of an lzh entry: folders are separated by 0xFF, or by '\' in old archives.
fn lzh_raw_name(h: &delharc::LhaHeader) -> Vec<u8> {
    let (mut dir, mut file) = (vec![], vec![]);
    for x in h.iter_extra() {
        match x {
            [1, data @ ..] => file = data.to_vec(),
            [2, data @ ..] => dir = data.to_vec(),
            _ => {}
        }
    }
    if file.is_empty() {
        file = h.filename.to_vec();
    }
    if !dir.is_empty() && !dir.ends_with(&[0xFF]) {
        dir.push(0xFF);
    }
    dir.extend(file.split(|b| *b == 0).next().unwrap_or_default());
    dir.iter().map(|b| if *b == 0xFF { b'/' } else { *b }).collect()
}

fn lzh_time(h: &delharc::LhaHeader) -> Option<SystemTime> {
    // With a time zone these are UTC; the MS-DOS form is local time.
    let t = h.parse_last_modified();
    let secs = t.to_naive_utc()?.and_utc().timestamp();
    if t.is_utc() {
        return time::from_unix(u64::try_from(secs).ok()?);
    }
    let d = dos_time(h.last_modified);
    time::from_local(d)
}

/// The packed MS-DOS form of a local time.
fn dos_time(v: u32) -> time::Local {
    let bits = |at: u32, n: u32| (v >> at & ((1 << n) - 1)) as u8;
    (1980 + bits(25, 7) as u16, bits(21, 4), bits(16, 5), bits(11, 5), bits(5, 6), bits(0, 5) * 2)
}

fn cab_time(f: &cab::FileEntry) -> Option<SystemTime> {
    let t = f.datetime()?;
    time::from_local((t.year() as u16, t.month() as u8, t.day(), t.hour(), t.minute(), t.second()))
}

fn single_name(path: &Path) -> String {
    let n = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    match n.rsplit_once('.') {
        Some((a, e)) if e.eq_ignore_ascii_case("tgz") || e.eq_ignore_ascii_case("txz") || e.eq_ignore_ascii_case("tzst") => format!("{a}.tar"),
        Some((a, _)) if !a.is_empty() => a.to_string(),
        _ => n,
    }
}

/// How far an archive has been read.
type Position = Rc<Cell<u64>>;
type LzhReader = delharc::LhaDecodeReader<BufReader<Counted<File>>>;

fn tar_reader(path: &Path, f: Format) -> Result<(Box<dyn Read>, Position)> {
    let at = Rc::new(Cell::new(0));
    let file = BufReader::new(Counted { inner: File::open(path)?, at: Rc::clone(&at) });
    let r: Box<dyn Read> = match f {
        Format::Tar => Box::new(file),
        Format::TarGz | Format::Gz => Box::new(flate2::read::MultiGzDecoder::new(file)),
        Format::TarXz | Format::Xz => Box::new(lzma_rust2::XzReader::new(file, true)),
        Format::TarZst | Format::Zst => Box::new(zstd::stream::read::Decoder::new(file)?),
        _ => return Err(Error::Unsupported("not a tar stream".into())),
    };
    Ok((r, at))
}

fn damaged(e: impl std::fmt::Display) -> Error {
    Error::Corrupt(e.to_string())
}

fn tar_name(raw: &[u8]) -> String {
    decode_names(vec![raw.to_vec()]).remove(0).replace('\\', "/")
}

fn is_7z_encrypted(a: &sevenz_rust2::Archive, file: usize) -> bool {
    let block = a.stream_map.file_block_index.get(file).copied().flatten().and_then(|b| a.blocks.get(b));
    block.is_some_and(|b| b.coders.iter().any(|c| c.encoder_method_id() == sevenz_rust2::EncoderMethod::ID_AES256_SHA256))
}

fn lzh_open(path: &Path) -> Result<(LzhReader, Position)> {
    let at = Rc::new(Cell::new(0));
    let file = BufReader::new(Counted { inner: File::open(path)?, at: Rc::clone(&at) });
    Ok((delharc::LhaDecodeReader::new(file).map_err(damaged)?, at))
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
                out.push(Entry { is_dir: f.is_dir() || name.ends_with('/'), name, size: f.size(), packed: f.compressed_size(), encrypted: f.encrypted() });
            }
        }
        Format::SevenZ => {
            let pw = password.map(sevenz_rust2::Password::from).unwrap_or_else(sevenz_rust2::Password::empty);
            let a = sevenz_rust2::Archive::open_with_password(path, &pw)?;
            for (i, e) in a.files.iter().enumerate() {
                let encrypted = is_7z_encrypted(&a, i);
                out.push(Entry { name: e.name.replace('\\', "/"), size: e.size, packed: e.compressed_size, is_dir: e.is_directory, encrypted });
            }
        }
        Format::Tar | Format::TarGz | Format::TarXz | Format::TarZst => {
            let mut a = tar::Archive::new(tar_reader(path, fmt)?.0);
            for e in a.entries().map_err(damaged)? {
                let e = e.map_err(damaged)?;
                let kind = e.header().entry_type();
                if kind.is_pax_global_extensions() {
                    continue;
                }
                out.push(Entry { name: tar_name(&e.path_bytes()), size: e.size(), packed: 0, is_dir: kind.is_dir(), encrypted: false });
            }
        }
        Format::Gz | Format::Xz | Format::Zst => {
            let packed = std::fs::metadata(path)?.len();
            out.push(Entry { name: single_name(path), size: 0, packed, is_dir: false, encrypted: false });
        }
        Format::Cab => {
            let cab = cab::Cabinet::new(BufReader::new(File::open(path)?)).map_err(damaged)?;
            for folder in cab.folder_entries() {
                for f in folder.file_entries() {
                    out.push(Entry { name: f.name().replace('\\', "/"), size: f.uncompressed_size() as u64, packed: 0, is_dir: false, encrypted: false });
                }
            }
        }
        Format::Lzh => {
            let (mut r, _) = lzh_open(path)?;
            let mut raws = vec![];
            loop {
                let h = r.header();
                raws.push(lzh_raw_name(h));
                out.push(Entry { name: String::new(), size: h.original_size, packed: h.compressed_size, is_dir: h.is_directory(), encrypted: false });
                if !r.next_file().map_err(damaged)? {
                    break;
                }
            }
            for (e, n) in out.iter_mut().zip(decode_names(raws)) {
                e.name = n.replace('\\', "/");
            }
        }
    }
    Ok(out)
}

/// The folder "smart extract" would use: `parent` itself when everything is inside one
/// top-level folder (or there is a single file), otherwise a new folder named after the archive.
pub fn smart_dest(archive: &Path, entries: &[Entry], parent: &Path) -> PathBuf {
    let tops: std::collections::HashSet<String> =
        entries.iter().filter_map(|e| clean_parts(&e.name)).filter_map(|p| p.into_iter().next()).map(|t| t.to_lowercase()).collect();
    if tops.len() == 1 {
        return parent.to_path_buf();
    }
    let mut n = archive.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "archive".into());
    let lower = n.to_lowercase();
    if let Some(ext) = [".tar.gz", ".tar.xz", ".tar.zst"].iter().find(|e| lower.ends_with(**e)) {
        n.truncate(n.len() - ext.len());
    } else if let Some(i) = n.rfind('.').filter(|i| *i > 0) {
        n.truncate(i);
    }
    // Also free if the archive itself has no extension.
    free_path(&parent.join(n), true)
}

/// Extracts everything into `dest`. Returns the number of files written.
pub fn extract(path: &Path, dest: &Path, password: Option<&str>, progress: Progress) -> Result<usize> {
    unpack(path, dest, password, progress).map(|r| r.files)
}

/// Extracts everything into `dest`. What is there already is never touched: a file or folder of the same name makes
/// the new one "name (2)". After an error the files before it stay, but never half a file.
pub fn unpack(path: &Path, dest: &Path, password: Option<&str>, progress: Progress) -> Result<Report> {
    let mut out = Out::new(path, Some(dest), progress);
    let r = out.dir("").and_then(|()| read_all(path, password, &mut out));
    if r.is_err() {
        out.remove_empty();
    }
    r.map(|()| out.report)
}

/// Reads and checks every file without writing anything. Returns the number of files.
pub fn test(path: &Path, password: Option<&str>, progress: Progress) -> Result<usize> {
    let mut out = Out::new(path, None, progress);
    read_all(path, password, &mut out).map(|()| out.report.files + out.report.skipped.len())
}

/// Adds the name of the file to an error about it.
fn about(name: &str, e: Error) -> Error {
    match e {
        Error::Io(s) => Error::Io(format!("{name}: {s}")),
        Error::Corrupt(s) => Error::Corrupt(format!("{name}: {s}")),
        Error::Unsupported(s) => Error::Unsupported(format!("{name}: {s}")),
        e => e,
    }
}

fn read_all(path: &Path, password: Option<&str>, out: &mut Out) -> Result<()> {
    let fmt = detect(path).ok_or_else(|| Error::Unsupported("unknown archive format".into()))?;
    match fmt {
        Format::Zip => {
            let mut a = zip::ZipArchive::new(BufReader::new(File::open(path)?))?;
            let names = zip_names(&mut a);
            let mut total = 0;
            for i in 0..names.len() {
                total += a.by_index_raw(i)?.size();
            }
            out.total(total);
            for (i, name) in names.iter().enumerate() {
                let (dir, link, modified) = {
                    let f = a.by_index_raw(i)?;
                    (f.is_dir() || name.ends_with('/'), f.is_symlink(), zip_time(&f))
                };
                if dir {
                    out.dir(name)?;
                } else if link {
                    out.skip(name);
                } else {
                    let f = match password {
                        Some(pw) => a.by_index_decrypt(i, pw.as_bytes()),
                        None => a.by_index(i),
                    };
                    out.file(name, modified, &mut f.map_err(|e| about(name, e.into()))?)?;
                }
            }
        }
        Format::SevenZ => {
            let pw = password.map(sevenz_rust2::Password::from).unwrap_or_else(sevenz_rust2::Password::empty);
            let mut r = sevenz_rust2::ArchiveReader::open(path, pw)?;
            out.total(r.archive().files.iter().map(|f| f.size).sum());
            let mut err = None;
            let mut last = String::new();
            let read = r.for_each_entries(|e, rd| {
                if err.is_some() {
                    return Ok(false); // `false` only ends the current block
                }
                last.clone_from(&e.name);
                let modified = e.has_last_modified_date.then(|| time::from_ticks(e.last_modified_date.into())).flatten();
                let r = if e.is_directory { out.dir(&e.name) } else { out.file(&e.name, modified, rd) };
                Ok(r.map_err(|x| err = Some(x)).is_ok())
            });
            match err {
                // With a wrong password the data is noise.
                Some(Error::Corrupt(_)) if password.is_some() => return Err(Error::WrongPassword),
                Some(e) => return Err(e),
                None => read.map_err(|e| about(&last, e.into()))?,
            }
        }
        Format::Tar | Format::TarGz | Format::TarXz | Format::TarZst => {
            let (r, at) = tar_reader(path, fmt)?;
            out.stream(at, std::fs::metadata(path)?.len());
            let mut a = tar::Archive::new(r);
            let mut last = String::new();
            // The checksum of the compressed data comes last: a file can be wrong although nothing was noticed yet.
            let broken = |last: &str| Error::Corrupt(format!("{last}: damaged data in or after this file"));
            for e in a.entries().map_err(damaged)? {
                let mut e = e.map_err(|_| broken(&last))?;
                let name = tar_name(&e.path_bytes());
                last.clone_from(&name);
                let kind = e.header().entry_type();
                if kind.is_dir() {
                    out.dir(&name)?;
                } else if kind.is_hard_link() {
                    let original = e.link_name_bytes().map(|n| tar_name(&n)).unwrap_or_default();
                    out.copy_of(&name, &original)?;
                } else if kind.is_file() || kind.is_contiguous() || kind.is_gnu_sparse() {
                    let modified = e.header().mtime().ok().and_then(time::from_unix);
                    out.file(&name, modified, &mut e)?;
                } else if !kind.is_pax_global_extensions() {
                    out.skip(&name);
                }
            }
            // `tar` stops at the end mark; only the rest tells whether the checksum is right. Padding is fine.
            if let Err(e) = std::io::copy(&mut a.into_inner(), &mut std::io::sink())
                && !e.to_string().contains("invalid gzip header")
            {
                return Err(broken(&last));
            }
        }
        Format::Gz | Format::Xz | Format::Zst => {
            let (mut r, at) = tar_reader(path, fmt)?;
            out.stream(at, std::fs::metadata(path)?.len());
            let modified = std::fs::metadata(path)?.modified().ok();
            out.file(&single_name(path), modified, &mut r)?;
        }
        Format::Cab => {
            let folders = cab_check::check(path)?;
            out.total(folders.iter().flat_map(|f| &f.files).map(|f| f.1).sum());
            let mut cab = cab::Cabinet::new(BufReader::new(File::open(path)?)).map_err(damaged)?;
            let mut whole = cab::Cabinet::new(cab_check::Whole::open(path, &folders)?).map_err(damaged)?;
            let entries: Vec<Vec<(String, Option<SystemTime>)>> =
                cab.folder_entries().map(|f| f.file_entries().map(|e| (e.name().to_string(), cab_time(e))).collect()).collect();
            for (folder, names) in folders.iter().zip(&entries) {
                let mut order: Vec<usize> = (0..names.len().min(folder.files.len())).collect();
                order.sort_by_key(|i| folder.files[*i]);
                let Some((first, _)) = names.first().filter(|_| folder.size > 0) else { continue };
                // Files are looked up by name: the first one must not have a namesake.
                let unique = entries.iter().flatten().filter(|(n, _)| n == first).count() == 1;
                let mut all = if unique { Some(whole.read_file(first).map_err(|e| about(first, damaged(e)))?) } else { None };
                let mut at = 0;
                for i in order {
                    let ((name, modified), (offset, size)) = (&names[i], folder.files[i]);
                    match &mut all {
                        Some(r) if offset >= at => {
                            std::io::copy(&mut r.by_ref().take(offset - at), &mut std::io::sink()).map_err(|e| about(name, damaged(e)))?;
                            out.file(name, *modified, &mut r.by_ref().take(size))?;
                            at = offset + size;
                        }
                        _ => out.file(name, *modified, &mut cab.read_file(name).map_err(|e| about(name, damaged(e)))?)?,
                    }
                }
            }
        }
        Format::Lzh => {
            let names: Vec<String> = list(path, None)?.into_iter().map(|e| e.name).collect();
            let (mut r, at) = lzh_open(path)?;
            out.stream(at, std::fs::metadata(path)?.len());
            for name in &names {
                let (dir, modified) = (r.header().is_directory(), lzh_time(r.header()));
                if dir {
                    out.dir(name)?;
                } else if r.is_decoder_supported() {
                    out.file(name, modified, &mut Checked(&mut r))?;
                } else {
                    return Err(Error::Unsupported(format!("{name}: this LZH method")));
                }
                if !r.next_file().map_err(damaged)? {
                    break;
                }
            }
        }
    }
    Ok(())
}

/// An lzh file whose checksum is compared at its end, before the file counts as written.
struct Checked<'r, R>(&'r mut delharc::LhaDecodeReader<R>);

impl<R: Read> Read for Checked<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.0.read(buf)?;
        if n == 0 && !buf.is_empty() && !self.0.crc_is_ok() {
            return Err(std::io::Error::other("wrong checksum"));
        }
        Ok(n)
    }
}

#[cfg(test)]
mod tests;
