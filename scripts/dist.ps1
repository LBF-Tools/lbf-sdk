# SPDX-License-Identifier: MIT
# Builds and packages a tool as a portable zip: <exe>-<version>-<arch>.zip, plus its debug symbols in -Symbols.
# One copy for every tool; each repo's scripts/dist.ps1 calls it:
#   ./scripts/dist.ps1 [-Target x86_64-pc-windows-msvc] [-Version 0.1.0] [-Out dist] [-Symbols symbols]
param(
    [Parameter(Mandatory)] [string]$Root,
    [string]$Target = "x86_64-pc-windows-msvc",
    [string]$Version = "",
    [string]$Out = "dist",
    [string]$Symbols = ""
)
$ErrorActionPreference = "Stop"
Push-Location $Root
try {
    $meta = Get-Content lbf-tool.json -Raw | ConvertFrom-Json
    $own = (Select-String -Path Cargo.toml -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
    if (-not $Version) { $Version = $own }
    # The programs show and carry the version in Cargo.toml: a zip named otherwise would lie.
    if ($Version -ne $own) { throw "version $Version asked for, but Cargo.toml says $own" }
    $arch = if ($Target -like "aarch64*") { "arm64" } else { "x64" }

    cargo build --release --locked --target $Target -p $meta.package
    if ($LASTEXITCODE) { throw "build failed" }
    if ($meta.shellextPackage) {
        # The Explorer extension must unwind (never abort explorer.exe).
        cargo build --profile release-shellext --locked --target $Target -p $meta.shellextPackage
        if ($LASTEXITCODE) { throw "shell extension build failed" }
    }

    $name = "$($meta.exe)-$Version-$arch"
    $stage = Join-Path $Out $name
    if (Test-Path $stage) { Remove-Item $stage -Recurse -Force }
    New-Item -ItemType Directory -Force $stage | Out-Null
    $pdbs = @("target/$Target/release/$($meta.exe).pdb")
    Copy-Item "target/$Target/release/$($meta.exe).exe" $stage
    if ($meta.shellextDll) {
        Copy-Item "target/$Target/release-shellext/$($meta.shellextDll).dll" $stage
        $pdbs += "target/$Target/release-shellext/$($meta.shellextDll).pdb"
    }
    Copy-Item LICENSE $stage

    # Licences of everything linked in; fails when one is missing.
    $roots = @("--package", $meta.package)
    if ($meta.shellextPackage) { $roots += @("--package", $meta.shellextPackage) }
    cargo run --quiet --locked --manifest-path "$PSScriptRoot/../Cargo.toml" -p lbf-bench -- notices --manifest Cargo.toml `
        --target $Target --title "$($meta.name) $Version" --out (Join-Path $stage "THIRD-PARTY-NOTICES.txt") @roots
    if ($LASTEXITCODE) { throw "third-party notices failed" }

    @"
$($meta.name) $Version ($arch)

Portable: run $($meta.exe).exe from any folder. Create an empty file named "portable"
next to it to keep settings in this folder instead of %APPDATA%\LBF.

This program is not signed yet, so Windows may warn on first start (SmartScreen).
To check that a download is ours, compare it with SHA256SUMS on the release page.

Source, help and issues: https://github.com/LBF-Tools
License: MIT (see LICENSE). Bundled open-source code: see THIRD-PARTY-NOTICES.txt.
"@ | Set-Content (Join-Path $stage "README.txt") -Encoding utf8

    $zip = Join-Path $Out "$name.zip"
    if (Test-Path $zip) { Remove-Item $zip -Force }
    Compress-Archive -Path "$stage/*" -DestinationPath $zip
    Write-Host "packaged $zip"

    if ($Symbols) {
        New-Item -ItemType Directory -Force $Symbols | Out-Null
        Compress-Archive -Path $pdbs -DestinationPath (Join-Path $Symbols "$name-symbols.zip") -Force
        Write-Host "packaged symbols"
    }
}
finally {
    Pop-Location
}
