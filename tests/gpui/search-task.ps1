# PowerShell 7. Reuse the ES 8 launcher, including its port, cluster identity
# and process-handle checks. No start/stop by externally supplied process id.
[CmdletBinding()]
param(
  [ValidateRange(11000,62000)][int]$Port=30450,
  [string]$Distribution='D:\softwarePV\elasticsearch\elasticsearch-8.6.1',
  [switch]$UseParallel
)
$ErrorActionPreference='Stop'
$project=(Resolve-Path -LiteralPath "$PSScriptRoot\..\..").Path
if([IO.Path]::GetFileName($Distribution.TrimEnd('\','/')) -ne 'elasticsearch-8.6.1'){throw 'Need ES 8.6.1'}
$temp=New-Item -ItemType Directory -Path "$project\.orca\search-task-$([guid]::NewGuid().ToString('N'))"
$original=Get-Content -LiteralPath "$project\tests\live\run-local-es.ps1" -Raw
$anchor="'tests\native-ui\run.cjs'"
if([regex]::Matches($original,[regex]::Escape($anchor)).Count -ne 1){throw 'Native test launcher changed'}
$launcher="$temp\run-local-es.ps1"
$original.Replace($anchor,"'tests\gpui\search-task.cjs'") |Set-Content -LiteralPath $launcher -Encoding utf8NoBOM
$prior=$env:SDBP_SEARCH_TASK
try{
  $env:SDBP_SEARCH_TASK=if($UseParallel){'parallel'}else{'stock'}
  & $launcher -Mode nativeui -Distribution $Distribution -Port $Port *> "$temp\run.log"
  if($LASTEXITCODE){throw 'Search task fixture failure'}
  $text=Get-Content -LiteralPath "$temp\run.log" -Raw
  $match=[regex]::Match($text,'(?m)^STOP 8\.6\.1 run=(sdbp-[a-f0-9]{32})\r?$')
  if(!$match.Success){throw 'Missing fixture shutdown'}
  $id=$match.Groups[1].Value
  $folder="$project\.orca\live\$id"
  $summary=Get-Content -LiteralPath "$folder\search-task.json" -Encoding utf8 -Raw |ConvertFrom-Json
  if(!$summary.ok -or $summary.id -cne $id -or $summary.variant -cne $env:SDBP_SEARCH_TASK){throw 'Unexpected release run'}
  & node "$PSScriptRoot\search-task.cjs" --publish $id $env:SDBP_SEARCH_TASK
  if($LASTEXITCODE){throw 'Search task evidence validation failed'}
  Get-Content -LiteralPath "$temp\run.log" -Tail 16
}catch{
  Write-Host "Search task log $temp\run.log"
  Get-Content -LiteralPath "$temp\run.log" -Tail 16
  throw
}finally{$env:SDBP_SEARCH_TASK=$prior}
