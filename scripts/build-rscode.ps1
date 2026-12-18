# Builds RSCode (https://github.com/rokartur/rscode) from source and installs it into Devin Rust's IDE runtime folder.
# Requires: git, bun 1.4+, node 24+, pnpm, zig 0.17+, rustc 1.100+ (MSVC toolchain on Windows), cargo-gc.
param(
    [string]$SourceDir = (Join-Path $env:TEMP 'rscode-source'),
    [string]$OutDir = (Join-Path $env:LOCALAPPDATA 'DevinRust\rscode')
)
$ErrorActionPreference = 'Stop'

if (-not (Test-Path (Join-Path $SourceDir '.git'))) {
    git clone --depth 1 https://github.com/rokartur/rscode.git $SourceDir
} else {
    git -C $SourceDir pull --ff-only
}

$upstream = Join-Path $SourceDir 'upstream'
if (-not (Test-Path (Join-Path $upstream '.git'))) {
    git clone --branch 1.151.0 --depth 1 https://github.com/microsoft/vscode $upstream
}
Push-Location $upstream
npx -y pnpm@12.26.0 install
npx -y pnpm@12.26.0 run compile
Pop-Location

Push-Location $SourceDir
$watermark = Join-Path $PSScriptRoot '..\assets\rscode-devin-ai\letterpress.svg'
if (Test-Path $watermark) {
    Copy-Item -Force $watermark (Join-Path $SourceDir 'native\crates\app\src\workbench\letterpress.svg')
}
bun port/tools/build/build-exthost
Push-Location native
cargo gc build --release -p app
Pop-Location
Pop-Location

New-Item -ItemType Directory -Force -Path $OutDir | Out-Null
Copy-Item -Force (Join-Path $SourceDir 'native\target\release\rscode.exe') (Join-Path $OutDir 'rscode.exe')
Write-Host "Installed source-built RSCode into $OutDir"
