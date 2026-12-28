// SPDX-License-Identifier: MIT
//! LBF Tools: rich documents for RichEdit. HTML (e-mail) and Markdown are read into paragraphs of styled runs and
//! written as RTF; [`view`] holds the RichEdit side (creating the control, loading RTF, keeping pictures).
//!
//! From ADR-008 (the Mail renderer spike): no browser engine. Mail HTML is reduced to what reads well —
//! paragraphs, headings, emphasis, lists, quotes, simple tables, links — and nothing can run or load: scripts and
//! styles are dropped, remote images become "[image]" placeholders, hidden pre-headers are skipped. Each paragraph
//! takes the direction of its first strong letter, so Persian reads right to left beside English.

/// One styled piece of text.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Run {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub mono: bool,
    pub muted: bool,
    /// Half-points (0 = normal).
    pub size: u32,
    pub link: Option<String>,
    /// A picture (`src`: cid:, data:, http(s): or a file path); `text` holds its alt text.
    pub image: Option<String>,
    pub strike: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Para {
    pub runs: Vec<Run>,
    /// Quote / list nesting.
    pub indent: u32,
    pub pre: bool,
}

impl Para {
    pub fn text(&self) -> String {
        self.runs
            .iter()
            .map(|r| match &r.image {
                Some(_) if !r.text.trim().is_empty() => format!("[{}]", r.text.trim()),
                Some(_) => String::new(),
                None => r.text.clone(),
            })
            .collect()
    }
    pub fn rtl(&self) -> bool {
        first_strong_rtl(&self.text()).unwrap_or(false)
    }
}

/// `Some(true)` when the first strong letter is right-to-left (Arabic, Hebrew, …).
pub fn first_strong_rtl(s: &str) -> Option<bool> {
    s.chars().find(|c| c.is_alphabetic()).map(|c| matches!(c as u32, 0x0590..=0x08FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFF))
}

pub struct Doc {
    pub paras: Vec<Para>,
    /// Remote images that were not loaded.
    pub blocked_images: usize,
}

fn entity(name: &str) -> Option<char> {
    if let Some(n) = name.strip_prefix('#') {
        let v = if let Some(h) = n.strip_prefix(['x', 'X']) { u32::from_str_radix(h, 16).ok()? } else { n.parse().ok()? };
        return char::from_u32(v).filter(|c| *c != '\0');
    }
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => '\u{a0}',
        "zwnj" => '\u{200c}',
        "zwj" => '\u{200d}',
        "lrm" => '\u{200e}',
        "rlm" => '\u{200f}',
        "copy" => '©',
        "reg" => '®',
        "trade" => '™',
        "hellip" => '…',
        "mdash" => '—',
        "ndash" => '–',
        "lsquo" => '‘',
        "rsquo" => '’',
        "ldquo" => '“',
        "rdquo" => '”',
        "laquo" => '«',
        "raquo" => '»',
        "bull" => '•',
        "middot" => '·',
        "euro" => '€',
        "pound" => '£',
        "yen" => '¥',
        "times" => '×',
        "deg" => '°',
        "rarr" => '→',
        "larr" => '←',
        "zwsp" | "ZeroWidthSpace" => '\u{200b}',
        _ => return None,
    })
}

