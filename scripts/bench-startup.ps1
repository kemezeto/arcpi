param(
    [int]$Runs = 5,
    [double]$BudgetMs = 1500.0
)

$ErrorActionPreference = 'Stop'
$root = (Resolve-Path "$PSScriptRoot/..").Path
$exe = Join-Path $root 'target\release\arcpi.exe'

if (-not (Test-Path $exe)) {
    Write-Error "未找到 Release 产物: $exe。请先运行 cargo build -p arcpi-app --release --offline"
    exit 1
}

$item = Get-Item $exe
$sizeMb = [Math]::Round($item.Length / 1MB, 2)
Write-Host ("[bench-startup] 二进制体积: {0} MB ({1} 字节)" -f $sizeMb, $item.Length)

$samples = @()
for ($i = 1; $i -le $Runs; $i++) {
    $sw = [System.Diagnostics.Stopwatch]::StartNew()
    $proc = Start-Process -FilePath $exe -ArgumentList '--smoke-exit' -Wait -PassThru -WindowStyle Hidden
    $sw.Stop()
    if ($proc.ExitCode -ne 0) {
        Write-Error "[bench-startup] 第 $i 次启动失败，退出码: $($proc.ExitCode)"
        exit $proc.ExitCode
    }
    $ms = [Math]::Round($sw.Elapsed.TotalMilliseconds, 1)
    $samples += $ms
    Write-Host ("[bench-startup] Run {0}/{1}: {2} ms" -f $i, $Runs, $ms)
    Start-Sleep -Milliseconds 150
}

$sorted = $samples | Sort-Object
$midIdx = [Math]::Floor($sorted.Count / 2)
$p95Idx = [Math]::Min($sorted.Count - 1, [Math]::Ceiling($sorted.Count * 0.95) - 1)
$median = $sorted[$midIdx]
$p95 = $sorted[$p95Idx]

Write-Host ("[bench-startup] 中位数: {0} ms | P95: {1} ms | 预算: {2} ms" -f $median, $p95, $BudgetMs)
if ($p95 -le $BudgetMs) {
    Write-Host "[bench-startup] PASS"
    exit 0
} else {
    Write-Host "[bench-startup] WARN: P95 超出冷启动预算"
    exit 1
}
