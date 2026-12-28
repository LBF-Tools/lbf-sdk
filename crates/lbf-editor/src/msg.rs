// SPDX-License-Identifier: MIT
//! Scintilla message and constant values used by LBF tools (from Scintilla.h 5.7.0).
#![allow(missing_docs)]

pub const SCI_GETLENGTH: u32 = 2006;
pub const SCI_GETCURRENTPOS: u32 = 2008;
pub const SCI_SETUNDOCOLLECTION: u32 = 2012;
pub const SCI_SETSAVEPOINT: u32 = 2014;
pub const SCI_SETVIEWWS: u32 = 2021;
pub const SCI_GOTOLINE: u32 = 2024;
pub const SCI_CONVERTEOLS: u32 = 2029;
pub const SCI_GETEOLMODE: u32 = 2030;
pub const SCI_SETEOLMODE: u32 = 2031;
pub const SCI_SETCODEPAGE: u32 = 2037;
pub const SCI_GETTEXTRANGEFULL: u32 = 2039;
pub const SCI_STYLECLEARALL: u32 = 2050;
pub const SCI_STYLESETFORE: u32 = 2051;
pub const SCI_STYLESETBACK: u32 = 2052;
pub const SCI_STYLESETBOLD: u32 = 2053;
pub const SCI_STYLESETITALIC: u32 = 2054;
pub const SCI_STYLESETSIZE: u32 = 2055;
pub const SCI_STYLESETFONT: u32 = 2056;
pub const SCI_SETSELBACK: u32 = 2068;
pub const SCI_SETCARETFORE: u32 = 2069;
pub const SCI_SETCARETLINEVISIBLE: u32 = 2096;
pub const SCI_SETCARETLINEBACK: u32 = 2098;
pub const SCI_GETCOLUMN: u32 = 2129;
pub const SCI_GETSELECTIONSTART: u32 = 2143;
pub const SCI_GETSELECTIONEND: u32 = 2145;
pub const SCI_GETFIRSTVISIBLELINE: u32 = 2152;
pub const SCI_GETLINECOUNT: u32 = 2154;
pub const SCI_GETMODIFY: u32 = 2159;
pub const SCI_SETSEL: u32 = 2160;
pub const SCI_GETSELTEXT: u32 = 2161;
pub const SCI_LINEFROMPOSITION: u32 = 2166;
pub const SCI_SCROLLCARET: u32 = 2169;
pub const SCI_EMPTYUNDOBUFFER: u32 = 2175;
pub const SCI_SETREADONLY: u32 = 2171;
pub const SCI_SETTEXT: u32 = 2181;
pub const SCI_GETTEXT: u32 = 2182;
pub const SCI_GETTARGETSTART: u32 = 2191;
pub const SCI_GETTARGETEND: u32 = 2193;
pub const SCI_REPLACETARGET: u32 = 2194;
pub const SCI_SEARCHINTARGET: u32 = 2197;
pub const SCI_SETSEARCHFLAGS: u32 = 2198;
pub const SCI_ENSUREVISIBLE: u32 = 2232;
pub const SCI_SETMARGINTYPEN: u32 = 2240;
pub const SCI_SETMARGINWIDTHN: u32 = 2242;
pub const SCI_SETMARGINS: u32 = 2252;
pub const SCI_SETWRAPMODE: u32 = 2268;
pub const SCI_SETLAYOUTCACHE: u32 = 2272;
pub const SCI_TEXTWIDTH: u32 = 2276;
pub const SCI_GETDOCPOINTER: u32 = 2357;
pub const SCI_SETDOCPOINTER: u32 = 2358;
pub const SCI_SETMODEVENTMASK: u32 = 2359;
pub const SCI_USEPOPUP: u32 = 2371;
pub const SCI_SETZOOM: u32 = 2373;
pub const SCI_GETZOOM: u32 = 2374;
pub const SCI_CREATEDOCUMENT: u32 = 2375;
pub const SCI_ADDREFDOCUMENT: u32 = 2376;
pub const SCI_RELEASEDOCUMENT: u32 = 2377;
pub const SCI_SETFOCUS: u32 = 2380;
pub const SCI_SETSCROLLWIDTHTRACKING: u32 = 2516;
pub const SCI_SETFIRSTVISIBLELINE: u32 = 2613;
pub const SCI_SETTECHNOLOGY: u32 = 2630;
pub const SCI_SETTARGETRANGE: u32 = 2686;
pub const SCI_SETBIDIRECTIONAL: u32 = 2709;
pub const SCI_SETELEMENTCOLOUR: u32 = 2753;
pub const SCI_COLOURISE: u32 = 4003;
pub const SCI_SETPROPERTY: u32 = 4004;
pub const SCI_SETKEYWORDS: u32 = 4005;
pub const SCI_SETILEXER: u32 = 4033;