pub fn decode_entities(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(p) = rest.find('&') {
        out.push_str(&rest[..p]);
        let after = &rest[p + 1..];
        match after.find(';').filter(|&e| e <= 12).and_then(|e| entity(&after[..e]).map(|c| (c, e))) {
            Some((c, e)) => {
                out.push(c);
                rest = &after[e + 1..];
            }
            None => {
                out.push('&');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

struct Tag {
    name: String,
    close: bool,
    attrs: Vec<(String, String)>,
}

impl Tag {
    fn attr(&self, k: &str) -> Option<&str> {
        self.attrs.iter().find(|(a, _)| a == k).map(|(_, v)| v.as_str())
    }
    /// Inline styles that hide an element (pre-headers, tracking blocks).
    fn hidden(&self) -> bool {
        let st = self.attr("style").unwrap_or("").to_ascii_lowercase().replace(' ', "");
        self.attr("hidden").is_some()
            || st.contains("display:none")
            || st.contains("visibility:hidden")
            || st.contains("max-height:0")
            || st.contains("font-size:0")
            || st.contains("opacity:0;")
            || st.ends_with("opacity:0")
    }
}

fn parse_tag(t: &str) -> Tag {
    let t = t.trim();
    let close = t.starts_with('/');
    let t = t.trim_start_matches('/').trim_end_matches('/');
    let name_end = t.find(|c: char| c.is_whitespace()).unwrap_or(t.len());
    let name = t[..name_end].to_ascii_lowercase();
    let mut attrs = Vec::new();
    let b = &t.as_bytes()[name_end..];
    let mut i = 0;
    while i < b.len() {
        while i < b.len() && (b[i] as char).is_whitespace() {
            i += 1;
        }
        let ks = i;
        while i < b.len() && !(b[i] as char).is_whitespace() && b[i] != b'=' {
            i += 1;
        }
        let key = String::from_utf8_lossy(&b[ks..i]).to_ascii_lowercase();
        while i < b.len() && (b[i] as char).is_whitespace() {
            i += 1;
        }
        let mut val = String::new();
        if i < b.len() && b[i] == b'=' {
            i += 1;
            while i < b.len() && (b[i] as char).is_whitespace() {
                i += 1;
            }
            if i < b.len() && (b[i] == b'"' || b[i] == b'\'') {
                let q = b[i];
                i += 1;
                let vs = i;
                while i < b.len() && b[i] != q {
                    i += 1;
                }
                val = String::from_utf8_lossy(&b[vs..i]).into_owned();
                i += 1;
            } else {
                let vs = i;
                while i < b.len() && !(b[i] as char).is_whitespace() {
                    i += 1;
                }
                val = String::from_utf8_lossy(&b[vs..i]).into_owned();
            }
        }
        if !key.is_empty() {
            attrs.push((key, decode_entities(&val)));
        }
    }
    Tag { name, close, attrs }
}

#[derive(Clone, Default)]
struct Style {
    bold: u32,
    italic: u32,
    underline: u32,
    mono: u32,
    size: u32,
    link: Option<String>,
}

struct Builder {
    paras: Vec<Para>,
    cur: Para,
    st: Style,
    indent: u32,
    pre: u32,
    lists: Vec<Option<u32>>,
    blocked: usize,
    space_pending: bool,
}

impl Builder {
    fn push_text(&mut self, t: &str, muted: bool) {
        let mut s = String::new();
        if self.pre > 0 {
            s.push_str(t);
        } else {
            for c in t.chars() {
                if c.is_whitespace() && c != '\u{a0}' {
                    self.space_pending = true;
                } else {
                    if self.space_pending {
                        // A gap next to a link stays outside it (never underlined).
                        let last_is_link = self.cur.runs.last().is_some_and(|r| r.link.is_some());
                        if !s.is_empty() || (self.st.link.is_none() && last_is_link) {
                            s.push(' ');
                        } else if let Some(last) = self.cur.runs.last_mut() {
                            last.text.push(' ');
                        }
                    }
                    self.space_pending = false;
                    s.push(c);
                }
            }
        }
        if s.is_empty() {
            return;
        }
        let st = &self.st;
        let run = Run {
            text: s,
            bold: st.bold > 0,
            italic: st.italic > 0,
            underline: st.underline > 0 || st.link.is_some(),
            mono: st.mono > 0,
            muted,
            size: st.size,
            link: st.link.clone(),
            image: None,
            strike: false,
        };
        match self.cur.runs.last_mut() {
            Some(last) if Run { text: String::new(), ..last.clone() } == Run { text: String::new(), ..run.clone() } => last.text.push_str(&run.text),
            _ => self.cur.runs.push(run),
        }
    }

    fn push_image(&mut self, src: String, alt: String) {
        if self.space_pending && !self.cur.runs.is_empty() {
            self.push_raw(" ", false);
        }
        self.space_pending = false;
        self.cur.runs.push(Run { text: alt, muted: true, link: self.st.link.clone(), image: Some(src), ..Default::default() });
    }

    /// Text exactly as given (list markers, rules): no whitespace collapsing.
    fn push_raw(&mut self, t: &str, muted: bool) {
        let pre = self.pre;
        self.pre = 1;
        self.push_text(t, muted);
        self.pre = pre;
        self.space_pending = false;
    }

    /// Ends the current paragraph (if it has text).
    fn block(&mut self) {
        if self.pre > 0 && self.cur.runs.iter().any(|r| r.text.contains('\n')) {
            // A <pre> block: one paragraph per line.
            let runs = std::mem::take(&mut self.cur.runs);
            let mut p = Para { indent: self.indent, pre: true, ..Default::default() };
            for r in runs {
                let mut parts = r.text.split('\n').peekable();
                while let Some(part) = parts.next() {
                    if !part.is_empty() {
                        p.runs.push(Run { text: part.trim_end_matches('\r').to_string(), ..r.clone() });
                    }
                    if parts.peek().is_some() {
                        self.paras.push(std::mem::replace(&mut p, Para { indent: self.indent, pre: true, ..Default::default() }));
                    }
                }
            }
            if !p.runs.is_empty() {
                self.paras.push(p);
            }
        } else if self.cur.runs.iter().any(|r| r.image.is_some() || !r.text.trim().is_empty()) {
            let mut p = std::mem::take(&mut self.cur);
            p.indent = self.indent;
            p.pre = self.pre > 0;
            self.paras.push(p);
        }
        self.cur = Para::default();
        self.space_pending = false;
    }

    fn blank(&mut self) {
        self.block();
        if self.paras.last().is_some_and(|p| !p.runs.is_empty()) {
            self.paras.push(Para::default());
        }
    }
}

/// HTML mail → paragraphs (nothing is loaded or executed).
pub fn html_doc(html: &str) -> Doc {
    let mut b = Builder { paras: vec![], cur: Para::default(), st: Style::default(), indent: 0, pre: 0, lists: vec![], blocked: 0, space_pending: false };
    let mut skip_until: Option<String> = None;
    let mut hidden_depth: Vec<String> = Vec::new();
    let mut i = 0;
    let bytes = html.as_bytes();
    while i < html.len() {
        if bytes[i] == b'<' {
            if html[i..].starts_with("<!--") {
                i = html[i..].find("-->").map(|e| i + e + 3).unwrap_or(html.len());
                continue;
            }
            let Some(end) = html[i..].find('>').map(|e| i + e) else { break };
            let tag = parse_tag(&html[i + 1..end]);
            i = end + 1;
            if let Some(stop) = &skip_until {
                if tag.close && &tag.name == stop {
                    skip_until = None;
                }
                continue;
            }
            if !hidden_depth.is_empty() {
                if tag.close && hidden_depth.last() == Some(&tag.name) {
                    hidden_depth.pop();
                } else if !tag.close && tag.name == *hidden_depth.last().unwrap_or(&String::new()) {
                    hidden_depth.push(tag.name.clone());
                }
                continue;
            }
            let n = tag.name.as_str();
            if !tag.close && matches!(n, "script" | "style" | "head" | "title" | "noscript" | "template" | "svg" | "object" | "iframe" | "xml") {
                skip_until = Some(n.to_string());
                continue;
            }
            if !tag.close && tag.hidden() && !matches!(n, "br" | "img" | "hr" | "meta" | "link" | "input") {
                hidden_depth.push(n.to_string());
                continue;
            }
            match (n, tag.close) {
                ("br", _) => {
                    b.block();
                }
                ("p" | "div" | "tr" | "section" | "article" | "header" | "footer" | "center" | "table" | "dl" | "dt" | "dd" | "address", _) => b.block(),
                ("h1" | "h2" | "h3" | "h4" | "h5" | "h6", false) => {
                    b.blank();
                    b.st.bold += 1;
                    b.st.size = match n {
                        "h1" => 34,
                        "h2" => 30,
                        "h3" => 26,
                        _ => 22,
                    };
                }
                ("h1" | "h2" | "h3" | "h4" | "h5" | "h6", true) => {
                    b.block();
                    b.st.bold = b.st.bold.saturating_sub(1);
                    b.st.size = 0;
                }
                ("td" | "th", false) => {
                    if n == "th" {
                        b.st.bold += 1;
                    }
                    if b.cur.runs.iter().any(|r| !r.text.trim().is_empty()) {
                        b.push_raw("   ", false);
                    }
                }
                ("b" | "strong", false) => b.st.bold += 1,
                ("b" | "strong" | "th", true) => b.st.bold = b.st.bold.saturating_sub(1),
                ("i" | "em" | "cite", false) => b.st.italic += 1,
                ("i" | "em" | "cite", true) => b.st.italic = b.st.italic.saturating_sub(1),
                ("u" | "ins", false) => b.st.underline += 1,
                ("u" | "ins", true) => b.st.underline = b.st.underline.saturating_sub(1),
                ("code" | "tt" | "kbd" | "samp", false) => b.st.mono += 1,
                ("code" | "tt" | "kbd" | "samp", true) => b.st.mono = b.st.mono.saturating_sub(1),
                ("pre", false) => {
                    b.block();
                    b.pre += 1;
                    b.st.mono += 1;
                }
                ("pre", true) => {
                    b.block();
                    b.pre = b.pre.saturating_sub(1);
                    b.st.mono = b.st.mono.saturating_sub(1);
                }
                ("blockquote", false) => {
                    b.block();
                    b.indent += 1;
                }
                ("blockquote", true) => {
                    b.block();
                    b.indent = b.indent.saturating_sub(1);
                }
                ("ul", false) => {
                    b.block();
                    b.lists.push(None);
                    b.indent += 1;
                }
                ("ol", false) => {
                    b.block();
                    b.lists.push(Some(tag.attr("start").and_then(|s| s.parse().ok()).unwrap_or(1)));
                    b.indent += 1;
                }
                ("ul" | "ol", true) => {
                    b.block();
                    b.lists.pop();
                    b.indent = b.indent.saturating_sub(1);
                }
                ("li", false) => {
                    b.block();
                    let marker = match b.lists.last_mut() {
                        Some(Some(n)) => {
                            *n += 1;
                            format!("{}. ", *n - 1)
                        }
                        _ => "• ".to_string(),
                    };
                    b.push_raw(&marker, false);
                }
                ("li", true) => b.block(),
                ("hr", _) => {
                    b.block();
                    b.push_text("────────────", true);
                    b.block();
                }
                ("a", false) => {
                    let href = tag.attr("href").unwrap_or("").trim().to_string();
                    let ok = ["http://", "https://", "mailto:"].iter().any(|p| href.to_ascii_lowercase().starts_with(p));
                    b.st.link = ok.then_some(href);
                }
                ("a", true) => b.st.link = None,
                ("img", _) => {
                    let alt = tag.attr("alt").unwrap_or("").trim().to_string();
                    let w = tag.attr("width").and_then(|w| w.trim_end_matches("px").parse::<u32>().ok());
                    let src = tag.attr("src").unwrap_or("").trim().to_string();
                    let low = src.to_ascii_lowercase();
                    let embedded = low.starts_with("cid:") || low.starts_with("data:image/");
                    let remote = low.starts_with("https://") || low.starts_with("http://");
                    // Tracking pixels and spacers say nothing.
                    if w.is_none_or(|w| w > 2) {
                        if remote {
                            b.blocked += 1;
                        }
                        if embedded || remote {
                            b.push_image(src, alt);
                        } else if !alt.is_empty() {
                            b.push_text(&format!("[{alt}]"), true);
                        }
                    }
                }
                _ => {}
            }
        } else {
            let next = html[i..].find('<').map(|e| i + e).unwrap_or(html.len());
            if skip_until.is_none() && hidden_depth.is_empty() {
                let t = decode_entities(&html[i..next]);
                b.push_text(&t, false);
            }
            i = next;
        }
    }
    b.block();
    // No runs of blank paragraphs, none at the edges.
    let mut paras: Vec<Para> = Vec::new();
    for p in b.paras {
        if p.runs.is_empty() && paras.last().is_none_or(|l| l.runs.is_empty()) {
            continue;
        }
        paras.push(p);
    }
    while paras.last().is_some_and(|p| p.runs.is_empty()) {
        paras.pop();
    }
    Doc { paras, blocked_images: b.blocked }
}

/// Plain-text mail → paragraphs: quoted lines (">") muted and indented, links detected by the control.
pub fn text_doc(text: &str) -> Doc {
    let paras = text
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| {
            let depth = l.chars().take_while(|c| *c == '>' || *c == ' ').filter(|c| *c == '>').count() as u32;
            let body = if depth > 0 { l.trim_start_matches(['>', ' ']) } else { l };
            Para {
                runs: if body.is_empty() { vec![] } else { vec![Run { text: body.to_string(), muted: depth > 0, ..Default::default() }] },
                indent: depth,
                pre: false,
            }
        })
        .collect();
    Doc { paras, blocked_images: 0 }
}

fn rtf_escape(s: &str, out: &mut String) {
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '{' => out.push_str("\\{"),
            '}' => out.push_str("\\}"),
            '\t' => out.push_str("\\tab "),
            '\n' => out.push_str("\\line "),
            '\u{a0}' => out.push_str("\\~"),
            c if (c as u32) < 0x80 => out.push(c),
            c => {
                let mut b = [0u16; 2];
                for u in c.encode_utf16(&mut b) {
                    out.push_str(&format!("\\u{}?", *u as i16));
                }
            }
        }
    }
}

/// Colours as (r, g, b): text, muted, link.
pub struct Colors {
    pub text: (u8, u8, u8),
    pub muted: (u8, u8, u8),
    pub link: (u8, u8, u8),
}

/// A picture as an RTF `\\pict` group (PNG), shown at most `max_w` pixels wide (at 96 DPI).
pub fn pict(png: &[u8], w: u32, h: u32, max_w: u32) -> String {
    let scale = if w > max_w { max_w as f64 / w as f64 } else { 1.0 };
    // Goal sizes in twips (15 per pixel at 96 DPI).
    let (gw, gh) = ((w as f64 * scale * 15.0) as u32, (h as f64 * scale * 15.0) as u32);
    let mut s = String::with_capacity(png.len() * 2 + 100);
    // \picw/\pich are in HIMETRIC (0.01 mm) for blips; the goal sizes decide how big it is shown.
    let (hw, hh) = (w * 2540 / 96, h * 2540 / 96);
    s.push_str(&format!("{{\\pict\\pngblip\\picw{hw}\\pich{hh}\\picwgoal{gw}\\pichgoal{gh} "));
    for (i, b) in png.iter().enumerate() {
        if i % 64 == 0 {
            s.push('\n');
        }
        s.push_str(&format!("{b:02x}"));
    }
    s.push('}');
    s
}

/// Every picture source in the document (to fetch or decode before rendering).
pub fn image_sources(doc: &Doc) -> Vec<String> {
    let mut v: Vec<String> = doc.paras.iter().flat_map(|p| p.runs.iter().filter_map(|r| r.image.clone())).collect();
    v.dedup();
    v
}

/// The document as RTF for RichEdit (EM_STREAMIN). `font_pt` is the base size; `pics` turns a picture source into a
/// `\\pict` group (None: the alt text is shown instead).
pub fn to_rtf(doc: &Doc, c: &Colors, font_pt: u32, pics: &dyn Fn(&str) -> Option<String>) -> String {
    let col = |x: (u8, u8, u8)| format!("\\red{}\\green{}\\blue{};", x.0, x.1, x.2);
    let mut o = format!(
        "{{\\rtf1\\ansi\\ansicpg1252\\deff0{{\\fonttbl{{\\f0\\fswiss Segoe UI;}}{{\\f1\\fmodern Consolas;}}}}{{\\colortbl;{}{}{}}}\\viewkind4\\uc1\\fs{}\\cf1 ",
        col(c.text),
        col(c.muted),
        col(c.link),
        font_pt * 2
    );
    for p in &doc.paras {
        let rtl = p.rtl();
        o.push_str(if rtl { "\\pard\\rtlpar\\qr" } else { "\\pard\\ltrpar\\ql" });
        o.push_str(&format!("\\sa{}\\li{}\\ri{} ", if p.pre { 0 } else { 120 }, if rtl { 0 } else { p.indent * 400 }, if rtl { p.indent * 400 } else { 0 }));
        for r in &p.runs {
            let mut fmt = String::from("{");
            fmt.push_str(if r.mono { "\\f1" } else { "\\f0" });
            fmt.push_str(&format!("\\fs{}", if r.size > 0 { r.size } else { font_pt * 2 }));
            if r.bold {
                fmt.push_str("\\b");
            }
            if r.italic {
                fmt.push_str("\\i");
            }
            if r.muted {
                fmt.push_str("\\cf2");
            }
            if r.strike {
                fmt.push_str("\\strike");
            }
            fmt.push(' ');
            if let Some(src) = &r.image {
                match pics(src) {
                    Some(p) => {
                        if let Some(url) = &r.link {
                            o.push_str("{\\field{\\*\\fldinst{HYPERLINK \"");
                            rtf_escape(&url.replace('"', "%22"), &mut o);
                            o.push_str("\"}}{\\fldrslt{");
                            o.push_str(&p);
                            o.push_str("}}}");
                        } else {
                            o.push_str(&p);
                        }
                    }
                    None if !r.text.trim().is_empty() => {
                        o.push_str(&fmt);
                        o.push_str("\\cf2 [");
                        rtf_escape(r.text.trim(), &mut o);
                        o.push_str("]}");
                    }
                    None => {}
                }
                continue;
            }
            match &r.link {
                Some(url) => {
                    o.push_str("{\\field{\\*\\fldinst{HYPERLINK \"");
                    rtf_escape(&url.replace('"', "%22"), &mut o);
                    o.push_str("\"}}{\\fldrslt");
                    o.push_str(&fmt);
                    o.push_str("\\cf3\\ul ");
                    rtf_escape(&r.text, &mut o);
                    o.push_str("}}}");
                }
                None => {
                    o.push_str(&fmt);
                    if r.underline {
                        o.push_str("\\ul ");
                    }
                    rtf_escape(&r.text, &mut o);
                    o.push('}');
                }
            }
        }
        o.push_str("\\par\n");
    }
    o.push('}');
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(d: &Doc) -> Vec<String> {
        d.paras.iter().map(Para::text).collect()
    }

    #[test]
    fn newsletter_html_becomes_safe_paragraphs() {
        let html = r#"<!DOCTYPE html><html><head><title>x</title><style>p{color:red}</style><script>alert(1)</script></head>
<body><div style="display:none;max-height:0">Preheader you should not see</div>
<table><tr><td><img src="https://track.example/p.gif" width="1" height="1"><h1>Big&nbsp;Sale</h1></td></tr>
<tr><td><p>Hello <b>Sara</b>, see <a href="https://shop.example/deal?id=7">today&rsquo;s deal</a>.</p>
<img src="https://cdn.example/hero.jpg" alt="Hero picture"><ul><li>One</li><li>Two &amp; three</li></ul>
<ol start="3"><li>c</li><li>d</li></ol><blockquote>quoted</blockquote><a href="javascript:evil()">click</a>
<p dir="rtl">سلام <i>دوست</i> عزیز</p><pre>line 1
  line 2</pre></td></tr></table><!-- comment --></body></html>"#;
        let d = html_doc(html);
        assert_eq!(
            texts(&d),
            vec![
                "Big\u{a0}Sale",
                "Hello Sara, see today’s deal.",
                "[Hero picture]",
                "• One",
                "• Two & three",
                "3. c",
                "4. d",
                "quoted",
                "click",
                "سلام دوست عزیز",
                "line 1",
                "  line 2"
            ]
        );
        assert_eq!(d.blocked_images, 1); // the 1-px tracker is not counted
        let link = d.paras[1].runs.iter().find(|r| r.link.is_some()).unwrap();
        assert_eq!((link.text.as_str(), link.link.as_deref()), ("today’s deal", Some("https://shop.example/deal?id=7")));
        let t = html_doc("<table><tr><td>Lamp</td><td>1</td><td>€ 39</td></tr></table>");
        assert_eq!(t.paras[0].text(), "Lamp   1   € 39");
        let html2 = html_doc("<p>see <a href=\"https://x.example/\">our blog</a> or reply</p>");
        assert_eq!(
            html2.paras[0].runs.iter().map(|r| (r.text.as_str(), r.link.is_some())).collect::<Vec<_>>(),
            vec![("see ", false), ("our blog", true), (" or reply", false)]
        );
        // javascript: links are plain text.
        assert!(d.paras[8].runs.iter().all(|r| r.link.is_none()));
        assert!(d.paras[9].rtl() && !d.paras[1].rtl());
        assert_eq!(d.paras[7].indent, 1);
        let rtf = to_rtf(&d, &Colors { text: (0, 0, 0), muted: (100, 100, 100), link: (0, 90, 200) }, 10, &|_| None);
        assert!(rtf.contains("HYPERLINK \"https://shop.example/deal?id=7\""));
        assert!(rtf.contains("\\rtlpar\\qr"));
        assert!(!rtf.contains("alert") && !rtf.contains("Preheader"));
        assert!(rtf.contains("\\u1587?")); // س
    }

    #[test]
    fn plain_text_quotes() {
        let d = text_doc("Hi\n\n> earlier\n>> older\nbye");
        assert_eq!(d.paras[1].indent, 1);
        assert_eq!(d.paras[2].indent, 2);
        assert!(d.paras[2].runs[0].muted && d.paras.len() == 4);
        assert_eq!(decode_entities("a &amp; b &#1587; &#x633; &bogus; &"), "a & b س س &bogus; &");
    }
}

pub mod markdown;
pub mod view;

pub use markdown::markdown_doc;

/// Picture bytes (any format WIC reads) as an RTF `\pict`: laid over `bg` (r, g, b), at most `max_w` 96-DPI pixels wide.
/// None for what is not a picture or is a tracking pixel. Call on a thread with COM.
pub fn picture_rtf(bytes: &[u8], bg: (u8, u8, u8), max_w: u32) -> Option<String> {
    let img = lbf_imaging::decode_bytes(bytes, 1600).ok()?;
    if img.width < 3 && img.height < 3 {
        return None;
    }
    let mut px = img.pixels;
    for p in px.as_chunks_mut::<4>().0 {
        let inv = 255 - p[3] as u32;
        p[0] = (p[0] as u32 + bg.2 as u32 * inv / 255).min(255) as u8;
        p[1] = (p[1] as u32 + bg.1 as u32 * inv / 255).min(255) as u8;
        p[2] = (p[2] as u32 + bg.0 as u32 * inv / 255).min(255) as u8;
        p[3] = 255;
    }
    let png = lbf_imaging::encode_png(img.width, img.height, &px).ok()?;
    Some(pict(&png, img.width, img.height, max_w))
}
