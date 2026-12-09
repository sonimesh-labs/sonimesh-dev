<#
.SYNOPSIS
Build a local Windows and Android controlled audio lab.
#>
$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot
$desktop = Join-Path $repo 'apps/desktop-ui'
$android = Join-Path $repo 'apps/android'
$listenerTarget = Join-Path $repo 'target'
$shellTarget = Join-Path $desktop 'src-tauri/target'

function Invoke-BuildStep {
    param([string] $Directory, [scriptblock] $Command)
    Push-Location $Directory
    try {
        & $Command
        if ($LASTEXITCODE -ne 0) { throw "Build step failed with exit code $LASTEXITCODE." }
    } finally {
        Pop-Location
    }
}

& (Join-Path $PSScriptRoot 'build-windows-lab.ps1')
Invoke-BuildStep $android { & .\gradlew.bat :opus-spike:assembleDebug }

$output = & (Join-Path $PSScriptRoot 'package-controlled-lab.ps1') `
    -DesktopShell (Join-Path $shellTarget 'release/sonimesh-desktop-shell.exe') `
    -Listener (Join-Path $listenerTarget 'release/paired-audio-lab.exe') `
    -AndroidApk (Join-Path $android 'opus-spike/build/outputs/apk/debug/opus-spike-debug.apk')
Write-Host "Controlled lab built at: $output"
