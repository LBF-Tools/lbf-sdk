use super::*;
use std::io::Write;
use std::time::Duration;

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("lbfarchive-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn tree(root: &Path) -> PathBuf {
    let src = root.join("project");
    std::fs::create_dir_all(src.join("docs/fa")).unwrap();
    std::fs::write(src.join("readme.txt"), "hello").unwrap();
    std::fs::write(src.join("docs/fa/سلام.txt"), "درود بر شما").unwrap();
    std::fs::write(src.join("big.bin"), (0..300_000u32).map(|i| (i % 251) as u8).collect::<Vec<_>>()).unwrap();
    src
}

fn same(a: &Path, b: &Path) {
    for rel in ["readme.txt", "docs/fa/سلام.txt", "big.bin"] {
        assert_eq!(std::fs::read(a.join(rel)).unwrap(), std::fs::read(b.join(rel)).unwrap(), "{rel}");
    }
}

#[test]
fn round_trips() {
    for fmt in [Format::Zip, Format::SevenZ, Format::Tar, Format::TarGz, Format::TarXz, Format::TarZst] {
        let r = tmp(fmt.extension());
        let src = tree(&r);
        let arc = r.join(format!("out.{}", fmt.extension()));
        create(std::slice::from_ref(&src), &arc, fmt, None, &mut |_, _| true).unwrap();
        assert_eq!(detect(&arc), Some(fmt));
        let entries = list(&arc, None).unwrap();
        assert!(entries.iter().any(|e| e.name.ends_with("سلام.txt")), "{fmt:?} {entries:?}");
        let dest = smart_dest(&arc, &entries, &r.join("x"));
        assert_eq!(dest, r.join("x"), "single top folder → no extra folder");
        extract(&arc, &dest, None, &mut |_, _| true).unwrap();
        same(&src, &dest.join("project"));
        let _ = std::fs::remove_dir_all(&r);
    }
}

#[test]
fn passwords() {
    for fmt in [Format::Zip, Format::SevenZ] {
        let r = tmp(&format!("pw-{}", fmt.extension()));
        let src = tree(&r);
        let arc = r.join(format!("secret.{}", fmt.extension()));
        create(std::slice::from_ref(&src), &arc, fmt, Some("رمز-123"), &mut |_, _| true).unwrap();
        let none = extract(&arc, &r.join("a"), None, &mut |_, _| true);
        assert!(matches!(none, Err(Error::NeedPassword) | Err(Error::WrongPassword)), "{fmt:?}: {none:?}");
        let bad = extract(&arc, &r.join("b"), Some("nope"), &mut |_, _| true);
        assert!(bad.is_err(), "{fmt:?}");
        extract(&arc, &r.join("c"), Some("رمز-123"), &mut |_, _| true).unwrap();
        same(&src, &r.join("c/project"));
        let _ = std::fs::remove_dir_all(&r);
    }
}

#[test]
fn single_file_streams() {
    let r = tmp("single");
    std::fs::write(r.join("log.txt"), "line\n".repeat(1000)).unwrap();
    let mut gz = flate2::write::GzEncoder::new(File::create(r.join("log.txt.gz")).unwrap(), flate2::Compression::default());
    gz.write_all(&std::fs::read(r.join("log.txt")).unwrap()).unwrap();
    gz.finish().unwrap();
    extract(&r.join("log.txt.gz"), &r.join("out"), None, &mut |_, _| true).unwrap();
    assert_eq!(std::fs::read(r.join("out/log.txt")).unwrap(), std::fs::read(r.join("log.txt")).unwrap());
    let _ = std::fs::remove_dir_all(&r);
}

#[test]
fn zip_slip_is_blocked() {
    let r = tmp("slip");
    let arc = r.join("evil.zip");
    let mut z = zip::ZipWriter::new(File::create(&arc).unwrap());
    let o = zip::write::SimpleFileOptions::default();
    z.start_file("../../escaped.txt", o).unwrap();
    z.write_all(b"x").unwrap();
    z.start_file("ok/inside.txt", o).unwrap();
    z.write_all(b"y").unwrap();
    z.finish().unwrap();
    let n = extract(&arc, &r.join("dest"), None, &mut |_, _| true).unwrap();
    assert_eq!(n, 1);
    assert!(r.join("dest/ok/inside.txt").exists());
    assert!(!r.join("escaped.txt").exists() && !r.parent().unwrap().join("escaped.txt").exists());
    assert_eq!(safe_join(Path::new("C:\\d"), "C:\\Windows\\x"), None);
    assert_eq!(safe_join(Path::new("C:\\d"), "a/b:c?.txt"), Some(PathBuf::from("C:\\d\\a\\b_c_.txt")));
    let _ = std::fs::remove_dir_all(&r);
}

