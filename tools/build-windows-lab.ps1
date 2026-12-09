<#
.SYNOPSIS
Build the Windows desktop shell and playback listener used by the controlled lab.
#>
$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot
$desktop = Join-Path $repo 'apps/desktop-ui'
$env:CMAKE_POLICY_VERSION_MINIMUM = '3.5'

Push-Location $desktop
try {
    & npm.cmd run build
    if ($LASTEXITCODE -ne 0) { throw "Desktop UI build failed with exit code $LASTEXITCODE." }
} finally {
    Pop-Location
}

Push-Location $repo
try {
    & cargo +1.88.0 build --locked --release --target-dir (Join-Path $repo 'target') -p opus-codec-prototype --bin paired-audio-lab --features playback
    if ($LASTEXITCODE -ne 0) { throw "Listener build failed with exit code $LASTEXITCODE." }
    & cargo +1.88.0 build --locked --release --target-dir (Join-Path $desktop 'src-tauri/target') --manifest-path apps/desktop-ui/src-tauri/Cargo.toml
    if ($LASTEXITCODE -ne 0) { throw "Desktop shell build failed with exit code $LASTEXITCODE." }
} finally {
    Pop-Location
}
