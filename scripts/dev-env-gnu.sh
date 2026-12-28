# SPDX-License-Identifier: MIT
# Local development WITHOUT Visual Studio Build Tools (Git Bash):
#   source ../lbf-sdk/scripts/dev-env-gnu.sh && cargo build --release
# Needs: rustup toolchain stable-x86_64-pc-windows-gnu, and WinLibs MinGW
#   (winget install BrechtSanders.WinLibs.POSIX.UCRT --scope user) for dlltool (raw-dylib)
#   and gcc (C sources such as BLAKE3's assembly).
# Official builds use MSVC (see docs/adr/ADR-004-local-toolchain.md).
export PATH="$HOME/.cargo/bin:$PATH"
export RUSTUP_TOOLCHAIN=stable-x86_64-pc-windows-gnu
MINGW="$LOCALAPPDATA/Microsoft/WinGet/Packages/BrechtSanders.WinLibs.POSIX.UCRT_Microsoft.Winget.Source_8wekyb3d8bbwe/mingw64/bin"
export CC_x86_64_pc_windows_gnu="$MINGW/gcc.exe"
export AR_x86_64_pc_windows_gnu="$MINGW/ar.exe"
export PATH="$PATH:$MINGW"
# Rust's self-contained linker avoids MinGW's default manifest clashing with ours.
export CARGO_TARGET_X86_64_PC_WINDOWS_GNU_RUSTFLAGS="-C link-self-contained=yes -C target-feature=+crt-static"
