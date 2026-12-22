#requires -Version 5.1
<#
.SYNOPSIS
    Build ArcPi release binary and Windows x64 installer.
.DESCRIPTION
    Stages vcruntime140.dll (app-local VC runtime), invokes Inno Setup ISCC,
    and writes the installer to dist\ArcPi-Setup-<version>-x64.exe.
#>
[CmdletBinding()]
param(
    [switch]$SkipBuild
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$iss = Join-Path $PSScriptRoot 'arcpi.iss'
$runtimeDir = Join-Path $PSScriptRoot 'runtime'

function Find-Iscc {
    $cmd = Get-Command ISCC.exe -ErrorAction SilentlyContinue
    if ($cmd) { return $cmd.Source }

    $candidates = @(
        (Join-Path $env:LOCALAPPDATA 'Programs\Inno Setup 6\ISCC.exe'),
        (Join-Path ${env:ProgramFiles(x86)} 'Inno Setup 6\ISCC.exe'),
        (Join-Path $env:ProgramFiles 'Inno Setup 6\ISCC.exe')
    )
    foreach ($path in $candidates) {
        if (Test-Path -LiteralPath $path) { return $path }
    }
    throw 'ISCC.exe not found. Install Inno Setup 6 (winget install JRSoftware.InnoSetup).'
}

function Find-VcRuntime {
    $redistRoots = @(
        (Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\2022\BuildTools\VC\Redist\MSVC'),
        (Join-Path $env:ProgramFiles 'Microsoft Visual Studio\2022\Community\VC\Redist\MSVC'),
        (Join-Path $env:ProgramFiles 'Microsoft Visual Studio\2022\Professional\VC\Redist\MSVC'),
        (Join-Path $env:ProgramFiles 'Microsoft Visual Studio\2022\Enterprise\VC\Redist\MSVC')
    )
    foreach ($rootPath in $redistRoots) {
        if (-not (Test-Path -LiteralPath $rootPath)) { continue }
        $found = Get-ChildItem -LiteralPath $rootPath -Recurse -Filter 'vcruntime140.dll' -ErrorAction SilentlyContinue |
            Where-Object { $_.FullName -match '\\x64\\Microsoft\.VC\d+\.CRT\\vcruntime140\.dll$' } |
            Sort-Object FullName -Descending |
            Select-Object -First 1
        if ($found) { return $found.FullName }
    }
    $system = Join-Path $env:SystemRoot 'System32\vcruntime140.dll'
    if (Test-Path -LiteralPath $system) { return $system }
    throw 'vcruntime140.dll not found in Visual Studio redist or System32.'
}

if (-not $SkipBuild) {
    Push-Location $root
    try {
        & cargo build --release -p arcpi-app
        if ($LASTEXITCODE -ne 0) { throw "cargo build failed with exit code $LASTEXITCODE" }
    } finally {
        Pop-Location
    }
}

$exe = Join-Path $root 'target\release\arcpi.exe'
if (-not (Test-Path -LiteralPath $exe)) { throw "Missing release binary: $exe" }

New-Item -ItemType Directory -Force -Path $runtimeDir | Out-Null
$vcRuntime = Find-VcRuntime
Copy-Item -LiteralPath $vcRuntime -Destination (Join-Path $runtimeDir 'vcruntime140.dll') -Force
Write-Host "Staged vcruntime140.dll from $vcRuntime"

$iscc = Find-Iscc
& $iscc /Qp $iss
if ($LASTEXITCODE -ne 0) { throw "ISCC failed with exit code $LASTEXITCODE" }

$installer = Get-ChildItem -LiteralPath (Join-Path $root 'dist') -Filter 'ArcPi-Setup-*-x64.exe' |
    Sort-Object LastWriteTime -Descending |
    Select-Object -First 1
if (-not $installer) { throw 'Installer output not found in dist\' }
Write-Host "Installer: $($installer.FullName) ($([math]::Round($installer.Length / 1MB, 2)) MB)"
