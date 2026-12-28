# ADR-004: Toolchains — MSVC for releases, GNU allowed for local development

- **Status:** Accepted (2026-12-22)

## Decision

- Official builds (CI, releases) use `*-pc-windows-msvc` with a static CRT.
- Code must also build with `x86_64-pc-windows-gnu`, so contributors without Visual Studio Build Tools can work. Local GNU builds need `dlltool` (raw-dylib) and should link with `-C link-self-contained=yes` to avoid MinGW's default manifest clashing with ours.

## Open item

- The Explorer DLL measured 1.4 MB with the GNU toolchain (budget 400 KB). Most of it is likely GNU-specific unwinding/symbolization code; measure the MSVC build in CI before optimizing.

## Update (2026-12-22)

Visual Studio Build Tools 2026 (MSVC 14.52, Windows SDK 10.0.26100, x64 + ARM64) are now installed on the dev machine.
MSVC results: `lbfhash.exe` 1.06 MB; **`lbfhash_shell.dll` 540 KB** (GNU: 1.4 MB — the difference was GNU unwinding/
symbolization code). Still above the 400 KB budget; candidates: drop SHA-512 from the default tab set, `opt-level = "z"`,
or keep hashing out of process. ARM64 cross-builds of LBF Hash succeed (`dist.ps1 -Target aarch64-pc-windows-msvc`).
