# ADR-008: LBF Mail shows HTML mail as a "reader view" in RichEdit (no browser engine)

- **Status:** Accepted for v0.1 (2026-12-23). Revisit before v1.0.

## Context

The plan's Mail spike asked whether HTML mail can be shown without WebView2, comparing **litehtml** (C++, BSD, needs a
Direct2D drawing back-end written for it) with **Blitz** (Rust, built on Servo's Stylo — still maturing, and a large
dependency tree for a tool whose budget is ≤ 10 MB on disk and ≤ 40 MB in memory). Requirements: no script execution,
remote content blocked by default, sanitized CSS, acceptable reading of real newsletters and receipts.

## Decision

For v0.1, do not embed a layout engine. A small sanitizing converter (`render.rs`) turns HTML into a block model —
paragraphs, headings, bold/italic/underline, lists, quotes, simple tables, `<pre>`, links — and that into RTF for the
system RichEdit control (msftedit.dll, loaded only when a message is opened).

- Nothing runs or loads: `<script>`, `<style>`, `<iframe>`, `<object>`, `<svg>` are dropped; only `http(s):`/`mailto:` links
  survive; remote images become `[alt text]` placeholders and are counted; 1-pixel trackers are ignored entirely.
- Hidden pre-headers (`display:none`, `max-height:0`, `font-size:0`, …) are skipped.
- Each paragraph takes the direction of its first strong letter, so Persian and English mix correctly.
- Links are real RichEdit hyperlinks; the true URL appears in the status bar on hover (anti-phishing) and opens in the
  default browser only on click.

## Consequences

- Fast and small: opening a cached message (parse + convert) takes ~0.2 ms; the whole app is 3.3 MB on disk and
  6.5 MB in memory with 10,000 cached messages.
- Layout fidelity is a reader view, not a pixel copy: colours, backgrounds, multi-column layouts and images are not
  shown. Receipts and newsletters read well; heavily designed marketing mail looks plain.
- Next step (v0.5): optional "show pictures" per sender (downloaded through our own HTTPS client, never by a renderer),
  and a litehtml + Direct2D prototype measured against the same budgets for a "full layout" toggle.
