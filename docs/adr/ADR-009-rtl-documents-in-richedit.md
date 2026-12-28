# ADR-009: right-to-left documents in LBF Pad use RichEdit

- **Status:** Accepted (2026-12-28). Corrects the right-to-left part of ADR-006.

## Context

ADR-006 relied on Scintilla's `SC_BIDIRECTIONAL_R2L`. Scintilla 5.7 accepts the value, but its Windows code never uses
it (`SurfaceMode::bidiR2L` is set and not read). Words inside a right-to-left phrase came out in the right order, but
every line was laid out from the left: the full stop on the wrong side, a Latin name splitting a Persian sentence in
the wrong order. The earlier evidence ("rendered RTL correctly") had only looked at the letters.

## Decision

- A document whose letters are mostly right-to-left gets a **RichEdit in plain-text mode** with right-to-left
  paragraphs, one per tab. Everything else stays in Scintilla.
- **A file must never change by being opened.** After loading, the text is read back and compared; if anything differs,
  or the file is larger than 4 MB, the document stays in Scintilla.
- Searching still runs in Scintilla, on a copy of the text, so regular expressions behave the same everywhere.
- Paragraph direction is set explicitly. RichEdit's own guess looks at the start of the text only.
- Such documents always wrap: unwrapped right-to-left lines align with the end of the longest one, which can push the
  whole text out of the window.

## Alternatives

- **Patching the vendored Scintilla:** keeps syntax colouring and line numbers, but line layout, caret movement, mouse
  positions and selection drawing all assume the left edge; a patch to maintain with every update.

## Consequences

- No syntax colouring or line numbers in right-to-left documents.
- Files with mixed line ends are saved with one kind (the document's) once they are edited there.
- Undo history is lost when the direction is switched by hand.
- `msftedit.dll` is loaded for the first such document only; start time and memory stay as for other files.
