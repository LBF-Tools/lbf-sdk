// SPDX-License-Identifier: MIT
//! Localization for LBF tools.
//!
//! * Strings live in Project Fluent (`.ftl`) files compiled into the binary.
//! * Shipped UI languages: English (`en`) and Persian (`fa`).
//! * The language comes from the user's override or the Windows UI language list.
//! * RTL languages switch the whole UI to a mirrored layout (see `lbf-ui`).
//! * Numbers can be rendered with native digits (Persian: ۰۱۲۳۴۵۶۷۸۹).
//!
//! ```ignore
//! lbf_i18n::init(&[("en", include_str!("../i18n/en/app.ftl")), ("fa", include_str!("../i18n/fa/app.ftl"))], None);
//! let title = lbf_i18n::tr("app-title");
//! let msg = lbf_i18n::tr_args("files-added", &[("count", 3.into())]);
//! ```

use fluent_bundle::concurrent::FluentBundle;
use fluent_bundle::{FluentArgs, FluentResource, FluentValue};
use lbf_text::digits::{self, Digits};
use std::sync::OnceLock;
use unic_langid::LanguageIdentifier;

/// UI languages shipped by the suite.
pub const SUPPORTED: &[&str] = &["en", "fa"];

const COMMON: &[(&str, &str)] = &[("en", include_str!("../i18n/en/common.ftl")), ("fa", include_str!("../i18n/fa/common.ftl"))];

/// A formatting argument.
#[derive(Debug, Clone)]
pub enum Arg {
    Str(String),
    Int(i64),
}
impl From<&str> for Arg {
    fn from(s: &str) -> Self {
        Arg::Str(s.to_string())
    }
}
impl From<String> for Arg {
    fn from(s: String) -> Self {
        Arg::Str(s)
    }
}
impl From<i64> for Arg {
    fn from(n: i64) -> Self {
        Arg::Int(n)
    }
}
impl From<usize> for Arg {
    fn from(n: usize) -> Self {
        Arg::Int(n as i64)
    }
}
impl From<u32> for Arg {
    fn from(n: u32) -> Self {
        Arg::Int(n as i64)
    }
}
impl From<i32> for Arg {
    fn from(n: i32) -> Self {
        Arg::Int(n as i64)
    }
}

struct Localizer {
    lang: String,
    rtl: bool,
    digits: Digits,
    primary: FluentBundle<FluentResource>,
    fallback: Option<FluentBundle<FluentResource>>,
}

static L: OnceLock<Localizer> = OnceLock::new();

fn build_bundle(lang: &str, app: &[(&str, &str)]) -> FluentBundle<FluentResource> {
    let id: LanguageIdentifier = lang.parse().unwrap_or_default();
    let mut b = FluentBundle::new_concurrent(vec![id]);
    // No FSI/PDI isolation marks: GDI-drawn controls (list views, labels) render them as boxes,
    // and Windows controls already apply the bidi algorithm to mixed-direction text.
    b.set_use_isolating(false);
    // The tool's texts come second and replace shared ones of the same name.
    for (l, src) in COMMON.iter().chain(app.iter()) {
        if *l == lang {
            let r = FluentResource::try_new(src.to_string()).unwrap_or_else(|(r, _errors)| {
                debug_assert!(false, "FTL syntax errors in {l}: {_errors:?}");
                r
            });
            b.add_resource_overriding(r);
        }
    }
    b
}

/// True for right-to-left scripts' languages.
pub fn is_rtl_language(tag: &str) -> bool {
    let lang = tag.split(['-', '_']).next().unwrap_or("").to_ascii_lowercase();
    matches!(lang.as_str(), "fa" | "ar" | "he" | "ur" | "ps" | "yi" | "dv" | "ckb")
}

/// Picks the best supported language from an override and the Windows preference list.
pub fn negotiate(override_lang: Option<&str>, available: &[&str]) -> String {
    let requested: Vec<String> = match override_lang {
        Some(o) if !o.is_empty() => vec![o.to_string()],
        _ => lbf_win::locale::preferred_ui_languages(),
    };
    // Match on the primary language subtag; our shipped languages have no regional variants.
    for r in &requested {
        let primary = r.split(['-', '_']).next().unwrap_or("").to_ascii_lowercase();
        if let Some(a) = available.iter().find(|a| a.eq_ignore_ascii_case(&primary)) {
            return a.to_string();
        }
    }
    "en".into()
}

/// Initialises localization once per process. `app` lists the tool's own FTL per language.
/// `override_lang` comes from settings (`None` = follow Windows).
pub fn init(app: &[(&str, &str)], override_lang: Option<&str>) {
    let available: Vec<&str> = SUPPORTED.iter().copied().filter(|l| app.is_empty() || app.iter().any(|(a, _)| a == l)).collect();
    let lang = negotiate(override_lang, &available);
    let _ = L.set(Localizer {
        rtl: is_rtl_language(&lang),
        digits: Digits::for_language(&lang),
        primary: build_bundle(&lang, app),
        fallback: (lang != "en").then(|| build_bundle("en", app)),
        lang,
    });
}

