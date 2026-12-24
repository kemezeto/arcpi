<#
.SYNOPSIS
  检查 Cargo Workspace 内 crate 间单向依赖是否符合 specs/project.md P2~P5。
.DESCRIPTION
  若 crates/ 尚无 Cargo.toml，退出码 0 并提示跳过；一旦存在则校验 [dependencies] 禁止项。
#>
$ErrorActionPreference = 'Stop'

$rules = @(
  @{
    Crate = 'arcpi-contract'
    Forbidden = @('arcpi-core', 'arcpi-adapters', 'arcpi-host', 'arcpi-kit', 'arcpi-remote', 'arcpi-ui', 'arcpi-app', 'rusqlite', 'gpui', 'tokio')
  },
  @{
    Crate = 'arcpi-core'
    Forbidden = @('arcpi-adapters', 'arcpi-host', 'arcpi-kit', 'arcpi-remote', 'arcpi-ui', 'arcpi-app', 'gpui')
  },
  @{
    Crate = 'arcpi-adapters'
    Forbidden = @('arcpi-core', 'arcpi-host', 'arcpi-kit', 'arcpi-remote', 'arcpi-ui', 'arcpi-app', 'rusqlite', 'gpui')
  },
  @{
    Crate = 'arcpi-kit'
    Forbidden = @('arcpi-contract', 'arcpi-core', 'arcpi-adapters', 'arcpi-host', 'arcpi-remote', 'arcpi-ui', 'arcpi-app', 'rusqlite', 'tokio')
  },
  @{
    Crate = 'arcpi-host'
    Forbidden = @('arcpi-adapters', 'arcpi-kit', 'arcpi-remote', 'arcpi-ui', 'arcpi-app', 'rusqlite', 'gpui')
  },
  @{
    Crate = 'arcpi-remote'
    Forbidden = @('arcpi-core', 'arcpi-adapters', 'arcpi-host', 'arcpi-kit', 'arcpi-ui', 'arcpi-app', 'rusqlite', 'gpui')
  },
  @{
    Crate = 'arcpi-ui'
    Forbidden = @('arcpi-adapters', 'arcpi-remote', 'arcpi-app', 'rusqlite')
  }
)

$foundAny = $false
$violations = New-Object System.Collections.Generic.List[string]

foreach ($rule in $rules) {
  $manifest = Join-Path 'crates' (Join-Path $rule.Crate 'Cargo.toml')
  if (-not (Test-Path $manifest)) {
    continue
  }
  $foundAny = $true
  $lines = Get-Content $manifest
  $inDeps = $false
  $inDevDeps = $false
  $lineNo = 0
  foreach ($line in $lines) {
    $lineNo++
    $trimmed = $line.Trim()
    if ($trimmed -match '^\[(.+)\]$') {
      $section = $Matches[1]
      $inDeps = ($section -eq 'dependencies') -or ($section -like 'target.*.dependencies')
      $inDevDeps = ($section -eq 'dev-dependencies')
      continue
    }
    if (-not $inDeps -or $inDevDeps) { continue }
    if ($trimmed -eq '' -or $trimmed.StartsWith('#')) { continue }
    foreach ($forb in $rule.Forbidden) {
      if ($trimmed -match ("^" + [regex]::Escape($forb) + "\s*=")) {
        $violations.Add("${manifest}:${lineNo} 违规依赖 '$forb'（见 specs/project.md P2~P5）")
      }
    }
  }
}

if (-not $foundAny) {
  Write-Host '[check-layering] 尚未初始化 crates/*/Cargo.toml，跳过检查。'
  exit 0
}

if ($violations.Count -gt 0) {
  foreach ($v in $violations) {
    Write-Error $v
  }
  exit 1
}

Write-Host '[check-layering] PASS: 所有 crate 依赖方向符合分层约束。'
exit 0
