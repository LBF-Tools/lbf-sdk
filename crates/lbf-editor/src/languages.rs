// SPDX-License-Identifier: MIT
//! File type → Lexilla lexer, keyword lists and style roles.

use std::path::Path;

/// Semantic colour roles shared by all lexers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Comment,
    Keyword,
    Type,
    String,
    Number,
    Operator,
    Preproc,
    Tag,
    Attr,
    Heading,
    Error,
    Added,
    Deleted,
    Changed,
}

pub struct Lang {
    pub name: &'static str,
    /// Lexilla lexer name; `None` = plain text.
    pub lexer: Option<&'static str>,
    pub keywords: &'static [&'static str],
    pub roles: &'static [(Role, &'static [usize])],
}

use Role::*;

const CPP_ROLES: &[(Role, &[usize])] = &[
    (Comment, &[1, 2, 3, 15, 23, 24]),
    (Keyword, &[5]),
    (Type, &[16, 19]),
    (String, &[6, 7, 13, 14, 20, 21, 22, 27]),
    (Number, &[4]),
    (Operator, &[10]),
    (Preproc, &[9]),
    (Error, &[12]),
];

const KW_C: &str = "alignas alignof asm auto bool break case catch char char8_t char16_t char32_t class co_await co_return co_yield concept const consteval constexpr constinit const_cast continue decltype default delete do double dynamic_cast else enum explicit export extern false float for friend goto if inline int long mutable namespace new noexcept nullptr operator private protected public register reinterpret_cast requires return short signed sizeof static static_assert static_cast struct switch template this thread_local throw true try typedef typeid typename union unsigned using virtual void volatile wchar_t while";
const KW_CS: &str = "abstract as base bool break byte case catch char checked class const continue decimal default delegate do double else enum event explicit extern false finally fixed float for foreach goto if implicit in int interface internal is lock long namespace new null object operator out override params private protected public readonly record ref return sbyte sealed short sizeof stackalloc static string struct switch this throw true try typeof uint ulong unchecked unsafe ushort using var virtual void volatile while async await get set init value yield";
const KW_JAVA: &str = "abstract assert boolean break byte case catch char class const continue default do double else enum extends final finally float for goto if implements import instanceof int interface long native new package private protected public record return short static strictfp super switch synchronized this throw throws transient try var void volatile while true false null";
const KW_JS: &str = "async await break case catch class const continue debugger default delete do else enum export extends false finally for from function get if implements import in instanceof interface let new null of package private protected public return set static super switch this throw true try type typeof undefined var void while with yield as any boolean number string symbol never unknown readonly declare namespace keyof abstract";
const KW_GO: &str = "break case chan const continue default defer else fallthrough for func go goto if import interface map package range return select struct switch type var true false nil iota";
const KW_GO_TYPES: &str =
    "bool byte complex64 complex128 error float32 float64 int int8 int16 int32 int64 rune string uint uint8 uint16 uint32 uint64 uintptr any";