fn get() -> &'static Localizer {
    L.get_or_init(|| Localizer { lang: "en".into(), rtl: false, digits: Digits::Latin, primary: build_bundle("en", &[]), fallback: None })
}

/// Current UI language tag (`en` or `fa`).
pub fn lang() -> &'static str {
    &get().lang
}

/// True when the UI must be mirrored.
pub fn is_rtl() -> bool {
    get().rtl
}

/// The numbering system of the current UI language.
pub fn digits() -> Digits {
    get().digits
}

fn format(bundle: &FluentBundle<FluentResource>, id: &str, args: Option<&FluentArgs>) -> Option<String> {
    let (msg_id, attr) = match id.split_once('.') {
        Some((m, a)) => (m, Some(a)),
        None => (id, None),
    };
    let msg = bundle.get_message(msg_id)?;
    let pattern = match attr {
        Some(a) => msg.get_attribute(a)?.value(),
        None => msg.value()?,
    };
    let mut errors = vec![];
    Some(bundle.format_pattern(pattern, args, &mut errors).into_owned())
}

/// Translates a message id (`id` or `id.attribute`). Missing ids return the id itself.
pub fn tr(id: &str) -> String {
    tr_args(id, &[])
}

/// Translates with arguments. Integer arguments are rendered with the UI's native digits.
pub fn tr_args(id: &str, args: &[(&str, Arg)]) -> String {
    let l = get();
    let mut fa = FluentArgs::new();
    for (k, v) in args {
        match v {
            Arg::Str(s) => fa.set(*k, FluentValue::from(s.clone())),
            // Plural selection needs the numeric value; display uses `num()` digits via a string twin.
            Arg::Int(n) => fa.set(*k, FluentValue::from(*n)),
        }
    }
    let a = (!args.is_empty()).then_some(&fa);
    let s = format(&l.primary, id, a).or_else(|| l.fallback.as_ref().and_then(|f| format(f, id, a))).unwrap_or_else(|| id.to_string());
    digits::localize(&s, l.digits)
}

/// Renders a number (or any text containing digits) with the UI's digits.
pub fn num(v: impl std::fmt::Display) -> String {
    digits::localize(&v.to_string(), get().digits)
}

/// A count with separators between the thousands and the UI's digits: 1,491,146.
pub fn count(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() * 4 / 3);
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    num(out)
}

/// Human-readable size (binary units), localized.
pub fn format_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["size-bytes", "size-kb", "size-mb", "size-gb", "size-tb"];
    if bytes < 1024 {
        return tr_args(if bytes == 1 { "size-byte" } else { UNITS[0] }, &[("n", Arg::Str(bytes.to_string()))]);
    }
    let mut v = bytes as f64;
    let mut i = 0;
    while v >= 1024.0 && i < UNITS.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    let s = if v >= 100.0 {
        format!("{v:.0}")
    } else if v >= 10.0 {
        format!("{v:.1}")
    } else {
        format!("{v:.2}")
    };
    tr_args(UNITS[i], &[("n", Arg::Str(s))])
}

/// Wraps inherently left-to-right content (paths, hashes, commands, Latin names)
/// in LEFT-TO-RIGHT MARKs when the UI is RTL, so neutral characters such as quotes
/// and slashes stay in place. (LRM, unlike FSI/PDI, renders correctly in GDI controls.)
pub fn ltr(s: &str) -> String {
    if is_rtl() && !s.is_empty() { format!("\u{200E}\u{202A}{s}\u{202C}\u{200E}") } else { s.to_string() }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn counts_have_separators() {
        assert_eq!([0, 999, 1000, 1_491_146].map(count), ["0", "999", "1,000", "1,491,146"]);
    }
    #[test]
    fn a_tools_text_wins_over_a_shared_one() {
        let b = build_bundle("en", &[("en", "done = Renamed { $n } items\n")]);
        let mut a = FluentArgs::new();
        a.set("n", FluentValue::from("5"));
        assert_eq!(format(&b, "done", Some(&a)).unwrap(), "Renamed 5 items");
        assert_eq!(format(&build_bundle("en", &[]), "done", None).unwrap(), "Done");
    }
    #[test]
    fn rtl_detection() {
        assert!(is_rtl_language("fa-IR"));
        assert!(is_rtl_language("ar"));
        assert!(!is_rtl_language("en-US"));
    }
    #[test]
    fn negotiation() {
        assert_eq!(negotiate(Some("fa-IR"), &["en", "fa"]), "fa");
        assert_eq!(negotiate(Some("de-DE"), &["en", "fa"]), "en");
    }
    #[test]
    fn bundles_parse() {
        for (lang, _) in COMMON {
            let b = build_bundle(lang, &[]);
            assert!(format(&b, "ok", None).is_some(), "{lang}");
            assert!(format(&b, "crash-text", None).is_some(), "{lang}");
        }
    }
}
