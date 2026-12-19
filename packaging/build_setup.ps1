# Builds the game, bakes it into the installer, and writes dist\SerialSnailSetup.exe
# Optional: set CARGO_TARGET_DIR first (needed when the project path is very long).
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent (Split-Path -Parent $MyInvocation.MyCommand.Path)
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $root 'target' }

Push-Location $root
try {
    cargo build --release
    if ($LASTEXITCODE) { throw 'game build failed' }
    New-Item -ItemType Directory -Force (Join-Path $root 'installer\payload') | Out-Null
    Copy-Item (Join-Path $target 'release\serial_snail.exe') (Join-Path $root 'installer\payload\SerialSnail.exe') -Force

    $env:CARGO_TARGET_DIR = Join-Path $target 'setup'
    cargo build --release --manifest-path (Join-Path $root 'installer\Cargo.toml')
    if ($LASTEXITCODE) { throw 'installer build failed' }

    New-Item -ItemType Directory -Force (Join-Path $root 'dist') | Out-Null
    Copy-Item (Join-Path $env:CARGO_TARGET_DIR 'release\SerialSnailSetup.exe') (Join-Path $root 'dist\SerialSnailSetup.exe') -Force
    "built dist\SerialSnailSetup.exe"
} finally {
    Pop-Location
}