pub static PLAIN: Lang = Lang { name: "Text", lexer: None, keywords: &[], roles: &[] };
static C: Lang = Lang { name: "C/C++", lexer: Some("cpp"), keywords: &[KW_C], roles: CPP_ROLES };
static CS: Lang = Lang { name: "C#", lexer: Some("cpp"), keywords: &[KW_CS], roles: CPP_ROLES };
static JAVA: Lang = Lang { name: "Java", lexer: Some("cpp"), keywords: &[KW_JAVA], roles: CPP_ROLES };
static JS: Lang = Lang { name: "JavaScript", lexer: Some("cpp"), keywords: &[KW_JS], roles: CPP_ROLES };
static TS: Lang = Lang { name: "TypeScript", lexer: Some("cpp"), keywords: &[KW_JS], roles: CPP_ROLES };
static GO: Lang = Lang { name: "Go", lexer: Some("cpp"), keywords: &[KW_GO, KW_GO_TYPES], roles: CPP_ROLES };
static RUST: Lang = Lang {
    name: "Rust",
    lexer: Some("rust"),
    keywords: &[
        "as async await break const continue crate dyn else enum extern false fn for if impl in let loop match mod move mut pub ref return self Self static struct super trait true type unsafe use where while yield",
        "bool char f32 f64 i8 i16 i32 i64 i128 isize str u8 u16 u32 u64 u128 usize String Vec Option Result Box Some None Ok Err",
    ],
    roles: &[
        (Comment, &[1, 2, 3, 4]),
        (Number, &[5]),
        (Keyword, &[6]),
        (Type, &[7, 8, 9, 10, 11, 12, 18]),
        (String, &[13, 14, 15, 21, 22, 23, 24, 25]),
        (Operator, &[16]),
        (Preproc, &[19]),
        (Error, &[20]),
    ],
};
static PYTHON: Lang = Lang {
    name: "Python",
    lexer: Some("python"),
    keywords: &[
        "False None True and as assert async await break class continue def del elif else except finally for from global if import in is lambda nonlocal not or pass raise return try while with yield match case",
        "self print len range str int float list dict set tuple open isinstance super object bytes",
    ],
    roles: &[
        (Comment, &[1, 12]),
        (Number, &[2]),
        (String, &[3, 4, 6, 7, 16, 17, 18, 19]),
        (Keyword, &[5]),
        (Type, &[8, 9, 14]),
        (Operator, &[10]),
        (Preproc, &[15]),
        (Error, &[13]),
    ],
};
static JSON: Lang = Lang {
    name: "JSON",
    lexer: Some("json"),
    keywords: &["true false null"],
    roles: &[(Number, &[1]), (String, &[2, 5, 9, 10]), (Error, &[3, 13]), (Attr, &[4]), (Comment, &[6, 7]), (Operator, &[8]), (Keyword, &[11, 12])],
};
const HTML_ROLES: &[(Role, &[usize])] = &[
    (Tag, &[1, 2, 11, 12, 13]),
    (Attr, &[3, 4]),
    (Number, &[5]),
    (String, &[6, 7, 19]),
    (Comment, &[9, 20, 29, 30]),
    (Keyword, &[10]),
    (Preproc, &[17, 18]),
    (Error, &[26]),
];
static HTML: Lang = Lang {
    name: "HTML",
    lexer: Some("hypertext"),
    keywords: &[
        "html head body div span a p img script style link meta title ul ol li table tr td th thead tbody tfoot form input button select option textarea label h1 h2 h3 h4 h5 h6 header footer nav section article main aside br hr pre code em strong i b u small sub sup svg path template slot iframe video audio source canvas details summary dialog figure figcaption picture blockquote",
    ],
    roles: HTML_ROLES,
};
static XML: Lang = Lang { name: "XML", lexer: Some("xml"), keywords: &[], roles: HTML_ROLES };
static MARKDOWN: Lang = Lang {
    name: "Markdown",
    lexer: Some("markdown"),
    keywords: &[],
    roles: &[
        (Heading, &[6, 7, 8, 9, 10, 11]),
        (Keyword, &[2, 3]),
        (Type, &[4, 5]),
        (Preproc, &[13, 14, 15]),
        (String, &[19, 20, 21]),
        (Attr, &[18]),
        (Comment, &[16, 17]),
        (Number, &[22, 23, 24]),
    ],
};
static CSS: Lang = Lang {
    name: "CSS",
    lexer: Some("css"),
    keywords: &[
        "color background background-color border border-radius margin padding width height min-width max-width min-height max-height display position top left right bottom font font-size font-family font-weight line-height text-align text-decoration flex flex-direction grid grid-template-columns gap align-items justify-content overflow opacity z-index transform transition animation cursor box-shadow outline content visibility",
        "hover active focus visited first-child last-child nth-child before after root not checked disabled focus-within focus-visible",
    ],
    roles: &[
        (Tag, &[1]),
        (Type, &[2, 3, 10, 18, 20, 21]),
        (Operator, &[5]),
        (Attr, &[6, 15, 16, 17, 19]),
        (Error, &[4, 7]),
        (String, &[8, 13, 14]),
        (Comment, &[9]),
        (Keyword, &[11, 12, 22]),
        (Preproc, &[23]),
    ],
};
static BATCH: Lang = Lang {
    name: "Batch",
    lexer: Some("batch"),
    keywords: &[
        "rem set if else exist errorlevel for in do break call copy chcp cd chdir choice cls date del erase dir echo exit goto mkdir md move path pause prompt rename ren rmdir rd shift time type ver verify vol nul not defined setlocal endlocal enabledelayedexpansion enableextensions pushd popd start title",
    ],
    roles: &[(Comment, &[1]), (Keyword, &[2]), (Preproc, &[3, 8]), (Type, &[5]), (Attr, &[6]), (Operator, &[7])],
};
static POWERSHELL: Lang = Lang {
    name: "PowerShell",
    lexer: Some("powershell"),
    keywords: &[
        "begin break catch class continue data define do dynamicparam else elseif end enum exit filter finally for foreach from function if in param process return switch throw trap try until using var while workflow",
        "write-host write-output write-error get-childitem set-location get-location get-content set-content add-content get-item remove-item new-item copy-item move-item test-path select-object where-object foreach-object sort-object measure-object invoke-webrequest invoke-restmethod start-process get-process stop-process get-service import-module export-modulemember out-file out-null convertto-json convertfrom-json",
    ],
    roles: &[(Comment, &[1, 13, 16]), (String, &[2, 3, 14, 15]), (Number, &[4]), (Attr, &[5]), (Operator, &[6]), (Keyword, &[8]), (Type, &[9, 10, 11])],
};
static SQL: Lang = Lang {
    name: "SQL",
    lexer: Some("sql"),
    keywords: &[
        "select from where insert into values update set delete create table index view drop alter add column primary key foreign references not null unique default check constraint and or in is like between join inner left right outer full cross on group by order asc desc having limit offset top as distinct union all exists case when then else end begin commit rollback transaction declare procedure function returns return int integer varchar nvarchar char text date datetime timestamp float real decimal numeric bigint smallint bool boolean with over partition",
    ],
    roles: &[(Comment, &[1, 2, 3, 13, 15]), (Number, &[4]), (Keyword, &[5, 16]), (String, &[6, 7, 23]), (Operator, &[10, 24])],
};
static YAML: Lang = Lang {
    name: "YAML",
    lexer: Some("yaml"),
    keywords: &["true false yes no null on off"],
    roles: &[(Comment, &[1]), (Attr, &[2]), (Keyword, &[3]), (Number, &[4]), (Type, &[5, 6]), (String, &[7]), (Error, &[8]), (Operator, &[9])],
};
static TOML: Lang = Lang {
    name: "TOML",
    lexer: Some("toml"),
    keywords: &["true false"],
    roles: &[
        (Comment, &[1]),
        (Attr, &[2, 6]),
        (Keyword, &[3]),
        (Number, &[4, 14]),
        (Heading, &[5]),
        (Error, &[7, 15]),
        (Operator, &[8]),
        (String, &[9, 10, 11, 12, 13]),
    ],
};
static INI: Lang =
    Lang { name: "INI", lexer: Some("props"), keywords: &[], roles: &[(Comment, &[1]), (Heading, &[2]), (Operator, &[3]), (Preproc, &[4]), (Attr, &[5])] };
