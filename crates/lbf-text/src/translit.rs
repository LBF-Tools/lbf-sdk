// SPDX-License-Identifier: MIT
//! Simple, readable transliteration to Latin letters (for file names, URLs, search):
//! Persian/Arabic, Cyrillic and Greek. Other text passes through unchanged.

fn persian(c: char) -> Option<&'static str> {
    Some(match c {
        'ا' | 'أ' | 'إ' | 'آ' => "a",
        'ب' => "b",
        'پ' => "p",
        'ت' | 'ط' => "t",
        'ث' | 'س' | 'ص' => "s",
        'ج' => "j",
        'چ' => "ch",
        'ح' | 'ه' | 'ة' => "h",
        'خ' => "kh",
        'د' => "d",
        'ذ' | 'ز' | 'ض' | 'ظ' => "z",
        'ر' => "r",
        'ژ' => "zh",
        'ش' => "sh",
        'ع' | 'ء' => "'",
        'غ' | 'ق' => "gh",
        'ف' => "f",
        'ک' | 'ك' => "k",
        'گ' => "g",
        'ل' => "l",
        'م' => "m",
        'ن' => "n",
        'و' | 'ؤ' => "v",
        'ی' | 'ي' | 'ى' | 'ئ' => "y",
        '\u{200C}' => "-",
        '،' => ",",
        '؛' => ";",
        '؟' => "?",
        '\u{064B}'..='\u{0652}' | '\u{0670}' => "",
        '۰'..='۹' => ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"][(c as u32 - '۰' as u32) as usize],
        '٠'..='٩' => ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"][(c as u32 - '٠' as u32) as usize],
        _ => return None,
    })
}

fn cyrillic(c: char) -> Option<&'static str> {
    const LOWER: [&str; 32] = [
        "a", "b", "v", "g", "d", "e", "zh", "z", "i", "y", "k", "l", "m", "n", "o", "p", "r", "s", "t", "u", "f", "kh", "ts", "ch", "sh", "shch", "", "y", "",
        "e", "yu", "ya",
    ];
    const UPPER: [&str; 32] = [
        "A", "B", "V", "G", "D", "E", "Zh", "Z", "I", "Y", "K", "L", "M", "N", "O", "P", "R", "S", "T", "U", "F", "Kh", "Ts", "Ch", "Sh", "Shch", "", "Y", "",
        "E", "Yu", "Ya",
    ];
    match c {
        'а'..='я' => Some(LOWER[(c as u32 - 'а' as u32) as usize]),
        'А'..='Я' => Some(UPPER[(c as u32 - 'А' as u32) as usize]),
        'ё' => Some("yo"),
        'Ё' => Some("Yo"),
        'і' => Some("i"),
        'І' => Some("I"),
        'ї' => Some("yi"),
        'є' => Some("ye"),
        'ґ' => Some("g"),
        'ў' => Some("u"),
        _ => None,
    }
}

fn greek(c: char) -> Option<&'static str> {
    Some(match c.to_lowercase().next()? {
        'α' | 'ά' => "a",
        'β' => "v",
        'γ' => "g",
        'δ' => "d",
        'ε' | 'έ' => "e",
        'ζ' => "z",
        'η' | 'ή' => "i",
        'θ' => "th",
        'ι' | 'ί' | 'ϊ' | 'ΐ' => "i",
        'κ' => "k",
        'λ' => "l",
        'μ' => "m",
        'ν' => "n",
        'ξ' => "x",
        'ο' | 'ό' => "o",
        'π' => "p",
        'ρ' => "r",
        'σ' | 'ς' => "s",
        'τ' => "t",
        'υ' | 'ύ' | 'ϋ' | 'ΰ' => "y",
        'φ' => "f",
        'χ' => "ch",
        'ψ' => "ps",
        'ω' | 'ώ' => "o",
        _ => return None,
    })
}

/// Transliterates Persian/Arabic, Cyrillic and Greek letters to Latin; everything else is kept.
pub fn to_latin(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        let upper_greek = c.is_uppercase() && ('\u{0370}'..='\u{03FF}').contains(&c);
        match persian(c).or_else(|| cyrillic(c)).or_else(|| greek(c)) {
            Some(t) if upper_greek => {
                let mut cs = t.chars();
                if let Some(f) = cs.next() {
                    out.extend(f.to_uppercase());
                    out.push_str(cs.as_str());
                }
            }
            Some(t) => out.push_str(t),
            None => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::to_latin;

    #[test]
    fn scripts() {
        assert_eq!(to_latin("خانه"), "khanh");
        assert_eq!(to_latin("سفر شیراز ۱۴۰۳"), "sfr shyraz 1403");
        assert_eq!(to_latin("Москва"), "Moskva");
        assert_eq!(to_latin("Αθήνα"), "Athina");
        assert_eq!(to_latin("photo-01.jpg"), "photo-01.jpg");
    }
}
