use super::*;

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
