# ADR-006: LBF Pad uses vendored Scintilla + Lexilla, RTL via DirectWrite on demand

- **Status:** Accepted (2026-12-22). Resolves spike S3. **The right-to-left part was wrong and is replaced by ADR-009.**

## Decision

- Vendor **Scintilla 5.7.0** and **Lexilla 5.6.0** source in `lbf-editor/vendor` (HPND-style permissive license, MIT-compatible)
  and compile them statically with `cc` (C++20). No DLLs.
- Only ~20 lexers are compiled; a small `cpp/catalogue.cxx` replaces `Lexilla.cxx` so unused lexers are not linked.
- Render with **GDI** by default (no GPU driver in the process → ~2.4 MB idle). For documents that are mostly
  right-to-left script, switch that view to **DirectWrite + `SC_BIDIRECTIONAL_R2L`**.
- Scintilla is never mirrored (`WS_EX_LAYOUTRTL` cleared on the control); the Persian UI mirrors everything else.

## Evidence

- Build: ~40 s for the C++ part with MSVC 14.52; `lbfpad.exe` 2.37 MB (budget 3 MB).
- Idle 2.4 MB private, ~40 ms to window (quiet machine).
- Windows-1256 Arabic file detected and rendered RTL correctly; Rust highlighting in light/dark.

## Consequences

- Building Pad needs a C++ compiler (MSVC, or MinGW for the GNU toolchain).
- Scintilla bidi requires DirectWrite, which loads Direct2D for RTL documents only.
