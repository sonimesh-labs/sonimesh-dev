<#
.SYNOPSIS
Build the Windows desktop shell and playback listener used by the controlled lab.
#>
$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot
Push-Location $repo
try {
    & python tools/build-desktop-lab.py
    if ($LASTEXITCODE -ne 0) { throw "Desktop build failed with exit code $LASTEXITCODE." }
} finally {
    Pop-Location
}
