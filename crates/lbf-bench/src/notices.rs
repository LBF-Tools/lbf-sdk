// SPDX-License-Identifier: MIT
//! `THIRD-PARTY-NOTICES.txt` for a release: the licence texts of everything linked into a program.
//!
//! The list comes from `cargo metadata` for one target: normal dependencies only (build tools, dev-dependencies and
//! procedural macros are not shipped). Texts are read from the crates' own packages, and from C code vendored in
//! ours (`vendor/<name>/License.txt`). A crate without any text gets the standard MIT text with its authors if it
//! offers MIT; anything else is an error, so a release never goes out with a licence missing.

use serde::Deserialize;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Deserialize)]
struct Metadata {
    packages: Vec<Package>,
    resolve: Resolve,
}
#[derive(Deserialize)]
struct Package {
    id: String,
    name: String,
    version: String,
    license: Option<String>,
    authors: Vec<String>,
    /// None for our own crates (path dependencies).
    source: Option<String>,
    manifest_path: PathBuf,
    targets: Vec<Target>,
}
#[derive(Deserialize)]
struct Target {
    kind: Vec<String>,
}
#[derive(Deserialize)]
struct Resolve {
    nodes: Vec<Node>,
}
#[derive(Deserialize)]
struct Node {
    id: String,
    deps: Vec<Dep>,
}
#[derive(Deserialize)]
struct Dep {
    pkg: String,
    dep_kinds: Vec<DepKind>,
}
#[derive(Deserialize)]
struct DepKind {
    /// None: a normal dependency.
    kind: Option<String>,
}

const MIT: &str = "Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the \"Software\"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED \"AS IS\", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.";

fn mit_for(holder: &str) -> String {
    format!("MIT License\n\nCopyright (c) {holder}\n\n{MIT}")
}

fn is_license_name(name: &str) -> bool {
    let n = name.to_uppercase();
    // Source code named after licences does not count.
    ["LICENSE", "LICENCE", "COPYING", "COPYRIGHT", "NOTICE", "UNLICENSE"].iter().any(|p| n.starts_with(p))
        && !["RS", "C", "H", "PY", "HTML", "TMPL", "JSON"].iter().any(|e| n.ends_with(&format!(".{e}")))
}

/// Licence files of a crate: at the top, and up to two folders down (C libraries bundled by `-sys` crates).
fn license_files(dir: &Path, depth: usize) -> Vec<PathBuf> {
    let mut out = vec![];
    let Ok(rd) = std::fs::read_dir(dir) else { return out };
    let mut entries: Vec<_> = rd.flatten().map(|e| e.path()).collect();
    entries.sort();
    for p in entries {
        let name = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
        if p.is_dir() {
            if depth > 0 && !["target", "tests", "benches", "examples", "node_modules"].contains(&name.as_str()) && !name.starts_with('.') {
                out.extend(license_files(&p, depth - 1));
            }
        } else if is_license_name(&name) || (dir.file_name().is_some_and(|d| d.eq_ignore_ascii_case("licenses")) && name.ends_with(".txt")) {
            out.push(p);
        }
    }
    out
}

/// "MIT OR Apache-2.0" lets us choose: MIT, when the crate has a text for it.
fn choose(license: &str, dir: &Path, files: Vec<PathBuf>) -> Vec<PathBuf> {
    let top = |p: &PathBuf| p.parent() == Some(dir);
    let is_mit = |p: &PathBuf| p.file_name().is_some_and(|n| n.to_string_lossy().to_uppercase().contains("MIT"));
    let free_choice = !license.contains(" AND ") && (license.contains(" OR ") || license.contains('/')) && license.contains("MIT");
    if free_choice && files.iter().any(|p| top(p) && is_mit(p)) {
        // Folders below may hold bundled code under other terms: always kept.
        files.into_iter().filter(|p| !top(p) || is_mit(p)).collect()
    } else {
        files
    }
}

fn read_text(p: &Path) -> String {
    let b = std::fs::read(p).unwrap_or_default();
    String::from_utf8_lossy(&b).trim_start_matches('\u{feff}').replace("\r\n", "\n").trim().to_string()
}

