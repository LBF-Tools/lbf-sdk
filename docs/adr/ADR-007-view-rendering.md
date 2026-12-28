# ADR-007: LBF View renders with Direct2D's software target

- **Status:** Accepted (2026-12-22).

## Context

A hardware `ID2D1HwndRenderTarget` loads the GPU user-mode driver into the process: measured **~37 MB** extra private
memory (40 MB idle with no image vs 12.5 MB in software mode) — more than the whole budget.

## Decision

Use `D2D1_RENDER_TARGET_TYPE_SOFTWARE` with high-quality cubic scaling (nearest-neighbour when zoomed ≥ 3×). Decode with WIC
on a worker thread, capped at 2× the largest screen side (4096–8192 px) to bound memory.

## Consequences

- 12.5 MB idle without an image; images add their decoded size (current + 2 prefetched neighbours).
- Panning large images: done (2026-12-24). When an image is drawn twice in a row at the same reduced scale, a copy
  at that scale is rendered once (cubic) and later frames are 1:1 copies. A 6000×4000 JPEG dragged across a
  1268×922 window: **30.5 ms → 2.1 ms** per frame (median of 40 drag steps; `LBF_VIEW_PRESCALE=0` turns it off
  for comparison, `LBF_VIEW_DRAWLOG=<file>` logs frame times). Animations and live zooming change image or scale
  every frame and never pay for the copy. GPU rendering as an option remains possible later.
