<#
.SYNOPSIS
Assemble and validate already-built controlled lab components.
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)][string] $DesktopShell,
    [Parameter(Mandatory = $true)][string] $Listener,
    [Parameter(Mandatory = $true)][string] $AndroidApk,
    [string] $OutputDirectory
)

$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot
$sources = @{
    'sonimesh-desktop-shell.exe' = $DesktopShell
    'paired-audio-lab.exe' = $Listener
    'opus-spike-debug.apk' = $AndroidApk
}
foreach ($name in @($sources.Keys)) {
    $item = Get-Item -LiteralPath $sources[$name] -ErrorAction Stop
    if ($item.PSIsContainer -or $item.Length -eq 0) { throw "Missing or empty component: $name" }
    $sources[$name] = $item.FullName
}

$revision = & git -C $repo rev-parse HEAD
if ($LASTEXITCODE -ne 0) { throw 'Cannot determine the package source revision.' }
$changes = & git -C $repo status --porcelain
if ($LASTEXITCODE -ne 0) { throw 'Cannot determine the package working tree state.' }
if (-not $OutputDirectory) {
    $OutputDirectory = Join-Path $repo ('target/controlled-lab/' + [guid]::NewGuid().ToString())
} elseif (-not [IO.Path]::IsPathRooted($OutputDirectory)) {
    $OutputDirectory = Join-Path $repo $OutputDirectory
}
$OutputDirectory = [IO.Path]::GetFullPath($OutputDirectory)
if (Test-Path -LiteralPath $OutputDirectory) { throw 'Package output already exists.' }
$OutputDirectory = $OutputDirectory.TrimEnd([char[]]@([IO.Path]::DirectorySeparatorChar, [IO.Path]::AltDirectorySeparatorChar))
$output = (New-Item -ItemType Directory -Path ($OutputDirectory + '.staging-' + [guid]::NewGuid().ToString()) -ErrorAction Stop).FullName
try {
    foreach ($name in $sources.Keys) {
        Copy-Item -LiteralPath $sources[$name] -Destination (Join-Path $output $name)
    }

    @'
SoniMesh controlled audio lab

This is a developer experiment for a controlled network, not a public beta.
The listener uses a public test identity. Do not use it as production pairing.
Windows executables are unsigned. The Android APK uses a debug signing key;
different CI runs can use different keys, so updating may require uninstalling
the previous APK first (which removes its saved app settings).

1. Install opus-spike-debug.apk on the Android test device.
2. Run sonimesh-desktop-shell.exe on Windows 11 with WebView2 installed.
   Keep paired-audio-lab.exe next to it.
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

BUILD-INFO.json identifies the checkout used to assemble this package.
SHA256SUMS contains the SHA-256 digest of each included component and document.
Playback capture depends on Android and the source application's policy. This
build does not establish production trust, audible output, or latency results.
'@ | Set-Content -LiteralPath (Join-Path $output 'README.txt') -Encoding UTF8

    [ordered]@{
        schemaVersion = 1
        commit = $revision.Trim()
        workingTreeDirty = [bool]$changes
        packagedAtUtc = [DateTime]::UtcNow.ToString('o')
        windowsTarget = 'x86_64-pc-windows-msvc'
        androidVariant = 'debug'
        distribution = 'controlled-lab'
    } | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $output 'BUILD-INFO.json') -Encoding UTF8

    $checksums = foreach ($file in Get-ChildItem -LiteralPath $output -File | Sort-Object Name) {
        $digest = (Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
        "$digest  $($file.Name)"
    }
    $checksums | Set-Content -LiteralPath (Join-Path $output 'SHA256SUMS') -Encoding ASCII
    & (Join-Path $PSScriptRoot 'test-controlled-lab.ps1') -Path $output
    [IO.Directory]::Move($output, $OutputDirectory)
    Write-Output $OutputDirectory
} finally {
    if (Test-Path -LiteralPath $output) { Remove-Item -LiteralPath $output -Recurse -Force }
}
