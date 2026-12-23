# Run both production builds against one new isolated ES node. The temporary
# launcher differs from tests/live/run-local-es.ps1 only in the nativeui driver.
[CmdletBinding()]
param(
  [string]$Distribution = 'D:\softwarePV\elasticsearch\elasticsearch-8.6.1',
  [ValidateRange(1024,64000)][int]$Port = 19321,
  [switch]$Smoke
)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
$script = Get-Content -Raw -LiteralPath (Join-Path $root 'tests\live\run-local-es.ps1')
$entry = 'tests\native-ui\run.cjs'
if ($script.Split($entry).Length -ne 2) { throw 'Check isolated launcher entry' }
$temp = Join-Path $root ('.orca\web-' + [guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $temp | Out-Null
$launcher = Join-Path $temp 'run.ps1'
$script.Replace($entry,'tests\gpui\web.cjs') | Set-Content -LiteralPath $launcher -Encoding utf8NoBOM
$previous = $env:SDBP_WEB_SMOKE
try {
  $env:SDBP_WEB_SMOKE = if ($Smoke) { '1' } else { '0' }
  & $launcher -Mode nativeui -Port $Port -Distribution $Distribution
} finally {
  $env:SDBP_WEB_SMOKE = $previous
}