#[test]
fn smart_extract_rules() {
    let e = |n: &str| Entry { name: n.into(), ..Default::default() };
    let p = Path::new("C:\\dl");
    assert_eq!(smart_dest(Path::new("C:\\dl\\photos.zip"), &[e("a.jpg"), e("b.jpg")], p), PathBuf::from("C:\\dl\\photos"));
    assert_eq!(smart_dest(Path::new("C:\\dl\\x.tar.gz"), &[e("x/1"), e("x/2")], p), PathBuf::from("C:\\dl"));
    assert_eq!(smart_dest(Path::new("C:\\dl\\one.zip"), &[e("only.txt")], p), PathBuf::from("C:\\dl"));
}

#[test]
fn reads_single_files_in_any_order() {
    for fmt in [Format::Zip, Format::SevenZ, Format::Tar] {
        let r = tmp(&format!("reader-{}", fmt.extension()));
        let src = tree(&r);
        // A name that says nothing about the format (comic books: .cbz, .cb7, .cbt).
        let arc = r.join("book.cbx");
        create(std::slice::from_ref(&src), &arc, fmt, None, &mut |_, _| true).unwrap();
        assert_eq!(detect(&arc), Some(fmt));
        let mut rd = Reader::open(&arc, None).unwrap();
        let files: Vec<(usize, String)> = rd.entries().iter().enumerate().filter(|(_, e)| !e.is_dir).map(|(i, e)| (i, e.name.clone())).collect();
        assert_eq!(files.len(), 3, "{fmt:?}");
        for (i, name) in files.iter().chain(files.iter().rev()) {
            let want = std::fs::read(r.join(name)).unwrap();
            // A short read must not spoil the full one after it.
            assert_eq!(rd.read_start(*i, 4).unwrap(), want[..4], "{fmt:?} {name}");
            assert_eq!(rd.read(*i, 1 << 20).unwrap(), want, "{fmt:?} {name}");
        }
        let big = files.iter().find(|(_, n)| n.ends_with("big.bin")).unwrap().0;
        assert!(matches!(rd.read(big, 1000), Err(Error::Unsupported(_))), "{fmt:?}");
        assert!(rd.read(999, 1000).is_err());
        let _ = std::fs::remove_dir_all(&r);
    }
}

#[test]
fn reader_passwords_and_stream_formats() {
    let r = tmp("reader-pw");
    let src = tree(&r);
    for fmt in [Format::Zip, Format::SevenZ] {
        let arc = r.join(format!("s.{}", fmt.extension()));
        create(std::slice::from_ref(&src), &arc, fmt, Some("رمز-123"), &mut |_, _| true).unwrap();
        let locked = Reader::open(&arc, None).and_then(|mut x| {
            let i = x.entries().iter().position(|e| e.name.ends_with("readme.txt")).unwrap();
            x.read(i, 1000)
        });
        assert!(matches!(locked, Err(Error::NeedPassword) | Err(Error::WrongPassword)), "{fmt:?}: {locked:?}");
        let mut x = Reader::open(&arc, Some("رمز-123")).unwrap();
        let i = x.entries().iter().position(|e| e.name.ends_with("readme.txt")).unwrap();
        assert_eq!(x.read(i, 1000).unwrap(), b"hello");
    }
    let gz = r.join("s.tar.gz");
    create(std::slice::from_ref(&src), &gz, Format::TarGz, None, &mut |_, _| true).unwrap();
    assert!(matches!(Reader::open(&gz, None), Err(Error::Unsupported(_))));
    let _ = std::fs::remove_dir_all(&r);
}

fn go(_: usize, _: usize) -> bool {
    true
}