pub const SC_EOL_CRLF: usize = 0;
pub const SC_EOL_CR: usize = 1;
pub const SC_EOL_LF: usize = 2;
pub const SC_CP_UTF8: usize = 65001;
pub const SC_MARGIN_NUMBER: isize = 1;
pub const STYLE_DEFAULT: usize = 32;
pub const STYLE_LINENUMBER: usize = 33;
pub const SC_ELEMENT_SELECTION_TEXT: usize = 10;
pub const SC_ELEMENT_SELECTION_BACK: usize = 11;
pub const SC_ELEMENT_SELECTION_INACTIVE_BACK: usize = 17;
pub const SC_ELEMENT_CARET: usize = 40;
pub const SC_ELEMENT_CARET_LINE_BACK: usize = 50;
pub const SC_ELEMENT_WHITE_SPACE: usize = 60;
pub const SCFIND_WHOLEWORD: usize = 0x2;
pub const SCFIND_MATCHCASE: usize = 0x4;
pub const SCFIND_REGEXP: usize = 0x0020_0000;
pub const SCFIND_CXX11REGEX: usize = 0x0080_0000;
pub const SC_WRAP_NONE: usize = 0;
pub const SC_WRAP_WORD: usize = 1;
pub const SC_POPUP_NEVER: usize = 0;
pub const SC_POPUP_ALL: usize = 1;
pub const SC_TECHNOLOGY_DEFAULT: usize = 0;
pub const SC_TECHNOLOGY_DIRECTWRITE: usize = 1;
pub const SC_BIDIRECTIONAL_DISABLED: usize = 0;
pub const SC_BIDIRECTIONAL_R2L: usize = 2;
pub const SC_UPDATE_SELECTION: u32 = 0x2;
pub const SCN_SAVEPOINTREACHED: u32 = 2002;
pub const SCN_SAVEPOINTLEFT: u32 = 2003;
pub const SCN_UPDATEUI: u32 = 2007;
pub const SCN_MODIFIED: u32 = 2008;
pub const SC_ALPHA_OPAQUE: u32 = 0xFF;

/// Scintilla's notification structure (`SCNotification`, Scintilla.h), for reading `updated`, `modificationType`…
#[repr(C)]
pub struct SCNotification {
    pub hdr: windows::Win32::UI::Controls::NMHDR,
    pub position: isize,
    pub ch: i32,
    pub modifiers: i32,
    pub modification_type: i32,
    pub text: *const u8,
    pub length: isize,
    pub lines_added: isize,
    pub message: i32,
    pub wparam: usize,
    pub lparam: isize,
    pub line: isize,
    pub fold_level_now: i32,
    pub fold_level_prev: i32,
    pub margin: i32,
    pub list_type: i32,
    pub x: i32,
    pub y: i32,
    pub token: i32,
    pub annotation_lines_added: isize,
    /// SC_UPDATE_* flags of SCN_UPDATEUI (1 content, 2 selection, 4 vertical scroll, 8 horizontal scroll).
    pub updated: i32,
    pub list_completion_method: i32,
    pub character_source: i32,
}
