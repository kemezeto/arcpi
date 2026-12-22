#requires -Version 5.1
<#
.SYNOPSIS
    Lightweight ArcPi performance baseline measurements (no external dependencies).
.DESCRIPTION
    Measures cold-start smoke-exit latency, database/WAL size, and the 500-session
    command-palette filter unit test. Writes a Markdown snapshot next to the roadmap
    document when -WriteReport is set.
#>
[CmdletBinding()]
param(
    [string]$Exe = '',
    [int]$Runs = 5,
    [switch]$WriteReport
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
if (-not $Exe) {
    $Exe = Join-Path (Join-Path $root 'target') (Join-Path 'debug' 'arcpi.exe')
}
if (-not (Test-Path -LiteralPath $Exe)) {
    throw "ArcPi binary not found: $Exe (run cargo build -p arcpi-app first)"
}

$times = @()
for ($i = 0; $i -lt $Runs; $i++) {
    $sw = [System.Diagnostics.Stopwatch]::StartNew()
    & $Exe --smoke-exit | Out-Null
    $code = $LASTEXITCODE
    $sw.Stop()
    if ($code -ne 0) { throw "smoke-exit failed with exit code $code" }
    $times += $sw.Elapsed.TotalMilliseconds
}
$avg = ($times | Measure-Object -Average).Average
$min = ($times | Measure-Object -Minimum).Minimum
$max = ($times | Measure-Object -Maximum).Maximum

$localAppData = if ($env:LOCALAPPDATA) { $env:LOCALAPPDATA } else { $env:TEMP }
$db = Join-Path (Join-Path $localAppData 'ArcPi') (Join-Path 'data' 'arcpi.db')
$dbSize = if (Test-Path -LiteralPath $db) { (Get-Item -LiteralPath $db).Length } else { 0 }
$walPath = "$db-wal"
$walSize = if (Test-Path -LiteralPath $walPath) { (Get-Item -LiteralPath $walPath).Length } else { 0 }

Push-Location $root
try {
    $paletteWatch = [System.Diagnostics.Stopwatch]::StartNew()
    & cargo test -p arcpi-ui palette_candidates_filter_500_sessions_within_budget --quiet | Out-Null
    if ($LASTEXITCODE -ne 0) { throw 'palette benchmark test failed' }
    $paletteWatch.Stop()
} finally {
    Pop-Location
}

$lines = @(
    '# ArcPi Performance Baseline',
    '',
    "- Recorded at: $((Get-Date).ToString('yyyy-MM-dd HH:mm:ss'))",
    "- Binary: $Exe",
    '',
    '| Metric | Result |',
    '| --- | --- |',
    ("| Cold start --smoke-exit ({0} runs avg) | {1:N1} ms |" -f $Runs, $avg),
    ("| Cold start min / max | {0:N1} / {1:N1} ms |" -f $min, $max),
    ("| Database size | {0:N0} bytes |" -f $dbSize),
    ("| WAL size | {0:N0} bytes |" -f $walSize),
    ("| 500-session palette filter test | {0:N0} ms |" -f $paletteWatch.Elapsed.TotalMilliseconds),
    '',
    '> Streaming latency and 4-pane streaming frame rate require manual GUI observation; this script provides a repeatable cold-start and core query baseline.'
)

$lines | ForEach-Object { Write-Host $_ }
if ($WriteReport) {
    $docsRoot = Join-Path $root 'docs'
    $planDir = Get-ChildItem -LiteralPath $docsRoot -Directory | Where-Object { $_.Name -like '04-*' } | Select-Object -First 1
    $planRoot = if ($planDir) { $planDir.FullName } else { $docsRoot }
    $report = Join-Path $planRoot 'performance-baseline.md'
    Set-Content -LiteralPath $report -Value $lines -Encoding UTF8
    Write-Host "Report written: $report"
}
