# SPDX-License-Identifier: MIT
# Writes the winget manifests of a released tool from its public GitHub release and checks them with `winget validate`.
# Nothing is sent anywhere. Example: .\winget.ps1 -Tool notes -Version 0.1.0 -Out C:\temp\winget
param([Parameter(Mandatory)][string]$Tool, [Parameter(Mandatory)][string]$Version, [Parameter(Mandatory)][string]$Out)
$ErrorActionPreference = 'Stop'
$repo = Join-Path $PSScriptRoot "..\..\lbf-$Tool"
$meta = Get-Content (Join-Path $repo 'lbf-tool.json') -Raw | ConvertFrom-Json
$url = "https://github.com/LBF-Tools/lbf-$Tool"
$release = Invoke-RestMethod "https://api.github.com/repos/LBF-Tools/lbf-$Tool/releases/tags/v$Version" -Headers @{ 'User-Agent' = 'lbf-winget' }
$raw = Invoke-WebRequest "$url/releases/download/v$Version/SHA256SUMS" -UseBasicParsing
$sums = if ($raw.Content -is [byte[]]) { [Text.Encoding]::UTF8.GetString($raw.Content) } else { $raw.Content }
function Sha($arch) {
    $m = [regex]::Match($sums, "(?m)^([0-9a-fA-F]{64})\s+\*?$($meta.exe)-$([regex]::Escape($Version))-$arch\.zip\s*$")
    if (-not $m.Success) { throw "no checksum for $arch" }
    $m.Groups[1].Value.ToUpper()
}
# The bold line under the title of the README.
$short = [regex]::Match([IO.File]::ReadAllText((Join-Path $repo 'README.md')), '(?m)^\*\*(.+?)\*\*').Groups[1].Value.Trim().TrimEnd('.')
if (-not $short) { throw 'no short description in README.md' }
$id = $meta.wingetId
$dir = Join-Path $Out ("manifests\l\" + $id.Replace('.', '\') + "\$Version")
New-Item -ItemType Directory $dir -Force | Out-Null
$v = '1.6.0'
$head = { param($kind) "# yaml-language-server: `$schema=https://aka.ms/winget-manifest.$kind.$v.schema.json`n`nPackageIdentifier: $id`nPackageVersion: $Version" }
$tail = { param($kind) "ManifestType: $kind`nManifestVersion: $v`n" }
$files = @{
    "$id.yaml" = "$(& $head version)`nDefaultLocale: en-US`n$(& $tail version)"
    "$id.installer.yaml" = @"
$(& $head installer)
MinimumOSVersion: 10.0.19045.0
InstallerType: zip
NestedInstallerType: portable
NestedInstallerFiles:
- RelativeFilePath: $($meta.exe).exe
  PortableCommandAlias: $($meta.exe)
ReleaseDate: $(([DateTime]$release.published_at).ToString('yyyy-MM-dd'))
Installers:
- Architecture: x64
  InstallerUrl: $url/releases/download/v$Version/$($meta.exe)-$Version-x64.zip
  InstallerSha256: $(Sha 'x64')
- Architecture: arm64
  InstallerUrl: $url/releases/download/v$Version/$($meta.exe)-$Version-arm64.zip
  InstallerSha256: $(Sha 'arm64')
$(& $tail installer)
"@
    "$id.locale.en-US.yaml" = @"
$(& $head defaultLocale)
PackageLocale: en-US
Publisher: LBF Tools
PublisherUrl: https://github.com/LBF-Tools
PublisherSupportUrl: $url/issues
PackageName: $($meta.name)
PackageUrl: $url
License: MIT
LicenseUrl: $url/blob/main/LICENSE
ShortDescription: '$($short.Replace("'", "''"))'
Moniker: $($meta.exe)
ReleaseNotesUrl: $url/releases/tag/v$Version
$(& $tail defaultLocale)
"@
}
foreach ($f in $files.Keys) { [IO.File]::WriteAllText((Join-Path $dir $f), $files[$f].Replace("`r`n", "`n").TrimEnd() + "`n") }
winget validate --manifest $dir --disable-interactivity | Out-String | ForEach-Object { $_.Trim() }
if ($LASTEXITCODE -ne 0) { throw "winget validate: $LASTEXITCODE" }