/// Packages linked into `roots`.
fn linked<'a>(m: &'a Metadata, roots: &[String]) -> Result<Vec<&'a Package>, String> {
    let by_id: HashMap<&str, &Package> = m.packages.iter().map(|p| (p.id.as_str(), p)).collect();
    let nodes: HashMap<&str, &Node> = m.resolve.nodes.iter().map(|n| (n.id.as_str(), n)).collect();
    let mut todo = vec![];
    for r in roots {
        let p = m.packages.iter().find(|p| p.name == *r && p.source.is_none()).ok_or_else(|| format!("no package {r} in the workspace"))?;
        todo.push(p.id.as_str());
    }
    let (mut seen, mut out) = (HashSet::new(), vec![]);
    while let Some(id) = todo.pop() {
        let Some(p) = by_id.get(id) else { continue };
        if !seen.insert(id) || p.targets.iter().any(|t| t.kind.iter().any(|k| k == "proc-macro")) {
            continue;
        }
        out.push(*p);
        if let Some(n) = nodes.get(id) {
            todo.extend(n.deps.iter().filter(|d| d.dep_kinds.iter().any(|k| k.kind.is_none())).map(|d| d.pkg.as_str()));
        }
    }
    out.sort_by(|a, b| (&a.name, &a.version).cmp(&(&b.name, &b.version)));
    Ok(out)
}

/// The notices of `packages`: identical texts once, with everything they apply to.
fn render(title: &str, packages: &[&Package]) -> Result<String, String> {
    let mut texts: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut missing = vec![];
    let mut add = |text: String, who: String| {
        let v = texts.entry(text).or_default();
        if !v.contains(&who) {
            v.push(who);
        }
    };
    add(mit_for("The Rust Project Contributors"), "Rust standard library (MIT OR Apache-2.0)".into());
    for p in packages {
        let dir = p.manifest_path.parent().unwrap_or(Path::new("."));
        if p.source.is_none() {
            // Our own code is covered by LICENSE; C code bundled with it is not.
            for v in std::fs::read_dir(dir.join("vendor")).into_iter().flatten().flatten().filter(|e| e.path().is_dir()) {
                let name = v.file_name().to_string_lossy().into_owned();
                let files = license_files(&v.path(), 1);
                if files.is_empty() {
                    missing.push(format!("{name} (bundled in {})", p.name));
                }
                files.iter().for_each(|f| add(read_text(f), name.clone()));
            }
            continue;
        }
        let license = p.license.clone().unwrap_or_default();
        let who = format!("{} {} ({})", p.name, p.version, if license.is_empty() { "see text" } else { &license });
        let files = choose(&license, dir, license_files(dir, 2));
        if !files.is_empty() {
            files.iter().for_each(|f| add(read_text(f), who.clone()));
        } else if license.contains("MIT") && !license.contains(" AND ") {
            let authors: Vec<&str> = p.authors.iter().map(|a| a.split('<').next().unwrap_or(a).trim()).collect();
            add(mit_for(&if authors.is_empty() { format!("the {} authors", p.name) } else { authors.join(", ") }), who);
        } else {
            missing.push(who);
        }
    }
    if !missing.is_empty() {
        return Err(format!("no licence text for: {}", missing.join(", ")));
    }
    let mut list: Vec<(String, Vec<String>)> = texts.into_iter().collect();
    list.sort_by(|a, b| a.1.cmp(&b.1));
    let line = "=".repeat(80);
    let mut s = format!("{title}\nThird-party software in this program, with its licences.\n");
    for (text, who) in list {
        s.push_str(&format!("\n{line}\n{}\n{line}\n\n{text}\n", who.join("\n")));
    }
    Ok(s.replace('\n', "\r\n"))
}

