# Assemble a Windows portable release zip from cargo release artifacts.
#
# Usage (PowerShell):
#   scripts\package_release.ps1 -Version 0.1.0 [-DistDir dist]
#
# Output (git-ignored):
#   <DistDir>\studio-windows-x64-<version>.zip
#
# Notes:
#   * The host daemon binary is currently `studio-host.exe`; the planned
#     `studiod.exe` rename lands with the Phase 0/4 Rust refactor. Either name
#     is accepted here.
#   * ThreadFit.dll and studio HDRI assets are bundled only when present.
#     `examples/ac03/sample/` is never copied.
#   * An optional Inno Setup installer config lives in `installer/`; it is not
#     built by this script.

param(
    [Parameter(Mandatory = $true)][string]$Version,
    [string]$DistDir = "dist"
)

$ErrorActionPreference = "Stop"

$Root = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
$Target = Join-Path $Root "target\release"
New-Item -ItemType Directory -Force -Path $DistDir | Out-Null

function Resolve-Bin($Preferred, $Fallback) {
    $p = Join-Path $Target "$Preferred.exe"
    $f = Join-Path $Target "$Fallback.exe"
    if (Test-Path $p) { return $p }
    if (Test-Path $f) { return $f }
    return $null
}

$studio = Resolve-Bin "studio" "studio"
$hostDaemon = Resolve-Bin "studiod" "studio-host"
$viewer = Resolve-Bin "studio-viewer" "studio-viewer"

foreach ($bin in @($studio, $hostDaemon, $viewer)) {
    if (-not $bin) {
        Write-Warning "Core release binary missing; build with: cargo build --release -p studio-cli -p studio-host -p studio-viewer"
    }
}

$Stage = Join-Path $DistDir "stage-windows"
if (Test-Path $Stage) { Remove-Item -Recurse -Force $Stage }
New-Item -ItemType Directory -Force -Path (Join-Path $Stage "bin") | Out-Null
New-Item -ItemType Directory -Force -Path (Join-Path $Stage "lib") | Out-Null
New-Item -ItemType Directory -Force -Path (Join-Path $Stage "hdri") | Out-Null

if ($studio) { Copy-Item $studio (Join-Path $Stage "bin\studio.exe") }
if ($hostDaemon) { Copy-Item $hostDaemon (Join-Path $Stage "bin\studiod.exe") }
if ($viewer) { Copy-Item $viewer (Join-Path $Stage "bin\studio-viewer.exe") }

# ThreadFit dynamic library: prefer the library built by studio-physics
# build.rs (Cargo OUT_DIR), falling back to a vendored build if present.
Get-ChildItem -Path (Join-Path $Root "target\release\build") -Directory -Filter "studio-physics-*" -ErrorAction SilentlyContinue |
    ForEach-Object {
        Get-ChildItem -Path (Join-Path $_.FullName "out") -Filter "threadfit_native.dll" -ErrorAction SilentlyContinue |
            ForEach-Object { Copy-Item $_.FullName (Join-Path $Stage "lib\") }
    }
if (-not (Get-ChildItem -Path (Join-Path $Stage "lib") -ErrorAction SilentlyContinue)) {
    Get-ChildItem -Path (Join-Path $Root "vendor\ThreadFit") -Recurse -Filter "*.dll" -ErrorAction SilentlyContinue |
        ForEach-Object { Copy-Item $_.FullName (Join-Path $Stage "lib\") }
}

# Studio HDRI assets (optional; resources are not tracked in a clean clone).
$hdri = Join-Path $Root "resources\hdri"
if (Test-Path $hdri) {
    Copy-Item $hdri (Join-Path $Stage "hdri\") -Recurse
} else {
    Write-Warning "No resources\hdri directory present; HDRI preset bundle deferred"
}

Copy-Item (Join-Path $Root "README.md") $Stage -ErrorAction SilentlyContinue
Copy-Item (Join-Path $Root "docs\release-notes-v0.1.0.md") $Stage -ErrorAction SilentlyContinue

# Guard: never bundle the excluded sample asset set.
if (Test-Path (Join-Path $Root "examples\ac03\sample")) {
    Write-Warning "examples\ac03\sample present locally but excluded from release archives"
}

$Archive = Join-Path $DistDir "studio-windows-x64-$Version.zip"
if (Test-Path $Archive) { Remove-Item -Force $Archive }
Compress-Archive -Path (Join-Path $Stage "*") -DestinationPath $Archive

Write-Host "Archive: $Archive"
