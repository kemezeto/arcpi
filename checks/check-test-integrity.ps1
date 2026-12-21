<#
.SYNOPSIS
  检查相对 BaseRef 的 git diff 是否删除 #[test] 或新增 #[ignore]（specs/testing.md T2）。
#>
param(
  [string]$BaseRef = 'HEAD'
)

$ErrorActionPreference = 'Stop'

$prevPref = $ErrorActionPreference
$ErrorActionPreference = 'Continue'
git rev-parse --verify $BaseRef *> $null
$hasBase = ($LASTEXITCODE -eq 0)
$ErrorActionPreference = $prevPref
if (-not $hasBase) {
  Write-Host "[check-test-integrity] 基准引用 '$BaseRef' 不存在（可能是首次提交），跳过。"
  exit 0
}

$diff = git diff -U0 $BaseRef -- '*.rs'
if (-not $diff) {
  Write-Host '[check-test-integrity] PASS: 无 Rust 文件改动。'
  exit 0
}

$violations = New-Object System.Collections.Generic.List[string]
$currentFile = ''
foreach ($line in $diff) {
  if ($line -match '^\+\+\+\s+b/(.+)$') {
    $currentFile = $Matches[1]
    continue
  }
  if ($line -match '^-\s*#\[(?:tokio::)?test(?:\(.*\))?\]') {
    $violations.Add("${currentFile}: 检测到删除测试属性 ($line)")
  }
  if ($line -match '^\+\s*#\[ignore(?:\(.*\))?\]') {
    $violations.Add("${currentFile}: 检测到新增 #[ignore] ($line)")
  }
}

if ($violations.Count -gt 0) {
  foreach ($v in $violations) {
    Write-Error $v
  }
  exit 1
}

Write-Host '[check-test-integrity] PASS: 未检测到删除测试或新增 #[ignore]。'
exit 0
