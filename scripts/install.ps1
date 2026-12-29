# Builds the app on Windows. Needs rustup and the MSVC build tools. Does not download models.
$ErrorActionPreference = "Stop"
Set-Location (Join-Path $PSScriptRoot "..")
function Check { if ($LASTEXITCODE -ne 0) { throw "step failed" } }
if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) { throw "Install Rust first: https://rustup.rs" }
rustup target add wasm32-unknown-unknown; Check
if (-not (Get-Command trunk -ErrorAction SilentlyContinue)) { cargo install trunk --locked; Check }
Push-Location apps/frontend; trunk build --release; Check; Pop-Location
cargo build --release -p api; Check
Write-Host "Built. Start with: .\target\release\api.exe"
