// Compiles the vendored Scintilla (5.7.0) and a subset of Lexilla (5.6.0) lexers statically.
use std::path::Path;

fn sources(dir: &str, skip: &[&str]) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("{dir}: {e}"))
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "cxx"))
        .filter(|p| !skip.iter().any(|s| p.file_name().is_some_and(|n| n == *s)))
        .map(|p| p.display().to_string())
        .collect();
    v.sort();
    v
}

fn main() {
    // docs.rs builds documentation on Linux: the C++ is not needed for that and cannot be compiled there.
    if std::env::var_os("DOCS_RS").is_some() {
        return;
    }
    println!("cargo:rerun-if-changed=vendor");
    println!("cargo:rerun-if-changed=cpp");
    let mut b = cc::Build::new();
    b.cpp(true)
        .std("c++20")
        .define("STATIC_BUILD", None)
        .define("SCI_LEXER", None)
        .define("NDEBUG", None)
        .define("UNICODE", None)
        .define("_UNICODE", None)
        .define("NOMINMAX", None)
        .include("vendor/scintilla/include")
        .include("vendor/scintilla/src")
        .include("vendor/scintilla/win32")
        .include("vendor/lexilla/include")
        .include("vendor/lexilla/lexlib")
        .warnings(false);
    let msvc = std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc");
    if msvc {
        b.flag("/EHsc").flag("/utf-8").flag("/O2").flag("/GL-");
    } else {
        b.flag("-O2");
    }
    for f in sources("vendor/scintilla/src", &[])
        .iter()
        .chain(&sources("vendor/scintilla/win32", &[]))
        .chain(&sources("vendor/lexilla/lexlib", &[]))
        .chain(&sources("vendor/lexilla/lexers", &[]))
    {
        b.file(f);
    }
    b.file(Path::new("cpp/catalogue.cxx"));
    b.compile("lbf_scintilla");
    for lib in ["user32", "gdi32", "imm32", "ole32", "oleaut32", "uuid", "msimg32", "comctl32", "advapi32"] {
        println!("cargo:rustc-link-lib={lib}");
    }
    if !msvc {
        println!("cargo:rustc-link-lib=stdc++");
    }
}
