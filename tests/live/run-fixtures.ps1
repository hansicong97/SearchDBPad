# PowerShell 7 on Windows, after npm run build. No live engine required.
[CmdletBinding()]
param([switch]$PreviewAsar)
$ErrorActionPreference = 'Stop'
$project = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..\..')).Path
$name = 'engines-' + [guid]::NewGuid().ToString('N')
$run = Join-Path $project ".orca\live\$name"
$profile = Join-Path $run 'profile'
New-Item -ItemType Directory -Path $profile -Force | Out-Null
$electron = Join-Path $project 'node_modules\electron\dist\electron.exe'
$test = Join-Path $PSScriptRoot 'fixture-engines.cjs'
$params = @(('--user-data-dir="' + $profile + '"'), '--disable-gpu', ('"' + $test + '"'))
if ($PreviewAsar) { $params += '--preview-asar' }
Write-Host "Synthetic engines run=$name"
$envBefore = $env:ELECTRON_RUN_AS_NODE
$modeBefore = $env:NODE_ENV
try {
  $env:ELECTRON_RUN_AS_NODE = $null
  $env:NODE_ENV = 'production'
  $process = Start-Process -FilePath $electron -ArgumentList $params -WorkingDirectory $project -WindowStyle Hidden -PassThru -RedirectStandardOutput (Join-Path $run 'test.log') -RedirectStandardError (Join-Path $run 'test.err')
  if (!$process.WaitForExit(120000)) { $process.Kill($true); throw 'Fixture test timed out' }
  Get-Content -LiteralPath (Join-Path $run 'test.log') -Tail 20
  if ($process.ExitCode -ne 0 -or !(Test-Path -LiteralPath (Join-Path $run 'passed.json'))) {
    Get-Content -LiteralPath (Join-Path $run 'test.err') | Where-Object { $_ -notlike 'libpng*' } | Select-Object -Last 30
    throw 'Engine fixture check failed'
  }
} finally {
  $env:ELECTRON_RUN_AS_NODE = $envBefore
  $env:NODE_ENV = $modeBefore
}
