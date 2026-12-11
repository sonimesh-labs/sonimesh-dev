<#
.SYNOPSIS
Exercise the NSIS package on a disposable GitHub Actions Windows runner.
#>
[CmdletBinding()]
param([Parameter(Mandatory = $true)][string] $Installer)

$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:RUNNER_OS -ne 'Windows') {
    throw 'Installer tests require a disposable GitHub Actions Windows runner.'
}
$repo = Split-Path -Parent $PSScriptRoot
$installerFile = (Get-Item -LiteralPath $Installer).FullName
$destination = Join-Path $env:RUNNER_TEMP ('SoniMesh install test ' + [guid]::NewGuid().ToString())
$shellName = 'sonimesh-desktop-shell.exe'
$listenerName = 'paired-audio-lab.exe'

function Invoke-Installer {
    param([string] $Executable, [string[]] $Arguments)
    $process = Start-Process -FilePath $Executable -ArgumentList $Arguments -PassThru
    if (-not $process.WaitForExit(120000)) {
        Stop-Process -Id $process.Id -ErrorAction SilentlyContinue
        throw 'Installer timed out.'
    }
    if ($process.ExitCode -ne 0) { throw "Installer failed: $($process.ExitCode)" }
}

function Test-InstalledFiles {
    foreach ($entry in @(
        @{ Name = $shellName; Source = 'apps/desktop-ui/src-tauri/target/release/sonimesh-desktop-shell.exe' },
        @{ Name = $listenerName; Source = 'target/release/paired-audio-lab.exe' }
    )) {
        $installed = Get-FileHash -LiteralPath (Join-Path $destination $entry.Name)
        $source = Get-FileHash -LiteralPath (Join-Path $repo $entry.Source)
        if ($installed.Hash -ne $source.Hash) { throw "Installed binary differs: $($entry.Name)" }
    }
}

function Wait-ForFileRelease {
    param([string[]] $Paths, [int] $TimeoutSeconds = 30)
    $deadline = [DateTime]::UtcNow.AddSeconds($TimeoutSeconds)
    while ($true) {
        $locked = @()
        foreach ($path in $Paths) {
            try {
                $stream = [IO.File]::Open(
                    $path,
                    [IO.FileMode]::Open,
                    [IO.FileAccess]::Read,
                    [IO.FileShare]::None
                )
                $stream.Dispose()
            } catch {
                $locked += $path
            }
        }
        if ($locked.Count -eq 0) { return }
        if ([DateTime]::UtcNow -ge $deadline) {
            throw "Installed files stayed locked before uninstall: $($locked -join ', ')"
        }
        Start-Sleep -Milliseconds 250
    }
}

function Wait-ForUninstallFiles {
    param([string[]] $Paths, [int] $TimeoutSeconds = 30)
    $deadline = [DateTime]::UtcNow.AddSeconds($TimeoutSeconds)
    while ($true) {
        $remaining = @($Paths | Where-Object { Test-Path -LiteralPath $_ })
        if ($remaining.Count -eq 0) { return }
        if ([DateTime]::UtcNow -ge $deadline) {
            throw "Uninstall left files behind: $($remaining -join ', ')"
        }
        Start-Sleep -Milliseconds 250
    }
}

try {
    Invoke-Installer $installerFile @('/S', "/D=$destination")
    Test-InstalledFiles
    Invoke-Installer $installerFile @('/S', "/D=$destination")
    Test-InstalledFiles

    $output = & (Join-Path $destination $listenerName) --invalid-for-test 2>&1
    if ($LASTEXITCODE -eq 0 -or ($output -join "`n") -notmatch 'usage: paired-audio-lab') {
        throw 'Installed listener did not execute correctly.'
    }
    $installedPaths = @($shellName, $listenerName) | ForEach-Object { Join-Path $destination $_ }
    Wait-ForFileRelease $installedPaths
    $uninstaller = Join-Path $destination 'uninstall.exe'
    Invoke-Installer $uninstaller @('/S', "_?=$destination")
    Wait-ForUninstallFiles $installedPaths
    Write-Host 'NSIS install, reinstall, listener launch and uninstall: ok'
} finally {
    if (Test-Path -LiteralPath $destination) { Remove-Item -LiteralPath $destination -Recurse -Force }
}

# The invalid-argument probe deliberately exits nonzero; do not leak it to CI.
exit 0
