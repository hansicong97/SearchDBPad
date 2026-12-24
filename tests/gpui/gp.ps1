# PowerShell 7, Node 22+. Build --release --features probe before running.
# Use the instrumented EXE only with an isolated Elasticsearch 8.6.1 instance.
# Smoke runs a single query/cancel pair and the correctness checks. Benchmark
# runs five fresh launches, 3+30 per operation and a 60-second idle sample.
# Loaded waits for the read-only loading frame before Escape. Compare
# alternates controls on one node, without the idle measurement.
# Desktop runs the separate window checks. See .orca/live/<id>/gp-<mode>.json.
[CmdletBinding()]
param(
  [ValidateSet('Smoke','Benchmark','Desktop','Compare','Loaded','Trace','Stress','Input','InputCheck','Paired','CrossCheck','Cross')][string]$Mode = 'Smoke',
  [string]$Distribution = 'D:\softwarePV\elasticsearch\elasticsearch-8.6.1',
  [ValidateRange(1024,64000)][int]$Port = 19325,
  [string]$Executable = "$PSScriptRoot\..\..\.orca\gpui-rc2\searchdbpad-gpui-probe.exe"
)
$ErrorActionPreference = 'Stop'
$project = (Resolve-Path -LiteralPath "$PSScriptRoot\..\..").Path
$exe = (Resolve-Path -LiteralPath $Executable).Path
if ([IO.Path]::GetFileName($Distribution.TrimEnd('\','/')) -ne 'elasticsearch-8.6.1') {
  throw 'Supply the root of the Elasticsearch 8.6.1 distribution.'
}
# Reuse the existing launcher without rewriting the second preview's test files.
# The copy lives exactly two levels below the project, preserving its root checks.
$source = Get-Content -LiteralPath "$project\tests\live\run-local-es.ps1" -Raw
$entry = "'tests\native-ui\run.cjs'"
if ([regex]::Matches($source,[regex]::Escape($entry)).Count -ne 1) {
  throw 'The isolated launcher changed. Verify the nativeui entry before running.'
}
$temp = New-Item -ItemType Directory -Path "$project\.orca\gp-launch-$([guid]::NewGuid().ToString('N'))"
$launcher = Join-Path $temp.FullName 'run-local-es.ps1'
$source.Replace($entry, "'tests\gpui\gp.cjs'") | Set-Content -LiteralPath $launcher -Encoding utf8NoBOM
$oldMode = $env:SDBP_GP_MODE
$oldExe = $env:SDBP_GP_EXE
try {
  $env:SDBP_GP_MODE = $Mode.ToLowerInvariant()
  $env:SDBP_GP_EXE = $exe
  & $launcher -Mode nativeui -Distribution $Distribution -Port $Port
} finally {
  $env:SDBP_GP_MODE = $oldMode
  $env:SDBP_GP_EXE = $oldExe
}