fn zip_of(p: &Path, items: &[(&str, &[u8])]) {
    let mut z = zip::ZipWriter::new(File::create(p).unwrap());
    for (n, d) in items {
        z.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(d).unwrap();
    }
    z.finish().unwrap();
}

/// A tar with any names: kind '0' file (data), '5' folder, '1' hard link and '2' symlink (data = target).
fn tar_of(p: &Path, items: &[(&str, u8, &[u8])]) {
    let mut out = vec![];
    for (name, kind, data) in items {
        let mut h = [0u8; 512];
        h[..name.len()].copy_from_slice(name.as_bytes());
        h[100..107].copy_from_slice(b"0000644");
        let size = if *kind == b'0' { data.len() } else { 0 };
        h[124..135].copy_from_slice(format!("{size:011o}").as_bytes());
        h[136..147].copy_from_slice(b"07346545000"); // 2001-09-09
        h[156] = *kind;
        if size == 0 {
            h[157..157 + data.len()].copy_from_slice(data);
        }
        h[257..265].copy_from_slice(b"ustar\x0000");
        h[148..156].fill(b' ');
        let sum: u32 = h.iter().map(|b| *b as u32).sum();
        h[148..155].copy_from_slice(format!("{sum:06o}\0").as_bytes());
        out.extend(h);
        if size > 0 {
            out.extend(*data);
            out.resize(out.len().div_ceil(512) * 512, 0);
        }
    }
    out.resize(out.len() + 1024, 0);
    std::fs::write(p, out).unwrap();
}

/// All files below `p` with their content, sorted.
fn files(p: &Path) -> Vec<(String, String)> {
    let (mut out, mut stack) = (vec![], vec![p.to_path_buf()]);
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(d).unwrap().flatten() {
            if e.path().is_dir() {
                stack.push(e.path());
            } else {
                let name = e.path().strip_prefix(p).unwrap().display().to_string().replace('\\', "/");
                out.push((name, String::from_utf8_lossy(&std::fs::read(e.path()).unwrap()).into_owned()));
            }
        }
    }
    out.sort();
    out
}

fn pairs(v: &[(&str, &str)]) -> Vec<(String, String)> {
    v.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect()
}

#[test]
fn never_overwrites() {
    let r = tmp("keep");
    std::fs::create_dir_all(r.join("d/album")).unwrap();
    std::fs::write(r.join("d/notes.txt"), "MINE").unwrap();
    std::fs::write(r.join("d/album/1.jpg"), "MINE").unwrap();
    zip_of(&r.join("a.zip"), &[("notes.txt", b"new"), ("album/1.jpg", b"new"), ("album/2.jpg", b"new")]);
    let rep = unpack(&r.join("a.zip"), &r.join("d"), None, &mut go).unwrap();
    assert!(rep.renamed && rep.files == 3 && rep.top.is_none());
    let want = [("album (2)/1.jpg", "new"), ("album (2)/2.jpg", "new"), ("album/1.jpg", "MINE"), ("notes (2).txt", "new"), ("notes.txt", "MINE")];
    assert_eq!(files(&r.join("d")), pairs(&want));
    // The same name twice in one archive, and names that are the same on Windows.
    zip_of(&r.join("b.zip"), &[("x/A.txt", b"1"), ("x/a.txt", b"2"), ("x/q:r", b"3"), ("x/q?r", b"4")]);
    let rep = unpack(&r.join("b.zip"), &r.join("e"), None, &mut go).unwrap();
    assert_eq!((rep.files, rep.top), (4, Some(r.join("e").join("x"))));
    assert_eq!(files(&r.join("e")), pairs(&[("x/A.txt", "1"), ("x/a (2).txt", "2"), ("x/q_r", "3"), ("x/q_r (2)", "4")]));
    let _ = std::fs::remove_dir_all(&r);
}

