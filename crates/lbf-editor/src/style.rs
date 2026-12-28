// SPDX-License-Identifier: MIT
//! Editor colours (light/dark) applied through Scintilla styles.

use crate::languages::{Lang, Role};
use crate::{Editor, msg::*};

const fn rgb(r: u8, g: u8, b: u8) -> u32 {
    r as u32 | (g as u32) << 8 | (b as u32) << 16
}
const fn argb(c: u32) -> isize {
    (c | 0xFF00_0000) as isize
}

pub struct Palette {
    pub bg: u32,
    pub fg: u32,
    pub margin_bg: u32,
    pub margin_fg: u32,
    pub caret: u32,
    pub caret_line: u32,
    pub selection: u32,
}

pub fn palette(dark: bool) -> Palette {
    if dark {
        Palette {
            bg: rgb(30, 30, 30),
            fg: rgb(212, 212, 212),
            margin_bg: rgb(30, 30, 30),
            margin_fg: rgb(133, 133, 133),
            caret: rgb(174, 175, 173),
            caret_line: rgb(42, 45, 46),
            selection: rgb(38, 79, 120),
        }
    } else {
        Palette {
            bg: rgb(255, 255, 255),
            fg: rgb(31, 31, 31),
            margin_bg: rgb(247, 247, 247),
            margin_fg: rgb(35, 120, 147),
            caret: rgb(0, 0, 0),
            caret_line: rgb(245, 245, 245),
            selection: rgb(173, 214, 255),
        }
    }
}

fn role_color(r: Role, dark: bool) -> u32 {
    match (r, dark) {
        (Role::Comment, false) => rgb(0, 128, 0),
        (Role::Comment, true) => rgb(106, 153, 85),
        (Role::Keyword, false) => rgb(0, 0, 255),
        (Role::Keyword, true) => rgb(86, 156, 214),
        (Role::Type, false) => rgb(38, 127, 153),
        (Role::Type, true) => rgb(78, 201, 176),
        (Role::String, false) => rgb(163, 21, 21),
        (Role::String, true) => rgb(206, 145, 120),
        (Role::Number, false) => rgb(9, 134, 88),
        (Role::Number, true) => rgb(181, 206, 168),
        (Role::Operator, false) => rgb(64, 64, 64),
        (Role::Operator, true) => rgb(212, 212, 212),
        (Role::Preproc, false) => rgb(175, 0, 219),
        (Role::Preproc, true) => rgb(197, 134, 192),
        (Role::Tag, false) => rgb(128, 0, 0),
        (Role::Tag, true) => rgb(86, 156, 214),
        (Role::Attr, false) => rgb(229, 0, 0),
        (Role::Attr, true) => rgb(156, 220, 254),
        (Role::Heading, false) => rgb(4, 81, 165),
        (Role::Heading, true) => rgb(86, 156, 214),
        (Role::Error, _) => rgb(244, 71, 71),
        (Role::Added, false) => rgb(9, 134, 88),
        (Role::Added, true) => rgb(129, 184, 139),
        (Role::Deleted, _) => rgb(205, 49, 49),
        (Role::Changed, _) => rgb(204, 135, 0),
    }
}

/// Applies the language's lexer, keywords and colours, plus the editor chrome.
pub fn apply(ed: Editor, lang: &Lang, dark: bool, font: &str, size: usize) {
    let p = palette(dark);
    ed.set_lexer(lang.lexer);
    for (i, k) in lang.keywords.iter().enumerate() {
        ed.set_keywords(i, k);
    }
    ed.send_str(SCI_STYLESETFONT, STYLE_DEFAULT, font);
    ed.send(SCI_STYLESETSIZE, STYLE_DEFAULT, size as isize);
    ed.style_fore(STYLE_DEFAULT, p.fg);
    ed.style_back(STYLE_DEFAULT, p.bg);
    ed.send(SCI_STYLECLEARALL, 0, 0);
    ed.style_fore(STYLE_LINENUMBER, p.margin_fg);
    ed.style_back(STYLE_LINENUMBER, p.margin_bg);
    for (role, styles) in lang.roles {
        for &s in *styles {
            ed.style_fore(s, role_color(*role, dark));
            if matches!(role, Role::Keyword | Role::Heading) {
                ed.style_bold(s, true);
            }
            if *role == Role::Comment {
                ed.style_italic(s, true);
            }
        }
    }
    ed.send(SCI_SETELEMENTCOLOUR, SC_ELEMENT_CARET, argb(p.caret));
    ed.send(SCI_SETELEMENTCOLOUR, SC_ELEMENT_CARET_LINE_BACK, argb(p.caret_line));
    ed.send(SCI_SETELEMENTCOLOUR, SC_ELEMENT_SELECTION_BACK, argb(p.selection));
    ed.send(SCI_SETELEMENTCOLOUR, SC_ELEMENT_SELECTION_INACTIVE_BACK, argb(p.selection));
    // Line-number margin wide enough for 5 digits.
    let w = ed.send_str(SCI_TEXTWIDTH, STYLE_LINENUMBER, "_99999");
    ed.send(SCI_SETMARGINWIDTHN, 0, w);
    ed.send(SCI_SETMARGINWIDTHN, 1, 0);
    ed.send(SCI_COLOURISE, 0, -1);
}

/// DirectWrite with bidirectional text for mostly right-to-left documents (GDI otherwise: lighter). Lines still start at
/// the left: Scintilla has no right-to-left paragraphs on Windows (ADR-009).
pub fn set_rtl(ed: Editor, rtl: bool) {
    if rtl {
        ed.send(SCI_SETTECHNOLOGY, SC_TECHNOLOGY_DIRECTWRITE, 0);
        ed.send(SCI_SETBIDIRECTIONAL, SC_BIDIRECTIONAL_R2L, 0);
    } else {
        ed.send(SCI_SETBIDIRECTIONAL, SC_BIDIRECTIONAL_DISABLED, 0);
        ed.send(SCI_SETTECHNOLOGY, SC_TECHNOLOGY_DEFAULT, 0);
    }
}
