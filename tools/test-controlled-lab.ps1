<#
.SYNOPSIS
Validate a controlled lab package without launching applications or accessing devices.
#>
[CmdletBinding(DefaultParameterSetName = 'Package')]
param(
    [Parameter(Mandatory = $true, ParameterSetName = 'Package')][string] $Path,
    [Parameter(Mandatory = $true, ParameterSetName = 'SelfTest')][switch] $SelfTest
)

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.IO.Compression.FileSystem

function Test-WindowsExecutable {
    param([string] $File, [switch] $RequireGui)
    $bytes = [IO.File]::ReadAllBytes($File)
    if ($bytes.Length -lt 64 -or $bytes[0] -ne 0x4d -or $bytes[1] -ne 0x5a) {
        throw "Invalid Windows executable: $File"
    }
    $pe = [BitConverter]::ToInt32($bytes, 0x3c)
    if ($pe -lt 64 -or $pe -gt ($bytes.Length - 94) -or [BitConverter]::ToUInt32($bytes, $pe) -ne 0x4550) {
        throw "Invalid PE header: $File"
    }
    if ([BitConverter]::ToUInt16($bytes, $pe + 4) -ne 0x8664 -or [BitConverter]::ToUInt16($bytes, $pe + 24) -ne 0x20b) {
        throw "Expected a Windows x64 executable: $File"
    }
    $characteristics = [BitConverter]::ToUInt16($bytes, $pe + 22)
    if (($characteristics -band 0x0002) -eq 0 -or ($characteristics -band 0x2000) -ne 0) {
        throw "Expected an executable image, not a DLL: $File"
    }
    $subsystem = [BitConverter]::ToUInt16($bytes, $pe + 92)
    if ($subsystem -notin @(2, 3)) {
        throw "Expected a Windows GUI or console executable: $File"
    }
    if ($RequireGui -and $subsystem -ne 2) {
        throw "Expected the Windows GUI subsystem (no console window): $File"
    }
}

function Test-LabPackage {
    param([string] $Directory)
    $expected = @('BUILD-INFO.json', 'opus-spike-debug.apk', 'paired-audio-lab.exe', 'README.txt', 'SHA256SUMS', 'sonimesh-desktop-shell.exe')
    $entries = @(Get-ChildItem -LiteralPath $Directory -Force)
    if (@(Compare-Object $expected @($entries.Name)).Count -ne 0 -or @($entries | Where-Object { $_.PSIsContainer -or $_.Length -eq 0 }).Count -ne 0) {
        throw 'Package must contain exactly the six nonempty lab files.'
    }
    $seen = @{}
    foreach ($line in Get-Content -LiteralPath (Join-Path $Directory 'SHA256SUMS')) {
        if ($line -notmatch '^([0-9a-f]{64})  (.+)$') { throw 'Invalid SHA256SUMS line.' }
        $digest = $Matches[1]
        $name = $Matches[2]
        if ($name -notin $expected -or $name -eq 'SHA256SUMS' -or $seen.ContainsKey($name)) {
            throw 'Unexpected or duplicate checksum filename.'
        }
        $seen[$name] = $true
        if ((Get-FileHash -LiteralPath (Join-Path $Directory $name) -Algorithm SHA256).Hash.ToLowerInvariant() -ne $digest) {
            throw "Checksum mismatch: $name"
        }
    }
    if ($seen.Count -ne 5) { throw 'Missing package checksums.' }
    $info = Get-Content -LiteralPath (Join-Path $Directory 'BUILD-INFO.json') -Raw | ConvertFrom-Json
    if ($info.schemaVersion -ne 1 -or $info.commit -notmatch '^[0-9a-f]{40}$' -or $info.workingTreeDirty -isnot [bool] -or $info.distribution -ne 'controlled-lab') {
        throw 'Invalid package build information.'
    }
    Test-WindowsExecutable (Join-Path $Directory 'sonimesh-desktop-shell.exe') -RequireGui
    # The shell launches the command-line listener with CREATE_NO_WINDOW.
    Test-WindowsExecutable (Join-Path $Directory 'paired-audio-lab.exe')
    $apk = [IO.Compression.ZipFile]::OpenRead((Join-Path $Directory 'opus-spike-debug.apk'))
    try {
        foreach ($name in @('AndroidManifest.xml', 'classes.dex')) {
            $entry = $apk.GetEntry($name)
            if ($null -eq $entry -or $entry.Length -eq 0) { throw "APK is missing $name." }
        }
    } finally {
        $apk.Dispose()
    }
}

if (-not $SelfTest) {
    Test-LabPackage (Get-Item -LiteralPath $Path -ErrorAction Stop).FullName
    Write-Host 'Controlled lab package: ok'
    return
}

function Assert-Rejected {
    param([scriptblock] $Action, [string] $Message)
    try { & $Action } catch {
        if ($_.Exception.Message -like $Message) { return }
        throw
    }
    throw "Expected validation to reject: $Message"
}