#[test]
fn damaged_or_cancelled_leaves_no_half_files() {
    let r = tmp("damage");
    let big: Vec<u8> = (0..900_000u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8).collect();
    std::fs::write(r.join("big.bin"), &big).unwrap();
    for fmt in [Format::Zip, Format::SevenZ, Format::TarGz, Format::TarXz, Format::TarZst] {
        let a = r.join(format!("a.{}", fmt.extension()));
        create(&[r.join("big.bin")], &a, fmt, None, &mut go).unwrap();
        assert_eq!(test(&a, None, &mut go), Ok(1), "{fmt:?}");
        // Cancelling in the middle of the only file.
        let stop = unpack(&a, &r.join("c"), None, &mut |d, t| t == 0 || d < t / 2);
        assert_eq!(stop, Err(Error::Cancelled), "{fmt:?}");
        assert!(!r.join("c").exists(), "{fmt:?}");
        let mut raw = std::fs::read(&a).unwrap();
        let mid = raw.len() / 2;
        raw[mid..mid + 40].fill(0x55);
        std::fs::write(&a, raw).unwrap();
        for e in [test(&a, None, &mut go).unwrap_err(), unpack(&a, &r.join("d"), None, &mut go).unwrap_err()] {
            assert!(matches!(&e, Error::Corrupt(s) if s.contains("big.bin")), "{fmt:?} {e:?}");
        }
        // In a compressed tar the damage may only show up after the file.
        assert!(matches!(fmt, Format::TarGz | Format::TarXz | Format::TarZst) || !r.join("d").exists(), "{fmt:?}");
        let _ = std::fs::remove_dir_all(r.join("d"));
    }
    let _ = std::fs::remove_dir_all(&r);
}

#[test]
fn a_wrong_checksum_at_the_end_is_noticed() {
    let r = tmp("crc");
    std::fs::write(r.join("a.txt"), "hello").unwrap();
    let a = r.join("a.tar.gz");
    create(&[r.join("a.txt")], &a, Format::TarGz, None, &mut go).unwrap();
    let mut raw = std::fs::read(&a).unwrap();
    raw.extend([0; 512]); // padding, as tapes have
    std::fs::write(&a, &raw).unwrap();
    assert_eq!(test(&a, None, &mut go), Ok(1));
    let crc = raw.len() - 512 - 8;
    raw[crc] ^= 1;
    std::fs::write(&a, &raw).unwrap();
    assert!(matches!(test(&a, None, &mut go), Err(Error::Corrupt(_))));
    let _ = std::fs::remove_dir_all(&r);
}

#[test]
fn odd_tars() {
    let r = tmp("odd");
    let t = r.join("t.tar");
    // Packed with "tar -cf t.tar .": everything starts with "./", which is not a folder of its own.
    tar_of(&t, &[("./", b'5', b""), ("./a.txt", b'0', b"a"), ("./b.txt", b'0', b"b")]);
    assert_eq!(smart_dest(&t, &list(&t, None).unwrap(), &r), r.join("t"));
    tar_of(
        &t,
        &[("d/a:b?.txt", b'0', b"1"), ("d/link", b'2', b"a"), ("d/x", b'0', b"2"), ("d/hard", b'1', b"d/x"), ("../up", b'0', b"3"), ("d/z", b'0', b"4")],
    );
    let rep = unpack(&t, &r.join("o"), None, &mut go).unwrap();
    assert_eq!(rep.skipped, ["d/link", "../up"]);
    assert_eq!(files(&r.join("o")), pairs(&[("d/a_b_.txt", "1"), ("d/hard", "2"), ("d/x", "2"), ("d/z", "4")]));
    assert_eq!(std::fs::metadata(r.join("o/d/x")).unwrap().modified().unwrap(), SystemTime::UNIX_EPOCH + Duration::from_secs(0o7346545000));
    let _ = std::fs::remove_dir_all(&r);
}

#[test]
fn skipping_in_a_solid_7z_keeps_the_rest_intact() {
    let r = tmp("solid");
    let mut w = sevenz_rust2::ArchiveWriter::create(r.join("s.7z")).unwrap();
    let names = ["ok/1.txt", "../evil.txt", "ok/2.txt"];
    let entries = names.iter().map(|n| sevenz_rust2::ArchiveEntry::new_file(n)).collect();
    w.push_archive_entries(entries, names.iter().map(|n| sevenz_rust2::SourceReader::new(n.as_bytes())).collect()).unwrap();
    w.finish().unwrap();
    let rep = unpack(&r.join("s.7z"), &r.join("o"), None, &mut go).unwrap();
    assert_eq!((rep.files, rep.skipped.len()), (2, 1));
    assert_eq!(files(&r.join("o")), pairs(&[("ok/1.txt", "ok/1.txt"), ("ok/2.txt", "ok/2.txt")]));
    let _ = std::fs::remove_dir_all(&r);
}

