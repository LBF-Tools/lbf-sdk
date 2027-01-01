# Changelog

## Unreleased (after 0.1.0 on crates.io)

- `lbf-win`: `protect`: private data in files, encrypted with the Windows account (DPAPI).
- `lbf-archive`: `Reader` reads single files of an open zip, 7z or uncompressed tar in any order, in memory, with a size
  limit; for 7z the files after the requested one are kept (32 MB), so reading in order does not decode a block again
  each time. `detect` recognises tar by content (`.cbt`).
- `lbf-imaging`: `Source` (file or memory) and `Options` with `decode_with`, `info_of`, `decode_frames_of`; the old
  functions are unchanged. Colour management: `ColorTarget`, `is_srgb` (primaries and tone curve, any maker). A
  24-megapixel P3 JPEG: 32 → 95 ms; sRGB on sRGB costs nothing.
- `lbf-shell::defaults`: `FileType` and `*_with` functions for further file types with their own ProgID.
- `lbf-ui`: `icons::set_icon` for buttons that come and go; `forward_nav_keys` also forwards Insert.
- `lbf-win`: `input::resend_paste`.
- `lbf-calc-core`: everyday percentages (`100 + 10%`), impossible dates reported, rounding away from zero, open brackets
  close by themselves, limits on nesting and dates, translatable messages (`CalcError::key`), `all_digits`, `Number::to_int`.
- `lbf-i18n`: a tool's text replaces a shared one of the same name (LBF Copy's buttons said "Add files…").
- `lbf-ui`: a tray icon survives a restart of Explorer; a click on it counts once (menus opened twice); "&" is shown in menus;
  the selected row of a dark list can be seen while the keyboard is in a search box.
- `lbf-ui`: news about monitors, sleep and the clipboard that arrive while a menu is open are delivered afterwards.
- `lbf-core`: settings that exist but cannot be read are not replaced by defaults.
- `lbf-shell`: preview handlers only run in a process of their own.
- `lbf-win`: restarting a stopped service starts it; a service that does not reach the wanted state is an error.
- `lbf-calendar`: 30 Esfand is a holiday.
- `lbf-bench`: `--tolerance` is for times; memory and size may be at most 10 % over.
- `lbf-core`: settings survive a power cut; a damaged settings file is kept as `….toml.broken`.
- `lbf-ui`: a window that destroys itself while it handles a message no longer uses freed memory.
- `lbf-ui`: `picture`: pictures the right way round in windows of right-to-left languages.
- `lbf-ui`: `Win::keep_ltr` for windows that show pictures.
- `lbf-ui`: progress bars are dark in dark mode.
- `lbf-bench`: `args` in `budgets.toml` says how to start a program for measuring.
- `lbf-ipc`: a client that connects and says nothing no longer blocks the others, and answers have a time limit.
- `lbf-ui`: dark scroll bars in text boxes with several lines.
- `lbf-imaging`: EXIF orientation is applied in memory (a turned 24-megapixel photo: 42 s → 0.1 s), 5 and 7 were swapped, size
  limits and `info` count for the picture as shown; paths over 260 characters; the largest picture of an icon;
  `NOT_A_PICTURE`.
- `lbf-archive`: extracting never overwrites (`unpack` returns a `Report`; the new item gets a number), leaves no half
  file and keeps dates and the mark of the internet; `test` writes nothing; progress in bytes, so large files can be
  cancelled; `create` fails with the file's name instead of leaving something out, and returns the links it skipped;
  solid multi-threaded 7z; cabinets read in one go; content decides the format; Shift-JIS names in lzh.
- `lbf-ui`: results, arguments and closing that arrive while a handler shows a dialog are delivered afterwards (they were
  lost); `dialogs::save_file_in`, `pick_folder_in`.
- `lbf-win`: `fileinfo::reveal`, `local_date`. `lbf-i18n`: `count` (1,491,146), "1 byte".
- `lbf-bench notices`: `THIRD-PARTY-NOTICES.txt` from the crates linked into a program and the C code vendored in ours
  (used instead of `cargo-about`: nothing to install, and a missing licence text fails the build).
- `scripts/dist.ps1`: the packaging script of all tools (their own `scripts/dist.ps1` calls it). Adds the notices and
  debug symbols, and refuses a version other than the one in `Cargo.toml`.

## 0.1.0 — unreleased

Initial crates: lbf-win, lbf-core, lbf-i18n, lbf-text, lbf-ui, lbf-digest, lbf-shell, lbf-build, lbf-bench; later
lbf-editor, lbf-calendar, lbf-imaging, lbf-richdoc, lbf-calc-core, lbf-archive, lbf-ipc and lbf-ocr.

Security update on 2026-12-28:

- `lbf-archive`: `zip` 2.6 → 9.10 (RUSTSEC-2026-0367/0368/0369/0429/0545/0548; the AES fix matters because encrypted
  entries are read with `by_index_decrypt`) and `sevenz-rust2` 0.20 → 0.21 (RUSTSEC-2026-0624); `zstd` 0.13 → 0.14 so
  only one copy is linked. Extraction was already our own, with path checks, not the crates' `extract()`. About
  +0.23 MB on Pack, Files and Glance, all within budget.
- CI: `cargo-deny` installed as a binary; the container action only runs on Linux runners.

Published to crates.io on 2026-12-28 (owner: msynk). docs.rs built every library crate except `lbf-archive` and
`lbf-digest`: their dependencies (`zstd-sys`, `blake3`) compile C, which docs.rs cannot do for the Windows target.
Both crates are platform-independent, so from the next release they are documented on docs.rs's default Linux
target. (`lbf-bench` is a binary: nothing to document.)

Additions on 2026-12-24:

- `lbf-ui`: dark-mode check boxes and radio buttons (`check.rs`, ADR-001 gap closed): a paint-only subclass with the
  `DarkMode_Explorer` glyph and the parent's `WM_CTLCOLORBTN` colours; labels drawn without `DT_RTLREADING` in
  mirrored DCs (with it, mixed Persian/English came out in the wrong order). `Ctl::radio`, `Ctl::set_rtl_reading`.
- `lbf-imaging`: feature `anim` — APNG and animated WebP frames (`png`, `image-webp`), WebP still fallback without the
  Windows codec, `apng` extension. Off by default: it adds ~230 KB to every tool that decodes pictures.
- `lbf-ocr` (new): `recognize(w, h, bgra)` over `Windows.Media.Ocr` (small text enlarged 2–3×), `dib_pixels` for
  clipboard DIBs. Used by LBF Shot and LBF Clip.
- `lbf-shell::defaults` (new): default-app onboarding — per-user capabilities, Open-with entries, follow a moved exe,
  removal, the user's current choice (read only) and the Settings link (`registeredAppUser`). Used by LBF Pad and LBF View.
