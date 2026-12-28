# ADR-002: One repository per tool, shared SDK on crates.io

- **Status:** Accepted (2026-12-22)

## Decision

- `LBF-Tools/lbf-sdk` holds all shared crates, versioned in **lockstep** and published to crates.io (all `lbf-*` names were free on 2026-12-21).
- Each tool lives in `LBF-Tools/lbf-<tool>` and depends on `lbf-* = "0.x"`.
- Until the first SDK release, tool workspaces use `[patch.crates-io]` with paths to a sibling `../lbf-sdk` checkout; CI checks out `lbf-sdk` next to the tool. Remove the patch after publishing.
- CI and releases use **reusable workflows** in `LBF-Tools/.github`, pinned to `@v1`.
- Packaging logic lives in each repo (`scripts/dist.ps1` + `lbf-tool.json`), so workflows stay generic.
- Shell extensions build with a separate `release-shellext` profile (`panic = "unwind"`), every COM entry point is wrapped in `catch_unwind`.

## Consequences

- SDK changes are tested in a tool before release through the local patch.
- Dependabot opens SDK bump PRs once the crates are on crates.io.
