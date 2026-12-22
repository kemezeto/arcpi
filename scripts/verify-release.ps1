#requires -Version 5.1
<#
.SYNOPSIS
    Verify ArcPi release version consistency and packaging artifacts.
#>
[CmdletBinding()]
param(
    [switch]$SkipBuild
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$cargoToml = Get-Content -LiteralPath (Join-Path $root 'Cargo.toml') -Raw
$match = [regex]::Match($cargoToml, '(?ms)\[workspace\.package\].*?version\s*=\s*"([^"]+)"')
if (-not $match.Success) { throw 'workspace version not found in Cargo.toml' }
$version = $match.Groups[1].Value
Write-Host "Workspace version: $version"

$issPath = Join-Path $root 'installer\arcpi.iss'
$iss = Get-Content -LiteralPath $issPath -Raw
if ($iss -notmatch [regex]::Escape("#define AppVersion `"$version`"")) {
    throw "installer AppVersion does not match $version"
}
if ($iss -notmatch [regex]::Escape("VersionInfoProductVersion=$version")) {
    throw "installer ProductVersion does not match $version"
}
Write-Host 'Installer version metadata: OK'

$icon = Join-Path $root 'assets\arcpi.ico'
if (-not (Test-Path -LiteralPath $icon)) { throw 'assets/arcpi.ico missing' }
Write-Host 'Icon asset: OK'

if (-not $SkipBuild) {
    Push-Location $root
    try {
        & cargo build -p arcpi-app
        if ($LASTEXITCODE -ne 0) { throw 'debug build failed' }
        & cargo build --release -p arcpi-app
        if ($LASTEXITCODE -ne 0) { throw 'release build failed' }
    } finally {
        Pop-Location
    }
}

$debugExe = Join-Path (Join-Path $root 'target') (Join-Path 'debug' 'arcpi.exe')
$releaseExe = Join-Path (Join-Path $root 'target') (Join-Path 'release' 'arcpi.exe')
foreach ($exe in @($debugExe, $releaseExe)) {
    if (-not (Test-Path -LiteralPath $exe)) { throw "Missing binary: $exe" }
    & $exe --smoke-exit | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "smoke-exit failed for $exe" }
    Write-Host "Smoke exit OK: $exe"
}

$installer = Join-Path (Join-Path $root 'dist') ("ArcPi-Setup-$version-x64.exe")
if (Test-Path -LiteralPath $installer) {
    $item = Get-Item -LiteralPath $installer
    Write-Host ("Installer present: {0} ({1:N2} MB)" -f $item.FullName, ($item.Length / 1MB))
} else {
    Write-Host "Installer not built yet: $installer (run installer\build-installer.ps1)"
}
