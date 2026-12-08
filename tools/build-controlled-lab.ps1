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

Invoke-BuildStep $desktop { & npm.cmd run build }
Invoke-BuildStep $repo {
    & cargo +1.88.0 build --locked --release --target-dir $listenerTarget -p opus-codec-prototype --bin paired-audio-lab --features playback
}
Invoke-BuildStep $desktop {
    & cargo +1.88.0 build --locked --release --target-dir $shellTarget --manifest-path src-tauri/Cargo.toml
}
Invoke-BuildStep $android { & .\gradlew.bat :opus-spike:assembleDebug }

$outputRoot = Join-Path $repo 'target/controlled-lab'
$output = Join-Path $outputRoot ([guid]::NewGuid().ToString())
New-Item -ItemType Directory -Path $output -ErrorAction Stop | Out-Null
Copy-Item -LiteralPath (Join-Path $shellTarget 'release/sonimesh-desktop-shell.exe') -Destination $output
Copy-Item -LiteralPath (Join-Path $listenerTarget 'release/paired-audio-lab.exe') -Destination $output
Copy-Item -LiteralPath (Join-Path $android 'opus-spike/build/outputs/apk/debug/opus-spike-debug.apk') -Destination $output
@'
SoniMesh controlled audio lab

This is a developer experiment for a controlled network, not a public beta.
The listener uses a public test identity. Do not use it as production pairing.

1. Install opus-spike-debug.apk on the Android test device.
2. Run sonimesh-desktop-shell.exe on Windows 11 with WebView2 installed.
3. Keep both devices on the same local network. If Windows asks, choose the PC's
   address on that network and create a connection code.
4. Open SoniMesh on Android. Choose Connect computer and scan the code, or copy
   the invitation on Windows and paste it on Android.
5. Check the target, tap Start sharing, and grant the system permissions.
6. Play audio on the phone. Select the Windows output and adjust Phone audio
   volume or mute there. Stop from Android, its notification, or Windows.

To receive media by Bluetooth, choose Bluetooth in the Windows app, then pair
the phone using Windows Bluetooth settings. Refresh Bluetooth sources, select
the phone, and choose Connect or wait for phone. If waiting, connect to this PC
from the phone's Bluetooth settings and retry in SoniMesh if needed. Play media
on the phone and use Windows to adjust playback. This mode needs no Android APK.

Connection help on either screen includes a separate Developer tools entry.
The separate SoniMesh Capture APK only tests local capture; it does not send.

Playback capture depends on Android and the source application's policy. This
build does not establish production trust, audible output, or latency results.
'@ | Set-Content -LiteralPath (Join-Path $output 'README.txt') -Encoding UTF8
Write-Host "Controlled lab built at: $output"
