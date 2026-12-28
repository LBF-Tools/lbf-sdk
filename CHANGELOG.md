# Changelog

## 0.1.0 — unreleased

Initial crates: lbf-win, lbf-core, lbf-i18n, lbf-text, lbf-ui, lbf-digest, lbf-shell, lbf-build, lbf-bench; later
lbf-editor, lbf-calendar, lbf-imaging, lbf-richdoc, lbf-calc-core, lbf-archive, lbf-ipc and lbf-ocr.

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