#[test]
fn dates_survive() {
    let r = tmp("dates");
    // One in winter and one in summer, both on even seconds (all that zip can hold).
    let times = [1_700_000_000u64, 1_720_000_000].map(|s| SystemTime::UNIX_EPOCH + Duration::from_secs(s));
    let src = r.join("s");
    std::fs::create_dir_all(&src).unwrap();
    for (i, t) in times.iter().enumerate() {
        File::create(src.join(format!("{i}"))).unwrap().set_modified(*t).unwrap();
        assert_eq!(time::from_local(time::to_local(*t).unwrap()), Some(*t));
    }
    for fmt in [Format::Zip, Format::SevenZ, Format::Tar] {
        let a = r.join(format!("a.{}", fmt.extension()));
        create(std::slice::from_ref(&src), &a, fmt, None, &mut go).unwrap();
        unpack(&a, &r.join(fmt.extension()), None, &mut go).unwrap();
        for (i, t) in times.iter().enumerate() {
            assert_eq!(std::fs::metadata(r.join(fmt.extension()).join(format!("s/{i}"))).unwrap().modified().unwrap(), *t, "{fmt:?}");
        }
    }
    let _ = std::fs::remove_dir_all(&r);
}

#[test]
fn creating_is_complete_or_fails() {
    use std::os::windows::fs::OpenOptionsExt;
    let r = tmp("make");
    for d in ["p1", "p2", "busy"] {
        std::fs::create_dir_all(r.join(d)).unwrap();
        std::fs::write(r.join(d).join("same.txt"), d).unwrap();
    }
    for fmt in [Format::Zip, Format::SevenZ, Format::Tar, Format::TarGz, Format::TarXz, Format::TarZst] {
        let a = r.join(format!("a.{}", fmt.extension()));
        create(&[r.join("p1/same.txt"), r.join("p2/same.txt")], &a, fmt, None, &mut go).unwrap();
        unpack(&a, &r.join(fmt.extension()), None, &mut go).unwrap();
        assert_eq!(files(&r.join(fmt.extension())), pairs(&[("same (2).txt", "p2"), ("same.txt", "p1")]), "{fmt:?}");
    }
    // Something that cannot be read: an error with its name, and the older archive stays as it was.
    let mut lock = File::options().write(true).create(true).truncate(true).share_mode(0).open(r.join("busy/locked.db")).unwrap();
    lock.write_all(b"data").unwrap();
    std::fs::write(r.join("busy/z.txt"), "z").unwrap();
    std::fs::write(r.join("old"), "OLD").unwrap();
    for fmt in [Format::Zip, Format::Tar] {
        let e = create(&[r.join("busy")], &r.join("old"), fmt, None, &mut go).unwrap_err();
        assert!(e.to_string().contains("locked.db"), "{fmt:?} {e}");
    }
    assert!(create(&[r.join("gone")], &r.join("old"), Format::Zip, None, &mut go).unwrap_err().to_string().contains("gone"));
    assert_eq!(std::fs::read(r.join("old")).unwrap(), b"OLD");
    assert!(!r.join("old.lbfpart").exists());
    drop(lock);
    let _ = std::fs::remove_dir_all(&r);
}