static MAKE: Lang = Lang {
    name: "Makefile",
    lexer: Some("makefile"),
    keywords: &[],
    roles: &[(Comment, &[1]), (Preproc, &[2]), (Attr, &[3]), (Operator, &[4]), (Heading, &[5]), (Error, &[9])],
};
static DIFF: Lang = Lang {
    name: "Diff",
    lexer: Some("diff"),
    keywords: &[],
    roles: &[(Comment, &[1]), (Keyword, &[2]), (Heading, &[3]), (Preproc, &[4]), (Deleted, &[5, 9, 11]), (Added, &[6, 8, 10]), (Changed, &[7])],
};
static BASH: Lang = Lang {
    name: "Shell",
    lexer: Some("bash"),
    keywords: &[
        "if then else elif fi case esac for while until do done in function return break continue local export readonly declare echo printf exit source alias unset shift trap eval exec cd pwd test true false read set",
    ],
    roles: &[(Error, &[1]), (Comment, &[2]), (Number, &[3]), (Keyword, &[4]), (String, &[5, 6, 11, 12, 13]), (Operator, &[7]), (Attr, &[9, 10])],
};
static LUA: Lang = Lang {
    name: "Lua",
    lexer: Some("lua"),
    keywords: &["and break do else elseif end false for function goto if in local nil not or repeat return then true until while"],
    roles: &[
        (Comment, &[1, 2, 3]),
        (Number, &[4]),
        (Keyword, &[5]),
        (String, &[6, 7, 8]),
        (Preproc, &[9]),
        (Operator, &[10]),
        (Error, &[12]),
        (Type, &[13, 14, 15, 16, 17, 18, 19]),
        (Attr, &[20]),
    ],
};
static CMAKE: Lang = Lang {
    name: "CMake",
    lexer: Some("cmake"),
    keywords: &[
        "add_executable add_library add_subdirectory cmake_minimum_required project set if else elseif endif foreach endforeach function endfunction macro endmacro message option target_link_libraries target_include_directories target_compile_definitions target_compile_options find_package include install list string file while endwhile return configure_file add_custom_command add_custom_target add_definitions",
    ],
    roles: &[(Comment, &[1]), (String, &[2, 3, 4, 13]), (Keyword, &[5]), (Attr, &[6, 7]), (Type, &[8]), (Preproc, &[9, 10, 11, 12]), (Number, &[14])],
};

