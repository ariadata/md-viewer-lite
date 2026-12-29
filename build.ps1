# Build script for MD Viewer Lite (Rust/Tauri) on Windows
# Run from PowerShell: .\build.ps1
# Requires: cargo (MSVC toolchain), Node.js (npx @tauri-apps/cli)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"
Set-Location $PSScriptRoot

Write-Host "[1/3] cargo test" -ForegroundColor Cyan
cargo test
if ($LASTEXITCODE -ne 0) { throw "cargo test failed" }

Write-Host "[2/3] cargo build --release" -ForegroundColor Cyan
cargo build --release
if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }

Write-Host "[3/3] tauri build (NSIS bundle)" -ForegroundColor Cyan
npx --yes @tauri-apps/cli@2 build
if ($LASTEXITCODE -ne 0) { throw "tauri build failed" }

Write-Host ""
Write-Host "Output:" -ForegroundColor Green
Write-Host "  Portable exe : $PSScriptRoot\target\release\md-viewer-lite.exe"
Write-Host "  NSIS bundle  : $PSScriptRoot\target\release\bundle\nsis\"
