#requires -Version 5.1
<#
.SYNOPSIS
    左侧栏性能基准的多次运行汇总脚本（无外部依赖）。
.DESCRIPTION
    多次启动 crates/arcpi-ui/examples/sidebar_bench.rs 编译出的可执行文件，
    解析每行 `RESULT ...`，输出各场景跨运行的中位数与分布（min/max/spread），
    以及每次调用的堆分配次数与字节数。
    构建命令（以优化后的 arcpi-ui 编译，其余依赖复用 dev profile）：
      $env:CARGO_PROFILE_DEV_OPT_LEVEL = "2"
      cargo build -p arcpi-ui --example sidebar_bench --offline
    然后运行：
      powershell -NoProfile -File scripts/bench-sidebar.ps1 -Runs 7
#>
[CmdletBinding()]
param(
    [string]$Exe = '',
    [int]$Runs = 7
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
if (-not $Exe) {
    $Exe = Join-Path (Join-Path (Join-Path $root 'target') (Join-Path 'debug' 'examples')) 'sidebar_bench.exe'
}
if (-not (Test-Path -LiteralPath $Exe)) {
    throw "Benchmark binary not found: $Exe (build with: cargo build -p arcpi-ui --example sidebar_bench --offline)"
}
if ($Runs -lt 1) { throw 'Runs must be >= 1' }

$order = @(
    'render_prep_expanded',
    'render_prep_collapsed',
    'render_prep_keyboard',
    'search_keystroke',
    'search_empty'
)
$samples = @{}
foreach ($name in $order) {
    $samples[$name] = New-Object System.Collections.ArrayList
}
$datasetLine = ''

for ($r = 1; $r -le $Runs; $r++) {
    $output = & $Exe
    if ($LASTEXITCODE -ne 0) {
        throw "sidebar_bench failed on run $r with exit code $LASTEXITCODE"
    }
    foreach ($line in $output) {
        if ($line -like 'DATASET *') {
            if ($r -eq 1) { $datasetLine = $line }
            continue
        }
        if ($line -match '^RESULT scenario=(\S+) median_us=([\d.]+) min_us=([\d.]+) p95_us=([\d.]+) max_us=([\d.]+) allocs=(\d+) alloc_bytes=(\d+) rows=(\d+)') {
            $name = $Matches[1]
            if (-not $samples.ContainsKey($name)) {
                $samples[$name] = New-Object System.Collections.ArrayList
            }
            [void]$samples[$name].Add([pscustomobject]@{
                Median = [double]$Matches[2]
                Min    = [double]$Matches[3]
                P95    = [double]$Matches[4]
                Max    = [double]$Matches[5]
                Allocs = [int]$Matches[6]
                Bytes  = [int]$Matches[7]
                Rows   = [int]$Matches[8]
            })
        }
    }
}

if ($datasetLine) { Write-Host $datasetLine }
Write-Host ("Exe: {0}" -f $Exe)
Write-Host ("Runs: {0}" -f $Runs)
Write-Host ''

$header = '| Scenario | Runs | Median (µs) | Min (µs) | Max (µs) | Spread (µs) | Allocs/call | Bytes/call | Rows |'
$sep = '| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |'
Write-Host $header
Write-Host $sep
foreach ($name in $samples.Keys) {
    $list = @($samples[$name])
    if ($list.Count -eq 0) { continue }
    $sorted = @($list | ForEach-Object { $_.Median } | Sort-Object)
    $mid = [Math]::Floor($sorted.Count / 2)
    $median = if ($sorted.Count % 2 -eq 1) { $sorted[$mid] } else { ($sorted[$mid - 1] + $sorted[$mid]) / 2.0 }
    $min = $sorted[0]
    $max = $sorted[$sorted.Count - 1]
    $allocs = ($list | ForEach-Object { $_.Allocs } | Sort-Object -Unique) -join '/'
    $bytes = ($list | ForEach-Object { $_.Bytes } | Sort-Object -Unique) -join '/'
    $rows = ($list | ForEach-Object { $_.Rows } | Sort-Object -Unique) -join '/'
    Write-Host ("| {0} | {1} | {2:N1} | {3:N1} | {4:N1} | {5:N1} | {6} | {7} | {8} |" -f $name, $list.Count, $median, $min, $max, ($max - $min), $allocs, $bytes, $rows)
}