#[test]
fn names_and_formats_are_recognised() {
    let r = tmp("names");
    // The content counts, not the extension.
    tar_of(&r.join("really.zip"), &[("a", b'0', b"a")]);
    assert_eq!(detect(&r.join("really.zip")), Some(Format::Tar));
    // An archive under another extension: the new folder must not collide with the file.
    zip_of(&r.join("book.cbz"), &[("1.jpg", b"1"), ("2.jpg", b"2")]);
    zip_of(&r.join("bare"), &[("1.jpg", b"1"), ("2.jpg", b"2")]);
    for (a, want) in [("book.cbz", "book"), ("bare", "bare (2)")] {
        let a = r.join(a);
        assert_eq!(smart_dest(&a, &list(&a, None).unwrap(), &r), r.join(want));
    }
    assert_eq!(decode_names(vec![b"r\x82sum\x82.txt".to_vec(), b"\x81ber.txt".to_vec()]), ["résumé.txt", "über.txt"]);
    let sjis = |s: &str| lbf_text::encoding::encode(s, lbf_text::encoding::TextEncoding::from_label("shift_jis", false).unwrap()).unwrap();
    // A level 0 lzh with stored files, as LHA for DOS wrote them (表 contains a 0x5C byte, which is not a separator).
    let mut lzh = vec![];
    for (name, good) in [("写真\\表紙.txt", true), ("写真\\説明.txt", false)] {
        let (n, data) = (sjis(name), b"123456789");
        let mut h = b"-lh0-".to_vec();
        h.extend([9u32.to_le_bytes(), 9u32.to_le_bytes(), 0x2C21_6000u32.to_le_bytes()].concat());
        h.extend([0x20, 0, n.len() as u8]);
        h.extend(&n);
        h.extend((if good { 0xBB3Du16 } else { 0 }).to_le_bytes()); // CRC-16/ARC of the data
        lzh.extend([h.len() as u8, h.iter().fold(0u8, |a, b| a.wrapping_add(*b))]);
        lzh.extend(h);
        lzh.extend(data);
    }
    lzh.push(0);
    std::fs::write(r.join("old.dat"), lzh).unwrap();
    assert_eq!(list(&r.join("old.dat"), None).unwrap().into_iter().map(|e| e.name).collect::<Vec<_>>(), ["写真/表紙.txt", "写真/説明.txt"]);
    assert!(matches!(unpack(&r.join("old.dat"), &r.join("l"), None, &mut go), Err(Error::Corrupt(s)) if s.contains("説明")));
    assert_eq!(files(&r.join("l")), pairs(&[("写真/表紙.txt", "123456789")]));
    // Device names.
    for (n, want) in [("d/NUL", "d/_NUL"), ("d/com1.log", "d/_com1.log"), ("d/...", "d/_"), ("d/company.txt", "d/company.txt"), ("./a\\b", "a/b")] {
        assert_eq!(clean_parts(n).unwrap().join("/"), want);
    }
    let _ = std::fs::remove_dir_all(&r);
}

#[test]
fn the_internet_mark_is_passed_on() {
    let r = tmp("zone");
    zip_of(&r.join("a.zip"), &[("setup.exe", b"x")]);
    let mark = b"[ZoneTransfer]\r\nZoneId=3\r\n";
    std::fs::write(r.join("a.zip:Zone.Identifier"), mark).unwrap();
    unpack(&r.join("a.zip"), &r.join("o"), None, &mut go).unwrap();
    assert_eq!(std::fs::read(r.join("o/setup.exe:Zone.Identifier")).unwrap(), mark);
    let _ = std::fs::remove_dir_all(&r);
}

/// `makecab` is part of Windows. Two folders, and files that are not in the order of their data.
#[test]
fn cabinets_are_read_folder_by_folder() {
    let r = tmp("cab");
    let mut want = vec![];
    let mut ddf = String::from(".Set CabinetNameTemplate=t.cab\r\n.Set DiskDirectory1=.\r\n.Set Cabinet=on\r\n.Set Compress=on\r\n");
    for i in 0..30u32 {
        let text: String = (0..i * 700).map(|x| char::from(b'a' + (x.wrapping_mul(i + 7) % 23) as u8)).collect();
        std::fs::write(r.join(format!("f{i:02}.txt")), &text).unwrap();
        ddf += &format!("{}f{i:02}.txt\r\n", if i == 15 { ".New Folder\r\n" } else { "" });
        want.push((format!("f{i:02}.txt"), text));
    }
    std::fs::write(r.join("t.ddf"), ddf).unwrap();
    let made = std::process::Command::new("makecab").args(["/F", "t.ddf"]).current_dir(&r).output().unwrap();
    assert!(made.status.success(), "{}", String::from_utf8_lossy(&made.stdout));
    assert!(cab_check::check(&r.join("t.cab")).unwrap().len() > 1);
    assert_eq!(unpack(&r.join("t.cab"), &r.join("o"), None, &mut go).unwrap().files, 30);
    assert!(files(&r.join("o")) == want);
    let _ = std::fs::remove_dir_all(&r);
}
