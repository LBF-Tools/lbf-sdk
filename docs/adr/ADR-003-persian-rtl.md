# ADR-003: Persian / right-to-left approach

- **Status:** Accepted for UI chrome (spike S7); Scintilla RTL editing (spike S3) still open.

## Decision

- Strings: Fluent (`.ftl`) per tool in `i18n/en` and `i18n/fa`, plus shared `common.ftl` in `lbf-i18n`.
- Language: `common.toml` override, else the first matching Windows UI language, else English.
- Layout: process-wide mirroring for RTL languages (`SetProcessDefaultLayout`); content direction (e.g. file names, hashes) is left to the bidi algorithm.
- Numbers: Persian digits (۰–۹) and the Arabic decimal/thousands separators (٫ ٬) for display; all inputs accept ASCII, Persian and Arabic-Indic digits.
- Search folding treats ي/ی, ك/ک, ة/ه, alef forms, tatweel and ZWNJ as equivalent.
- Explorer property pages (inside explorer.exe) use a small built-in string table instead of Fluent to keep the DLL small, and mirror themselves via `WS_EX_LAYOUTRTL` in the dialog template.

## Evidence

Screenshots of LBF Hash in Persian (dark theme): mirrored layout, correct shaping, Persian digits in sizes and counts.
