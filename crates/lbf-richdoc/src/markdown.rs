// SPDX-License-Identifier: MIT
//! Markdown (CommonMark + tables, strikethrough, task lists) read into the same paragraphs as HTML mail.
//! Raw HTML blocks go through the safe HTML reader; nothing is loaded — pictures are returned as sources for the
//! caller to resolve (local files relative to the document; web pictures only if the caller wants them).

use crate::{Doc, Para, Run};
use pulldown_cmark::{Event, HeadingLevel, Options, Parser, Tag, TagEnd};
use std::path::Path;

struct B {
    paras: Vec<Para>,
    cur: Para,
    bold: u32,
    italic: u32,
    strike: u32,
    size: u32,
    quote: u32,
    lists: Vec<Option<u64>>,
    link: Option<String>,
    code_block: bool,
    image: Option<(String, String)>,
    in_head: bool,
    remote: usize,
}

impl B {
    fn flush(&mut self) {
        if self.cur.runs.iter().any(|r| r.image.is_some() || !r.text.trim().is_empty()) {
            let mut p = std::mem::take(&mut self.cur);
            p.indent = self.quote + self.lists.len() as u32;
            self.paras.push(p);
        }
        self.cur = Para::default();
    }

    fn text(&mut self, t: &str, mono: bool) {
        let run = Run {
            text: t.to_string(),
            bold: self.bold > 0 || self.in_head || self.size > 0,
            italic: self.italic > 0,
            underline: self.link.is_some(),
            mono,
            muted: self.quote > 0,
            size: self.size,
            link: self.link.clone(),
            image: None,
            strike: self.strike > 0,
        };
        match self.cur.runs.last_mut() {
            Some(l) if Run { text: String::new(), ..l.clone() } == Run { text: String::new(), ..run.clone() } => l.text.push_str(t),
            _ => self.cur.runs.push(run),
        }
    }
}

fn heading_size(l: HeadingLevel) -> u32 {
    // Half-points, against a 10-pt body.
    match l {
        HeadingLevel::H1 => 34,
        HeadingLevel::H2 => 28,
        HeadingLevel::H3 => 24,
        _ => 21,
    }
}

fn resolve(dest: &str, base: Option<&Path>) -> String {
    let low = dest.to_ascii_lowercase();
    if low.starts_with("http://") || low.starts_with("https://") || low.starts_with("data:") {
        return dest.to_string();
    }
    let decoded = dest.replace("%20", " ");
    let p = Path::new(decoded.trim_start_matches("file:///"));
    match base {
        Some(b) if p.is_relative() => b.join(p).to_string_lossy().into_owned(),
        _ => p.to_string_lossy().into_owned(),
    }
}

