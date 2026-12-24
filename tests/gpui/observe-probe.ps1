# Additional balanced crossover. No changes to the primary three batches.
[CmdletBinding()]
param(
  [ValidateRange(11000,62000)][int]$Port=38030,
  [string]$Distribution='D:\softwarePV\elasticsearch\elasticsearch-8.6.1',
  [switch]$Pilot
)
$ErrorActionPreference='Stop'
$project=(Resolve-Path -LiteralPath "$PSScriptRoot\..\..").Path
$cache="$project\.orca\gpui-rc2"
if([IO.Path]::GetFileName($Distribution.TrimEnd('\','/')) -ne 'elasticsearch-8.6.1'){throw 'Need ES 8.6.1'}
$temp=New-Item -ItemType Directory -Path "$project\.orca\gp-observe-$([guid]::NewGuid().ToString('N'))"
$source=Get-Content -LiteralPath "$project\tests\live\run-local-es.ps1" -Raw
$entry="'tests\native-ui\run.cjs'"
if([regex]::Matches($source,[regex]::Escape($entry)).Count -ne 1){throw 'Native launcher changed'}
$launcher="$temp\run-local-es.ps1"
$source.Replace($entry,"'tests\gpui\observe-probe.cjs'")|Set-Content -LiteralPath $launcher -Encoding utf8NoBOM
$oldMode=$env:SDBP_GP_MODE
$oldExe=$env:SDBP_GP_EXE
$label=if($Pilot){'ObservePilot'}else{'Observe'}
try{
  $env:SDBP_GP_MODE=if($Pilot){'crosscheck'}else{'cross'}
  $env:SDBP_GP_EXE="$cache\searchdbpad-gpui-probe.exe"
  if(Test-Path -LiteralPath "$cache\$label.log"){Copy-Item -LiteralPath "$cache\$label.log" -Destination "$temp\previous.log"}
  & $launcher -Mode nativeui -Distribution $Distribution -Port $Port *> "$cache\$label.log"
  if($LASTEXITCODE){throw 'Observer run failed'}
  $flags=@('--verify')
  if($Pilot){$flags+='--pilot'}
  & node "$PSScriptRoot\observe-probe.cjs" @flags
  if($LASTEXITCODE){throw 'Verify every event timestamp before use'}
}catch{
  Get-Content -LiteralPath "$cache\$label.log" -Tail 8
  throw
}finally{
  $env:SDBP_GP_MODE=$oldMode
  $env:SDBP_GP_EXE=$oldExe
}
