# ADR-005: LBF Clip stores history in a small pure-Rust file, not SQLite

- **Status:** Accepted (2026-12-22). Supersedes the plan's `lbf-store` (SQLite) choice *for LBF Clip*.

## Context

The plan proposed SQLite (`rusqlite` bundled) for clipboard history. A history is a few hundred items,
always loaded fully into memory for instant search, and written as a whole.

## Decision

A tiny length-prefixed binary format (`history.lbfclip`): magic + version + records; images stored as
deflated CF_DIB via `miniz_oxide` (pure Rust). Atomic save (temp file + rename), debounced 1.5 s after changes.
Loading tolerates a truncated tail.

## Consequences

- No C compiler needed for the tool, ~1 MB smaller than bundling SQLite, simpler code (≈250 lines with tests).
- Full-text index is unnecessary at this scale: folding + substring over a few hundred items is sub-millisecond.
- SQLite (`lbf-store`) remains the plan for LBF Find and LBF Mail, where data is large and queried.
