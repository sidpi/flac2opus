# Builds the portable Windows x64 release and packages it as a single .zip.
#
#   powershell -NoProfile -ExecutionPolicy Bypass -File scripts/package.ps1
#
# The archive contains flac2opus.exe next to opusenc.exe, which is where the app
# looks for the encoder first, so the unzipped folder runs with no install step.
[CmdletBinding()]
param(
    # Overrides the opusenc.exe that gets bundled.
    [string]$OpusEnc,
    # Overrides the version used in the archive name (defaults to Cargo.toml).
    [string]$Version
)

$ErrorActionPreference = "Stop"
$target = "x86_64-pc-windows-msvc"
$root = Split-Path -Parent (Split-Path -Parent $MyInvocation.MyCommand.Path)
Push-Location $root
try {
    if (-not $Version) {
        $manifest = Get-Content -Raw "Cargo.toml"
        if ($manifest -notmatch '(?m)^version\s*=\s*"([^"]+)"') {
            throw "could not read the version from Cargo.toml"
        }
        $Version = $Matches[1]
    }

    $opusenc = $null
    foreach ($candidate in @(
        $OpusEnc,
        $env:OPUSENC,
        (Join-Path $root "tools\opusenc.exe"),
        (Get-Command "opusenc.exe" -ErrorAction SilentlyContinue).Source,
        (Join-Path $env:LOCALAPPDATA "Microsoft\WinGet\Links\opusenc.exe"),
        # The winget cache path is versioned, so only the opus-tools packages are
        # searched; a full walk of the package store takes minutes.
        (Get-ChildItem "$env:LOCALAPPDATA\Microsoft\WinGet\Packages" -Directory -Filter "*opus-tools*" -ErrorAction SilentlyContinue |
            ForEach-Object { Join-Path $_.FullName "opusenc.exe" } |
            Where-Object { Test-Path -LiteralPath $_ } |
            Select-Object -First 1)
    )) {
        if ($candidate -and (Test-Path -LiteralPath $candidate)) {
            $opusenc = (Resolve-Path -LiteralPath $candidate).Path
            break
        }
    }
    if (-not $opusenc) {
        throw "opusenc.exe was not found. Run 'winget install Mozilla.opus-tools', or pass -OpusEnc <path>."
    }

    Write-Host "version : $Version"
    Write-Host "opusenc : $opusenc"

    cargo build --release --target $target
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }

    $exe = Join-Path $root "target\$target\release\flac2opus.exe"
    if (-not (Test-Path -LiteralPath $exe)) { throw "the build produced no $exe" }

    $name = "FLAC2Opus-$Version-windows-x64"
    $dist = Join-Path $root "dist"
    $stage = Join-Path $dist $name
    $zip = Join-Path $dist "$name.zip"
    if (Test-Path -LiteralPath $stage) { Remove-Item -LiteralPath $stage -Recurse -Force }
    if (Test-Path -LiteralPath $zip) { Remove-Item -LiteralPath $zip -Force }
    New-Item -ItemType Directory -Path $stage -Force | Out-Null

    Copy-Item -LiteralPath $exe -Destination $stage
    Copy-Item -LiteralPath $opusenc -Destination $stage
    Copy-Item -LiteralPath (Join-Path $root "packaging\README.txt") -Destination $stage
    Copy-Item -LiteralPath (Join-Path $root "LICENSE") -Destination (Join-Path $stage "LICENSE.txt")
    $license = Join-Path (Split-Path -Parent $opusenc) "LICENSE"
    if (Test-Path -LiteralPath $license) {
        Copy-Item -LiteralPath $license -Destination (Join-Path $stage "opusenc-LICENSE.txt")
    }

    # A statically linked CRT must not leave a vcruntime import behind.
    $imports = [Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes((Join-Path $stage "flac2opus.exe")))
    if ($imports.Contains("VCRUNTIME140.dll") -or $imports.Contains("MSVCP140.dll")) {
        throw "flac2opus.exe still imports the Visual C++ runtime; .cargo\config.toml crt-static settings were not applied"
    }

    Compress-Archive -LiteralPath $stage -DestinationPath $zip -CompressionLevel Optimal

    $size = [math]::Round((Get-Item -LiteralPath $zip).Length / 1MB, 1)
    Write-Host ""
    Write-Host "portable build: $zip ($size MB)"
    Get-ChildItem -LiteralPath $stage | ForEach-Object {
        Write-Host ("  {0,-24} {1,9:N0} bytes" -f $_.Name, $_.Length)
    }
}
finally {
    Pop-Location
}