/// `notices --manifest Cargo.toml --target <triple> --package <name>... --title <text> --out <file>`
pub fn cmd_notices(args: &[String]) -> i32 {
    let (mut manifest, mut target, mut title, mut out, mut roots) = (String::from("Cargo.toml"), String::new(), String::new(), String::new(), vec![]);
    for a in args.as_chunks::<2>().0 {
        match a[0].as_str() {
            "--manifest" => manifest = a[1].clone(),
            "--target" => target = a[1].clone(),
            "--title" => title = a[1].clone(),
            "--out" => out = a[1].clone(),
            "--package" => roots.push(a[1].clone()),
            other => {
                eprintln!("unknown option {other}");
                return 2;
            }
        }
    }
    let run = || -> Result<(usize, String), String> {
        let o = Command::new("cargo")
            .args(["metadata", "--format-version", "1", "--locked", "--filter-platform", &target, "--manifest-path", &manifest])
            .output()
            .map_err(|e| format!("cannot run cargo: {e}"))?;
        if !o.status.success() {
            return Err(String::from_utf8_lossy(&o.stderr).into_owned());
        }
        let m: Metadata = serde_json::from_slice(&o.stdout).map_err(|e| e.to_string())?;
        let p = linked(&m, &roots)?;
        Ok((p.iter().filter(|p| p.source.is_some()).count(), render(&title, &p)?))
    };
    match run().and_then(|(n, s)| std::fs::write(&out, s).map(|_| n).map_err(|e| format!("{out}: {e}"))) {
        Ok(n) => {
            println!("notices for {n} crates: {out}");
            0
        }
        Err(e) => {
            eprintln!("notices: {e}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pkg(dir: &Path, name: &str, license: &str, ours: bool, kind: &str) -> Package {
        Package {
            id: name.into(),
            name: name.into(),
            version: "1.0.0".into(),
            license: Some(license.into()),
            authors: vec!["Ada <ada@example.com>".into()],
            source: (!ours).then(|| "registry".into()),
            manifest_path: dir.join(name).join("Cargo.toml"),
            targets: vec![Target { kind: vec![kind.into()] }],
        }
    }

    #[test]
    fn collects_what_is_linked() {
        let d = std::env::temp_dir().join(format!("lbf-notices-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let put = |p: &str, t: &str| {
            std::fs::create_dir_all(d.join(p).parent().unwrap()).unwrap();
            std::fs::write(d.join(p), t).unwrap();
        };
        put("tool/vendor/scintilla/License.txt", "scintilla text");
        put("dual/LICENSE-MIT", "dual mit");
        put("dual/LICENSE-APACHE", "dual apache");
        put("dual/zlib/COPYING", "bundled c");
        put("both/LICENSE", "both text");
        put("both/license.rs", "fn main() {}");
        let kinds = |k: Option<&str>| vec![DepKind { kind: k.map(str::to_string) }];
        let dep = |n: &str, k: Option<&str>| Dep { pkg: n.into(), dep_kinds: kinds(k) };
        let node = |id: &str, deps: Vec<Dep>| Node { id: id.into(), deps };
        let mut m = Metadata {
            packages: vec![
                pkg(&d, "tool", "MIT", true, "bin"),
                pkg(&d, "dual", "MIT OR Apache-2.0", false, "lib"),
                pkg(&d, "both", "MIT AND BSD-3-Clause", false, "lib"),
                pkg(&d, "bare", "MIT", false, "lib"),
                pkg(&d, "macro", "GPL-3.0", false, "proc-macro"),
                pkg(&d, "builder", "GPL-3.0", false, "lib"),
            ],
            resolve: Resolve {
                nodes: vec![
                    node("tool", vec![dep("dual", None), dep("macro", None), dep("builder", Some("build"))]),
                    node("dual", vec![dep("both", None), dep("bare", None)]),
                ],
            },
        };
        let names = |m: &Metadata| linked(m, &["tool".into()]).unwrap().iter().map(|p| p.name.clone()).collect::<Vec<_>>();
        assert_eq!(names(&m), ["bare", "both", "dual", "tool"]);
        let s = render("LBF Tool 1.0", &linked(&m, &["tool".into()]).unwrap()).unwrap();
        for want in ["scintilla text", "dual mit", "bundled c", "both text", "Copyright (c) Ada\r\n", "Rust standard library"] {
            assert!(s.contains(want), "{want}");
        }
        assert!(!s.contains("dual apache") && !s.contains("fn main"));
        // Not MIT and no text: refuse.
        m.packages[3].license = Some("BSD-3-Clause".into());
        assert!(render("x", &linked(&m, &["tool".into()]).unwrap()).unwrap_err().contains("bare"));
        assert!(linked(&m, &["nothing".into()]).is_err());
        let _ = std::fs::remove_dir_all(&d);
    }
}