/// Picks a language from the file name.
pub fn for_path(p: &Path) -> &'static Lang {
    let name = p.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    match name.as_str() {
        "makefile" | "gnumakefile" => return &MAKE,
        "cmakelists.txt" => return &CMAKE,
        ".gitconfig" | ".editorconfig" | ".gitattributes" | ".gitmodules" => return &INI,
        ".bashrc" | ".profile" | ".zshrc" => return &BASH,
        _ => {}
    }
    let ext = p.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "c" | "h" | "cpp" | "hpp" | "cc" | "cxx" | "hh" | "hxx" | "inl" | "ino" => &C,
        "cs" | "csx" => &CS,
        "java" | "kt" | "kts" | "scala" | "groovy" | "gradle" => &JAVA,
        "js" | "mjs" | "cjs" | "jsx" => &JS,
        "ts" | "tsx" | "mts" | "cts" => &TS,
        "go" => &GO,
        "rs" => &RUST,
        "py" | "pyw" | "pyi" => &PYTHON,
        "json" | "jsonc" | "json5" | "geojson" | "webmanifest" | "har" => &JSON,
        "md" | "markdown" | "mdx" => &MARKDOWN,
        "html" | "htm" | "xhtml" | "vue" | "svelte" | "cshtml" | "razor" => &HTML,
        "xml" | "xaml" | "csproj" | "vbproj" | "fsproj" | "props" | "targets" | "svg" | "resx" | "config" | "manifest" | "nuspec" | "plist" | "xsd" | "xsl"
        | "xslt" | "wxs" | "vcxproj" => &XML,
        "css" | "scss" | "less" => &CSS,
        "bat" | "cmd" => &BATCH,
        "ps1" | "psm1" | "psd1" => &POWERSHELL,
        "sql" => &SQL,
        "yml" | "yaml" => &YAML,
        "toml" | "lock" => &TOML,
        "ini" | "cfg" | "conf" | "properties" | "reg" | "inf" | "env" => &INI,
        "mk" | "mak" => &MAKE,
        "diff" | "patch" => &DIFF,
        "sh" | "bash" | "zsh" | "ksh" => &BASH,
        "lua" => &LUA,
        "cmake" => &CMAKE,
        _ => &PLAIN,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mapping() {
        assert_eq!(for_path(Path::new("main.rs")).name, "Rust");
        assert_eq!(for_path(Path::new("C:/x/Makefile")).name, "Makefile");
        assert_eq!(for_path(Path::new("notes.txt")).name, "Text");
        assert_eq!(for_path(Path::new("a.JSON")).name, "JSON");
    }
    #[test]
    fn every_lexer_exists() {
        for p in [
            "a.c", "a.rs", "a.py", "a.json", "a.md", "a.html", "a.xml", "a.css", "a.bat", "a.ps1", "a.sql", "a.yaml", "a.toml", "a.ini", "Makefile", "a.diff",
            "a.sh", "a.lua", "a.cmake",
        ] {
            let l = for_path(Path::new(p));
            assert!(l.lexer.is_some(), "{p}");
        }
    }
}
