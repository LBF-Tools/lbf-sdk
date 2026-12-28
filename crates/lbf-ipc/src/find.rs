// SPDX-License-Identifier: MIT
//! LBF Find's query API (protocol version 1): search under a folder, and folder sizes, from Find's live index.
//! Used by LBF Files (search box, folder sizes) — and available to any tool that wants instant file search.

use serde::{Deserialize, Serialize};
use std::time::Duration;

pub const SERVICE: &str = "Find.Query";
pub const VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "lowercase")]
pub enum Request {
    /// Find's query language (`report ext:pdf size:>1mb`), limited to `scope` (a folder) when given.
    Search { v: u32, query: String, scope: Option<String>, limit: usize },
    /// Total size of everything under each folder (None when the folder is not indexed).
    Sizes { v: u32, folders: Vec<String> },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Hit {
    /// Full path.
    pub p: String,
    /// Folder?
    pub d: bool,
    /// Size in bytes (files).
    pub s: u64,
    /// Modified, FILETIME ticks.
    pub m: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct Reply {
    pub v: u32,
    pub ok: bool,
    #[serde(default)]
    pub error: String,
    #[serde(default)]
    pub hits: Vec<Hit>,
    /// Matches before the limit was applied.
    #[serde(default)]
    pub total: usize,
    #[serde(default)]
    pub sizes: Vec<Option<u64>>,
    /// The index is still being built (results may be incomplete).
    #[serde(default)]
    pub building: bool,
}

/// Searches through a running LBF Find (`None`: Find is not running).
pub fn search(query: &str, scope: Option<&str>, limit: usize) -> Option<Reply> {
    let req = Request::Search { v: VERSION, query: query.into(), scope: scope.map(String::from), limit };
    crate::call(&crate::pipe_name(SERVICE), &req, Duration::from_millis(300)).filter(|r: &Reply| r.ok)
}

/// Folder sizes from a running LBF Find.
pub fn sizes(folders: &[String]) -> Option<Vec<Option<u64>>> {
    let req = Request::Sizes { v: VERSION, folders: folders.to_vec() };
    crate::call(&crate::pipe_name(SERVICE), &req, Duration::from_millis(300)).filter(|r: &Reply| r.ok).map(|r| r.sizes)
}

/// Is `path` inside (or equal to) folder `scope`? Case-insensitive, separator-aware.
pub fn under(path: &str, scope: &str) -> bool {
    let (p, s) = (path.to_lowercase(), scope.trim_end_matches('\\').to_lowercase());
    p == s || (p.starts_with(&s) && p.as_bytes().get(s.len()) == Some(&b'\\'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_serialize_with_versions() {
        let j = serde_json::to_string(&Request::Search { v: 1, query: "ext:pdf".into(), scope: Some(r"C:\a".into()), limit: 10 }).unwrap();
        assert!(j.contains("\"op\":\"search\"") && j.contains("\"v\":1"));
        let r: Request = serde_json::from_str(r#"{"op":"sizes","v":1,"folders":["C:\\x"]}"#).unwrap();
        assert!(matches!(r, Request::Sizes { .. }));
        // Fields a newer server adds are ignored; missing optional ones default.
        let rep: Reply = serde_json::from_str(r#"{"v":2,"ok":true,"hits":[],"future":1}"#).unwrap();
        assert!(rep.ok && rep.sizes.is_empty());
        assert!(under(r"C:\Users\a\b.txt", r"C:\Users\a\") && under(r"C:\Users\A", r"c:\users\a") && !under(r"C:\Users\ab", r"C:\Users\a"));
    }
}
