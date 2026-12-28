// SPDX-License-Identifier: MIT
//! Text utilities shared by every search box and list in LBF Tools.
//!
//! * [`fold`] — search normalization: case, diacritics, compatibility/width
//!   forms, Arabic/Persian letter variants, tatweel, ZWNJ/ZWJ, native digits.
//! * [`natural_cmp`] — Explorer-like "file2 < file10" ordering.
//! * [`digits`] — converting between ASCII and native (Persian, Arabic-Indic) digits.

pub mod digits;
pub mod encoding;
pub mod translit;

use std::cmp::Ordering;
use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

/// Normalises text for matching. Apply to both the haystack and the needle.
///
/// ```
/// assert_eq!(lbf_text::fold("Café"), "cafe");
/// assert_eq!(lbf_text::fold("كتاب"), lbf_text::fold("کتاب")); // Arabic kaf vs Persian keheh
/// assert_eq!(lbf_text::fold("ＡＢＣ"), "abc"); // full-width
/// ```
pub fn fold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.nfkd() {
        if is_combining_mark(c) {
            continue;
        }
        match c {
            // Invisible joiners and Arabic tatweel carry no meaning for search.
            '\u{200C}' | '\u{200D}' | '\u{0640}' | '\u{200E}' | '\u{200F}' | '\u{FEFF}' => {}
            // Arabic yeh / alef maksura → Persian yeh; Arabic kaf → Persian keheh.
            '\u{064A}' | '\u{0649}' => out.push('\u{06CC}'),
            '\u{0643}' => out.push('\u{06A9}'),
            // Teh marbuta → heh; heh goal → heh.
            '\u{0629}' | '\u{06C1}' => out.push('\u{0647}'),
            // Native digits → ASCII.
            '\u{06F0}'..='\u{06F9}' => out.push(char::from(b'0' + (c as u32 - 0x06F0) as u8)),
            '\u{0660}'..='\u{0669}' => out.push(char::from(b'0' + (c as u32 - 0x0660) as u8)),
            _ => out.extend(c.to_lowercase()),
        }
    }
    out
}

/// True when every whitespace-separated term of `query` occurs in `text` (both folded).
pub fn matches_all_terms(text_folded: &str, query: &str) -> bool {
    fold(query).split_whitespace().all(|t| text_folded.contains(t))
}

/// Natural ordering: digit runs compare numerically, the rest case-insensitively.
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let (mut ai, mut bi) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (ai.peek().copied(), bi.peek().copied()) {
            (None, None) => return a.cmp(b),
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) => {
                let dx = digits::ascii_digit(x);
                let dy = digits::ascii_digit(y);
                if dx.is_some() && dy.is_some() {
                    let na = take_number(&mut ai);
                    let nb = take_number(&mut bi);
                    let o = cmp_numbers(&na, &nb);
                    if o != Ordering::Equal {
                        return o;
                    }
                } else {
                    let lx: String = x.to_lowercase().collect();
                    let ly: String = y.to_lowercase().collect();
                    let o = lx.cmp(&ly);
                    if o != Ordering::Equal {
                        return o;
                    }
                    ai.next();
                    bi.next();
                }
            }
        }
    }
}

fn take_number(it: &mut std::iter::Peekable<std::str::Chars<'_>>) -> String {
    let mut s = String::new();
    while let Some(&c) = it.peek() {
        match digits::ascii_digit(c) {
            Some(d) => {
                s.push(d);
                it.next();
            }
            None => break,
        }
    }
    s
}

fn cmp_numbers(a: &str, b: &str) -> Ordering {
    let ta = a.trim_start_matches('0');
    let tb = b.trim_start_matches('0');
    ta.len().cmp(&tb.len()).then_with(|| ta.cmp(tb)).then_with(|| b.len().cmp(&a.len()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folding() {
        assert_eq!(fold("Ünïcödé"), "unicode");
        assert_eq!(fold("مي‌خواهم"), fold("میخواهم")); // ZWNJ + Arabic yeh
        assert_eq!(fold("آب"), fold("اب")); // alef madda
        assert_eq!(fold("فـــارسی"), fold("فارسی")); // tatweel
        assert_eq!(fold("۱۴۰۳"), "1403");
        assert_eq!(fold("Straße"), "straße");
        assert_eq!(fold("ﬁle"), "file"); // ligature
    }

    #[test]
    fn terms() {
        let t = fold("Annual Report — گزارش سالانه ۱۴۰۳.pdf");
        assert!(matches_all_terms(&t, "report 1403"));
        assert!(matches_all_terms(&t, "گزارش"));
        assert!(!matches_all_terms(&t, "budget"));
    }

    #[test]
    fn natural() {
        let mut v = vec!["file10.txt", "File2.txt", "file1.txt", "file01.txt", "a", "file۳.txt"];
        v.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(v, vec!["a", "file01.txt", "file1.txt", "File2.txt", "file۳.txt", "file10.txt"]);
    }
}
