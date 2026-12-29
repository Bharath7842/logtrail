# Runs logtrail from the source code on Windows, without Docker.
# First time: builds the screens and the server (a few minutes). Later starts are quick.
#   scripts\run.bat              start it (or: powershell -ExecutionPolicy Bypass -File scripts\run.ps1)
#   scripts\run.bat -Rebuild     rebuild the screens first, after pulling new code
param([switch]$Rebuild)
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot

foreach ($tool in @(@("node", "Node.js 22: https://nodejs.org"), @("npm", "Node.js 22: https://nodejs.org"), @("cargo", "Rust: https://rustup.rs (choose the Visual Studio C++ build tools when it asks)"))) {
    if (-not (Get-Command $tool[0] -ErrorAction SilentlyContinue)) { Write-Host "Install $($tool[1]), then open a new window and run this again." -ForegroundColor Red; exit 1 }
}

if ($Rebuild -or -not (Test-Path "$root\frontend\out\index.html")) {
    Write-Host "Building the screens..."
    Push-Location "$root\frontend"
    $env:NEXT_TELEMETRY_DISABLED = "1"
    npm ci; if ($LASTEXITCODE) { exit 1 }
    npm run build; if ($LASTEXITCODE) { exit 1 }
    Pop-Location
}

# Your data stays in the "data" folder at the top of the repository.
if (-not $env:DATA_DIR) { $env:DATA_DIR = "$root\data" }
if (-not $env:STATIC_DIR) { $env:STATIC_DIR = "$root\frontend\out" }
if (-not $env:BIND) { $env:BIND = "127.0.0.1:8080" }
if (-not $env:APP_ADMIN_USER) { $env:APP_ADMIN_USER = "admin" }
if (-not $env:APP_ADMIN_PASSWORD) { $env:APP_ADMIN_PASSWORD = "logtrail-admin" }

Write-Host "Starting logtrail on http://localhost:8080 (stop with Ctrl+C). The first start compiles the server, which takes a few minutes."
Push-Location "$root\backend"
cargo run --release
Pop-Location
