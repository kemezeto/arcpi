<#
.SYNOPSIS
  检查相对 BaseRef 的改动文件是否全部落在任务声明的允许范围内（specs/ai-collab.md R2）。
#>
param(
  [Parameter(Mandatory = $true)]
  [string[]]$Allowed,
  [string]$BaseRef = 'HEAD'
)

$ErrorActionPreference = 'Stop'

$prevPref = $ErrorActionPreference
$ErrorActionPreference = 'Continue'
git rev-parse --verify $BaseRef *> $null
$hasBase = ($LASTEXITCODE -eq 0)
$ErrorActionPreference = $prevPref
if (-not $hasBase) {
  Write-Host "[check-diff-scope] 基准引用 '$BaseRef' 不存在，跳过。"
  exit 0
}

$changed = @()
$changed += git -c core.quotepath=false diff --name-only $BaseRef
$changed += git -c core.quotepath=false ls-files --others --exclude-standard
$changed = $changed | Where-Object { $_ -and $_.Trim() -ne '' } | Sort-Object -Unique

if ($changed.Count -eq 0) {
  Write-Host '[check-diff-scope] PASS: 无改动文件。'
  exit 0
}

function Match-Glob([string]$path, [string]$pattern) {
  $normPath = $path -replace '\\', '/'
  $normPat = $pattern -replace '\\', '/'
  $escaped = [regex]::Escape($normPat)
  $regex = '^' + ($escaped -replace '\\\*\\\*', '.*' -replace '\\\*', '[^/]*' -replace '\\\?', '.') + '$'
  return ($normPath -match $regex)
}

$violations = New-Object System.Collections.Generic.List[string]
foreach ($file in $changed) {
  $ok = $false
  foreach ($pat in $Allowed) {
    if (Match-Glob $file $pat) {
      $ok = $true
      break
    }
  }
  if (-not $ok) {
    $violations.Add("越界改动: $file（允许范围: $($Allowed -join ', ')）")
  }
}

if ($violations.Count -gt 0) {
  foreach ($v in $violations) {
    Write-Error $v -ErrorAction Continue
  }
  exit 1
}

Write-Host "[check-diff-scope] PASS: 共 $($changed.Count) 个改动文件均在允许范围内。"
exit 0