/// Markdown → paragraphs. `base` is the document's folder (for relative picture paths).
pub fn markdown_doc(text: &str, base: Option<&Path>) -> Doc {
    let opts = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    let mut b = B {
        paras: vec![],
        cur: Para::default(),
        bold: 0,
        italic: 0,
        strike: 0,
        size: 0,
        quote: 0,
        lists: vec![],
        link: None,
        code_block: false,
        image: None,
        in_head: false,
        remote: 0,
    };
    for ev in Parser::new_ext(text, opts) {
        match ev {
            Event::Start(Tag::Heading { level, .. }) => {
                b.flush();
                b.size = heading_size(level);
            }
            Event::End(TagEnd::Heading(_)) => {
                b.flush();
                b.size = 0;
            }
            Event::End(TagEnd::Paragraph) => b.flush(),
            Event::Start(Tag::BlockQuote(_)) => {
                b.flush();
                b.quote += 1;
            }
            Event::End(TagEnd::BlockQuote(_)) => {
                b.flush();
                b.quote = b.quote.saturating_sub(1);
            }
            Event::Start(Tag::CodeBlock(_)) => {
                b.flush();
                b.code_block = true;
            }
            Event::End(TagEnd::CodeBlock) => b.code_block = false,
            Event::Start(Tag::List(start)) => {
                b.flush();
                b.lists.push(start);
            }
            Event::End(TagEnd::List(_)) => {
                b.flush();
                b.lists.pop();
            }
            Event::Start(Tag::Item) => {
                b.flush();
                let marker = match b.lists.last_mut() {
                    Some(Some(n)) => {
                        let m = format!("{n}. ");
                        *n += 1;
                        m
                    }
                    _ => "• ".to_string(),
                };
                b.text(&marker, false);
            }
            Event::End(TagEnd::Item) => b.flush(),
            Event::Start(Tag::Emphasis) => b.italic += 1,
            Event::End(TagEnd::Emphasis) => b.italic = b.italic.saturating_sub(1),
            Event::Start(Tag::Strong) => b.bold += 1,
            Event::End(TagEnd::Strong) => b.bold = b.bold.saturating_sub(1),
            Event::Start(Tag::Strikethrough) => b.strike += 1,
            Event::End(TagEnd::Strikethrough) => b.strike = b.strike.saturating_sub(1),
            Event::Start(Tag::Link { dest_url, .. }) => {
                let ok = ["http://", "https://", "mailto:"].iter().any(|p| dest_url.to_ascii_lowercase().starts_with(p));
                b.link = ok.then(|| dest_url.to_string());
            }
            Event::End(TagEnd::Link) => b.link = None,
            Event::Start(Tag::Image { dest_url, .. }) => {
                let src = resolve(&dest_url, base);
                if src.starts_with("http") {
                    b.remote += 1;
                }
                b.image = Some((src, String::new()));
            }
            Event::End(TagEnd::Image) => {
                if let Some((src, alt)) = b.image.take() {
                    b.cur.runs.push(Run { text: alt, muted: true, link: b.link.clone(), image: Some(src), ..Default::default() });
                }
            }
            Event::Start(Tag::TableHead) => b.in_head = true,
            Event::End(TagEnd::TableHead) => {
                b.flush();
                b.in_head = false;
            }
            Event::End(TagEnd::TableRow) => b.flush(),
            Event::Start(Tag::TableCell) => {
                if !b.cur.runs.is_empty() {
                    let st = std::mem::replace(&mut b.bold, 0);
                    let head = std::mem::replace(&mut b.in_head, false);
                    b.cur.runs.push(Run { text: "  │  ".into(), muted: true, ..Default::default() });
                    b.bold = st;
                    b.in_head = head;
                }
            }
            Event::Text(t) => {
                if b.code_block {
                    let indent = b.quote + b.lists.len() as u32;
                    let lines: Vec<&str> = t.split('\n').collect();
                    let n = if t.ends_with('\n') { lines.len() - 1 } else { lines.len() };
                    for l in &lines[..n] {
                        b.paras.push(Para {
                            runs: vec![Run { text: l.trim_end_matches('\r').to_string(), mono: true, ..Default::default() }],
                            indent: indent + 1,
                            pre: true,
                        });
                    }
                } else if let Some((_, alt)) = b.image.as_mut() {
                    alt.push_str(&t);
                } else {
                    b.text(&t, false);
                }
            }
            Event::Code(t) => b.text(&t, true),
            Event::SoftBreak => b.text(" ", false),
            Event::HardBreak => b.text("\n", false),
            Event::Rule => {
                b.flush();
                b.paras.push(Para {
                    runs: vec![Run { text: "────────────────".into(), muted: true, ..Default::default() }], ..Default::default()
                });
            }
            Event::TaskListMarker(done) => b.text(if done { "☑ " } else { "☐ " }, false),
            Event::Html(h) => {
                b.flush();
                let d = crate::html_doc(&h);
                b.remote += d.blocked_images;
                b.paras.extend(d.paras);
            }
            Event::InlineHtml(h) if h.trim().to_ascii_lowercase().starts_with("<br") => b.text("\n", false),
            _ => {}
        }
    }
    b.flush();
    Doc { paras: b.paras, blocked_images: b.remote }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_reads_like_a_document() {
        let md = "# Title\n\nSome **bold**, *it* and `code` with a [link](https://x.y/z) and [local](other.md).\n\n- one\n- two\n  1. a\n  2. b\n\n> quoted ~~old~~\n\n```rust\nfn main() {}\nlet x = 1;\n```\n\n| A | B |\n|---|---|\n| 1 | 2 |\n\n- [x] done\n\n![logo](img/logo.png)\n\nسلام **دنیا**\n\n---\n";
        let d = markdown_doc(md, Some(Path::new(r"C:\docs")));
        let t: Vec<String> = d.paras.iter().map(Para::text).collect();
        assert_eq!(t[0], "Title");
        assert_eq!(d.paras[0].runs[0].size, 34);
        assert_eq!(t[1], "Some bold, it and code with a link and local.");
        let p = &d.paras[1];
        assert!(p.runs.iter().any(|r| r.bold && r.text == "bold") && p.runs.iter().any(|r| r.mono && r.text == "code"));
        assert!(p.runs.iter().any(|r| r.link.as_deref() == Some("https://x.y/z")));
        assert!(p.runs.iter().all(|r| r.link.as_deref() != Some("other.md")), "relative links are not followed");
        assert_eq!(&t[2..6], &["• one", "• two", "1. a", "2. b"]);
        assert_eq!((d.paras[2].indent, d.paras[4].indent), (1, 2));
        assert!(d.paras[6].runs.iter().any(|r| r.strike && r.muted));
        assert_eq!(&t[7..9], &["fn main() {}", "let x = 1;"]);
        assert!(d.paras[7].pre && d.paras[7].runs[0].mono);
        assert_eq!(&t[9..11], &["A  │  B", "1  │  2"]);
        assert!(d.paras[9].runs[0].bold && !d.paras[10].runs[0].bold);
        assert_eq!(t[11], "• ☑ done");
        assert_eq!(d.paras[12].runs[0].image.as_deref(), Some(r"C:\docs\img/logo.png"));
        assert!(d.paras[13].rtl());
        assert!(t.last().unwrap().starts_with('─'));
        let rtf = crate::to_rtf(&d, &crate::Colors { text: (0, 0, 0), muted: (9, 9, 9), link: (0, 0, 255) }, 10, &|_| None);
        assert!(rtf.contains("\\strike") && rtf.contains("\\fs34") && rtf.contains("[logo]"));
    }
}
