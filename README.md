# lbf-sdk

Shared Rust crates for [LBF Tools](https://github.com/LBF-Tools) — light, blazing fast tools for Windows.

| Crate | Purpose |
|---|---|
| `lbf-win` | Thin, safe Windows API helpers: wide strings, registry, OS version, COM guards, elevation, clipboard, console attach, UI languages |
| `lbf-core` | Per-tool paths (portable mode), TOML settings with atomic saves, single instance + argument forwarding, local-only crash reports |
| `lbf-i18n` | Fluent localization (English + Persian), RTL detection, native digits, localized sizes |
| `lbf-text` | Search folding (case, diacritics, width, Arabic/Persian letter variants, ZWNJ, native digits), natural sort |
| `lbf-ui` | Tiny Win32 UI layer: windows, common controls, list views, dark mode (incl. check boxes), Per-Monitor-V2 DPI, RTL, file dialogs, tray icons, hotkeys, accessible icon buttons |
| `lbf-digest` | Multi-algorithm streaming hashing and checksum-file formats |
| `lbf-shell` | Explorer integration: COM in-proc server helpers, data objects, preview handlers, per-user registration, default-app onboarding |
| `lbf-editor` | Scintilla + Lexilla (vendored, statically linked) with a small Rust wrapper |
| `lbf-calendar` | Solar Hijri, tabular Islamic and Gregorian calendars with English/Persian names |
| `lbf-imaging` | WIC decoding (stills, boxes, memory, GIF frames), PNG encoding, colour management; feature `anim`: APNG/WebP frames and a WebP fallback |
| `lbf-ocr` | Text recognition with the built-in Windows OCR engine; clipboard DIB pixels |
| `lbf-richdoc` | Safe rich documents for RichEdit: HTML and Markdown read into paragraphs, written as RTF, with pictures |
| `lbf-calc-core` | Expression calculator: exact decimals, units, bases, calendar date maths |
| `lbf-archive` | List, extract and create zip / 7z / tar(.gz/.xz/.zst) / cab / lzh archives; read single files in any order |
| `lbf-ipc` | Versioned cross-tool protocols over local, per-user named pipes |
| `lbf-build` | Build-script helper: manifest (PMv2, Common Controls v6, UTF-8, segment heap), icon, version info |
| `lbf-bench` | Dev tool: performance budgets (start time, idle memory, size), window screenshots, icon generation |

All crates are versioned in lockstep and will be published to crates.io. Until then, tool repos
resolve them from a sibling checkout via `[patch.crates-io]`.

## Developing locally

```powershell
git clone https://github.com/LBF-Tools/lbf-sdk
git clone https://github.com/LBF-Tools/lbf-hash   # any tool, side by side
cd lbf-sdk; cargo test --workspace
```

Useful dev commands:

```powershell
cargo run -p lbf-bench -- run --exe ..\lbf-hash\target\release\lbfhash.exe --budgets ..\lbf-hash\budgets.toml
cargo run -p lbf-bench -- screenshot --exe ..\lbf-hash\target\release\lbfhash.exe --out shot.png --env LBF_LANG=fa --env LBF_THEME=dark
cargo run -p lbf-bench -- icon --out app.ico --text "#" --bg 0F6CBD
```

`LBF_LANG` (`en`/`fa`) and `LBF_THEME` (`light`/`dark`) override the UI language and theme for testing.

See [docs/adr](docs/adr) for architecture decisions. MIT License.
