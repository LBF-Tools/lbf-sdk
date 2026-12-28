// SPDX-License-Identifier: MIT
//! ASCII ⇄ native digit conversion.

/// Numbering systems we render natively.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Digits {
    Latin,
    /// Extended Arabic-Indic (Persian/Urdu): ۰۱۲۳۴۵۶۷۸۹
    Persian,
    /// Arabic-Indic: ٠١٢٣٤٥٦٧٨٩
    Arabic,
}

impl Digits {
    /// Default numbering system for a BCP-47 language tag.
    pub fn for_language(tag: &str) -> Digits {
        let lang = tag.split(['-', '_']).next().unwrap_or("").to_ascii_lowercase();
        match lang.as_str() {
            "fa" | "ur" | "ps" => Digits::Persian,
            "ar" => Digits::Arabic,
            _ => Digits::Latin,
        }
    }

    fn zero(self) -> u32 {
        match self {
            Digits::Latin => '0' as u32,
            Digits::Persian => 0x06F0,
            Digits::Arabic => 0x0660,
        }
    }
}

/// Maps any supported digit to its ASCII form.
pub fn ascii_digit(c: char) -> Option<char> {
    match c {
        '0'..='9' => Some(c),
        '\u{06F0}'..='\u{06F9}' => Some(char::from(b'0' + (c as u32 - 0x06F0) as u8)),
        '\u{0660}'..='\u{0669}' => Some(char::from(b'0' + (c as u32 - 0x0660) as u8)),
        _ => None,
    }
}

/// Replaces native digits with ASCII digits (for parsing user input).
pub fn to_ascii(s: &str) -> String {
    s.chars().map(|c| ascii_digit(c).unwrap_or(c)).collect()
}

/// Renders ASCII digits in `s` with the given numbering system, and maps `.`/`,`
/// inside numbers to the Persian/Arabic decimal and thousands separators.
///
/// Digits that belong to Latin identifiers are left alone (`UTF-8`, `windows-1256`,
/// `SHA-256`, `v0.1`, `x64`), as is anything wrapped in LEFT-TO-RIGHT MARKs
/// (paths, hashes, commands — see `lbf_i18n::ltr`).
pub fn localize(s: &str, digits: Digits) -> String {
    if digits == Digits::Latin {
        return s.to_string();
    }
    let zero = digits.zero();
    let chars: Vec<char> = s.chars().collect();
    let latin = |c: char| c.is_ascii_alphabetic();
    let mut out = String::with_capacity(s.len() * 2);
    let mut in_ltr = false;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '\u{200E}' {
            in_ltr = !in_ltr;
            out.push(c);
            i += 1;
            continue;
        }
        if !in_ltr && c.is_ascii_digit() {
            // The whole number: digits plus inner separators.
            let start = i;
            let mut end = i;
            while end < chars.len()
                && (chars[end].is_ascii_digit() || (matches!(chars[end], '.' | ',') && end + 1 < chars.len() && chars[end + 1].is_ascii_digit()))
            {
                end += 1;
            }
            let before = start.checked_sub(1).map(|j| chars[j]);
            let before2 = start.checked_sub(2).map(|j| chars[j]);
            let after = chars.get(end).copied();
            let identifier = before.is_some_and(latin)
                || (before.is_some_and(|b| matches!(b, '-' | '_')) && before2.is_some_and(latin))
                || after.is_some_and(latin)
                || chars[start..end].iter().filter(|c| **c == '.').count() > 1;
            for &d in &chars[start..end] {
                if identifier {
                    out.push(d);
                } else {
                    match d {
                        '0'..='9' => out.push(char::from_u32(zero + (d as u32 - '0' as u32)).unwrap_or(d)),
                        '.' => out.push('\u{066B}'),
                        ',' => out.push('\u{066C}'),
                        _ => out.push(d),
                    }
                }
            }
            i = end;
            continue;
        }
        out.push(c);
        i += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn roundtrip() {
        assert_eq!(localize("12.5 MB", Digits::Persian), "۱۲٫۵ MB");
        assert_eq!(localize("1,024", Digits::Arabic), "١٬٠٢٤");
        assert_eq!(to_ascii("۱۲٣"), "123");
        assert_eq!(localize("v1.0", Digits::Latin), "v1.0");
        assert_eq!(Digits::for_language("fa-IR"), Digits::Persian);
        assert_eq!(Digits::for_language("en-US"), Digits::Latin);
    }

    #[test]
    fn identifiers_keep_latin_digits() {
        let p = Digits::Persian;
        assert_eq!(localize("UTF-8 · windows-1256 · SHA-256 · x64", p), "UTF-8 · windows-1256 · SHA-256 · x64");
        assert_eq!(localize("LBF Hash 0.1.0", p), "LBF Hash 0.1.0");
        assert_eq!(localize("خط 12، ستون 3 · 100%", p), "خط ۱۲، ستون ۳ · ۱۰۰%");
        assert_eq!(localize("\u{200E}C:\\dir2\\a1.txt\u{200E} 5 files", p), "\u{200E}C:\\dir2\\a1.txt\u{200E} ۵ files");
    }
}
