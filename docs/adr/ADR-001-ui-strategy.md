# ADR-001: UI strategy — Win32 common controls with a thin Rust layer

- **Status:** Accepted (Phase 0 spikes S1/S2/S7 done, 2026-12-22)
- **Context:** Tools must start in ≤ 50–100 ms, idle at a few MB, be accessible, support IMEs and right-to-left Persian, and look at home on Windows 10 and 11.

## Decision

- Use **Common Controls v6** (buttons, edits, list views, progress) created directly with the `windows` crate. They provide UI Automation, IME and bidi text for free.
- A small in-house layer (`lbf-ui`) offers: one `Handler` trait per top-level window, `Ctl`/`ListView` wrappers, a `Flow` layout helper, typed cross-thread posting, file dialogs and tray icons. No retained widget tree, no async runtime.
- **DPI:** Per-Monitor V2 via manifest; fonts and layout recomputed on `WM_DPICHANGED`.
- **RTL:** when the UI language is RTL, `SetProcessDefaultLayout(LAYOUT_RTL)` mirrors every window; layout code stays left-to-right.
- **Dark mode:** `DWMWA_USE_IMMERSIVE_DARK_MODE` for the title bar; `DarkMode_Explorer` / `DarkMode_CFD` / `DarkMode_ItemsView` visual-style classes for controls; uxtheme ordinals 135/133/136/104 (feature-detected, Windows 10 1809+) for menus and scrollbars; `WM_CTLCOLOR*` for labels and edits; header text colored via a list-view subclass.
- No Mica yet: common controls paint opaque backgrounds; revisit for canvas-style tools.

## Evidence (LBF Hash 0.1, release, x64, GNU toolchain on the dev machine)

- Start → visible window: **~35 ms** median; idle private memory **~2.2 MB**; exe **~1.0 MB**.
- Persian UI renders correctly mirrored with Persian digits; dark mode works for title bar, buttons, edits, list view and header.

## Consequences / known gaps

- **Check boxes and radio buttons in dark mode** (resolved 2026-12-24): themed check boxes ignore text colors, so a
  subclass (`check.rs`) paints them while the UI is dark: `DarkMode_Explorer` glyph, label in the parent's
  `WM_CTLCOLORBTN` color, focus rectangle and hidden-mnemonic rules kept. The control stays a real `BUTTON`, so
  keyboard, UI Automation and BM_* messages are untouched. In a mirrored (RTL) DC the label must be drawn *without*
  `DT_RTLREADING`, or mixed Persian/English text comes out in the wrong order.
- **Fluent bidi isolation marks are disabled**: GDI-drawn list cells and labels showed U+2068/U+2069 as boxes. Windows controls already apply the bidi algorithm.
- Handler re-entrancy: messages sent synchronously while a handler method runs fall back to default processing (documented in `window.rs`).
