param(
    [switch]$Update
)

$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$baselinePath = Join-Path $PSScriptRoot 'file-size-baseline.json'
$defaultLimit = 2000

$caps = @{}
if (Test-Path $baselinePath) {
    $json = Get-Content -Raw -Path $baselinePath | ConvertFrom-Json
    foreach ($prop in $json.PSObject.Properties) {
        $caps[$prop.Name] = [int]$prop.Value
    }
}

$counts = @{}
$files = Get-ChildItem -Path (Join-Path $root 'crates') -Recurse -Filter '*.rs' -File
foreach ($file in $files) {
    $rel = $file.FullName.Substring($root.Length + 1).Replace('\', '/')
    $lineCount = (Get-Content -Path $file.FullName).Count
    $counts[$rel] = $lineCount
}

if ($Update) {
    $next = [ordered]@{}
    foreach ($key in ($caps.Keys | Sort-Object)) {
        if (-not $counts.ContainsKey($key)) {
            continue
        }
        $n = $counts[$key]
        if ($n -gt $defaultLimit) {
            $room = [int]([math]::Ceiling(($n + [math]::Max(50, $n / 100.0)) / 50.0) * 50)
            $next[$key] = [math]::Min($caps[$key], $room)
        }
    }
    $next | ConvertTo-Json | Set-Content -Path $baselinePath -Encoding UTF8
    Write-Host "[check-file-size] 已收紧基线至 $baselinePath"
    exit 0
}

$failed = $false
foreach ($key in ($caps.Keys | Sort-Object)) {
    if (-not $counts.ContainsKey($key)) {
        Write-Host "[check-file-size] FAIL: $key 已不在仓库中，请从基线移除" -ForegroundColor Red
        $failed = $true
    }
}
foreach ($key in ($counts.Keys | Sort-Object)) {
    $n = $counts[$key]
    $cap = if ($caps.ContainsKey($key)) { $caps[$key] } else { $defaultLimit }
    if ($n -gt $cap) {
        Write-Host "[check-file-size] FAIL: $key 共 $n 行，超过上限 $cap 行（请拆分子模块，勿上调基线）" -ForegroundColor Red
        $failed = $true
    }
}

if ($failed) {
    exit 1
}

Write-Host "[check-file-size] PASS: 所有 $($counts.Count) 个 Rust 源文件均在行数上限内。"