$temporary = Join-Path ([IO.Path]::GetTempPath()) ('sonimesh-package-test-' + [guid]::NewGuid().ToString())
New-Item -ItemType Directory -Path $temporary | Out-Null
try {
    # Minimal file-format fixtures test package validation, not executable behavior.
    $binary = New-Object byte[] 256
    $binary[0] = 0x4d
    $binary[1] = 0x5a
    [BitConverter]::GetBytes([int]64).CopyTo($binary, 0x3c)
    [BitConverter]::GetBytes([int]0x4550).CopyTo($binary, 64)
    [BitConverter]::GetBytes([uint16]0x8664).CopyTo($binary, 68)
    [BitConverter]::GetBytes([uint16]0x0002).CopyTo($binary, 86)
    [BitConverter]::GetBytes([uint16]0x20b).CopyTo($binary, 88)
    [BitConverter]::GetBytes([uint16]2).CopyTo($binary, 156)
    $executable = Join-Path $temporary 'fixture.exe'
    [IO.File]::WriteAllBytes($executable, $binary)
    $listener = Join-Path $temporary 'listener.exe'
    $binary[156] = 3
    [IO.File]::WriteAllBytes($listener, $binary)
    $binary[156] = 2
    $apkPath = Join-Path $temporary 'fixture.apk'
    $zip = [IO.Compression.ZipFile]::Open($apkPath, [IO.Compression.ZipArchiveMode]::Create)
    try {
        foreach ($name in @('AndroidManifest.xml', 'classes.dex')) {
            $writer = [IO.StreamWriter]::new($zip.CreateEntry($name).Open())
            try { $writer.Write('fixture') } finally { $writer.Dispose() }
        }
    } finally { $zip.Dispose() }
    $packageScript = Join-Path $PSScriptRoot 'package-controlled-lab.ps1'
    $output = Join-Path $temporary 'package'
    & $packageScript -DesktopShell $executable -Listener $listener -AndroidApk $apkPath -OutputDirectory $output | Out-Null
    Test-LabPackage $output
    Assert-Rejected { & $packageScript -DesktopShell $executable -Listener $listener -AndroidApk $apkPath -OutputDirectory $output } 'Package output already exists.'

    $invalidApk = Join-Path $temporary 'empty.apk'
    $zip = [IO.Compression.ZipFile]::Open($invalidApk, [IO.Compression.ZipArchiveMode]::Create)
    $zip.Dispose()
    $retryOutput = Join-Path $temporary 'retry'
    Assert-Rejected { & $packageScript -DesktopShell $executable -Listener $listener -AndroidApk $invalidApk -OutputDirectory $retryOutput } 'APK is missing AndroidManifest.xml.'
    if (Test-Path -LiteralPath $retryOutput) { throw 'Failed package left a final output directory.' }
    if (@(Get-ChildItem -LiteralPath $temporary -Filter '*.staging-*').Count -ne 0) { throw 'Failed package left staging files.' }
    & $packageScript -DesktopShell $executable -Listener $listener -AndroidApk $apkPath -OutputDirectory ($retryOutput + [IO.Path]::DirectorySeparatorChar) | Out-Null
    Test-LabPackage $retryOutput

    $original = [IO.File]::ReadAllBytes((Join-Path $output 'README.txt'))
    Add-Content -LiteralPath (Join-Path $output 'README.txt') -Value 'tampered'
    Assert-Rejected { Test-LabPackage $output } 'Checksum mismatch: README.txt'
    [IO.File]::WriteAllBytes((Join-Path $output 'README.txt'), $original)

    $extra = Join-Path $output 'unexpected.txt'
    Set-Content -LiteralPath $extra -Value 'extra'
    Assert-Rejected { Test-LabPackage $output } 'Package must contain exactly*'
    Remove-Item -LiteralPath $extra

    $checksumPath = Join-Path $output 'SHA256SUMS'
    $originalChecksums = [IO.File]::ReadAllBytes($checksumPath)
    Add-Content -LiteralPath $checksumPath -Value ('0' * 64 + '  ../outside.exe')
    Assert-Rejected { Test-LabPackage $output } 'Unexpected or duplicate checksum filename.'
    [IO.File]::WriteAllBytes($checksumPath, $originalChecksums)

    $binary[156] = 3
    [IO.File]::WriteAllBytes($executable, $binary)
    Test-WindowsExecutable $executable
    Assert-Rejected { Test-WindowsExecutable $executable -RequireGui } 'Expected the Windows GUI subsystem*'
    $binary[156] = 1
    [IO.File]::WriteAllBytes($executable, $binary)
    Assert-Rejected { Test-WindowsExecutable $executable } 'Expected a Windows GUI or console executable*'
    $binary[156] = 2
    $binary[87] = 0x20
    [IO.File]::WriteAllBytes($executable, $binary)
    Assert-Rejected { Test-WindowsExecutable $executable } 'Expected an executable image, not a DLL*'
    $binary[87] = 0
    $binary[68] = 0x4c
    [IO.File]::WriteAllBytes($executable, $binary)
    Assert-Rejected { Test-WindowsExecutable $executable } 'Expected a Windows x64 executable*'
    [IO.File]::WriteAllBytes($executable, [byte[]]@(0x4d, 0x5a))
    Assert-Rejected { Test-WindowsExecutable $executable } 'Invalid Windows executable*'
    Test-LabPackage $output
    Write-Host 'Controlled lab package self-tests: 13 passed'
} finally {
    Remove-Item -LiteralPath $temporary -Recurse -Force
}
