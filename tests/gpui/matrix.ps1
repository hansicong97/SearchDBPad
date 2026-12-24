# Windows PowerShell 7, Node 22. Serial by default to keep measurements and
# process ownership unambiguous. No download, existing-cluster or user mode.
[CmdletBinding()]
param(
  [ValidateSet('All','Service','Window','Production')][string]$Set='All',
  [ValidateRange(11000,62000)][int]$Port=31210,
  [string]$Engines='es62,es63,es66,es68,es7,es8,es9,os1,os2,solr8,solr9',
  [string]$Modes='',
  [string]$ElasticRoot='D:\softwarePV\elasticsearch',
  [string]$Java8='C:\DevelopmentKit\java\jdk8u345-b01',
  [string]$Java17='C:\DevelopmentKit\java\jdk-17.0.2',
  [switch]$WithCloud,
  [switch]$Plan
)
$ErrorActionPreference='Stop'
$project=(Resolve-Path -LiteralPath "$PSScriptRoot\..\..").Path
$work="$project\.orca\gpui-rc2"
$evidence="$project\release\gpui-rc2\evidence\live"
$all='es62','es63','es66','es68','es7','es8','es9','os1','os2','solr8','solr9'
$service='Verify','Auth','Transfer','Shards'
$window='Workbench','Credentials','Operations','Tls'
$selected=@($Engines.Split(',')|ForEach-Object {$_.Trim()}|Select-Object -Unique)
$allowed=@()
if($Set -in 'All','Service'){$allowed+=$service}
if($Set -in 'All','Window'){$allowed+=$window}
if($Set -in 'All','Production'){$allowed+='Production'}
$requested=if($Modes){@($Modes.Split(',')|ForEach-Object {$_.Trim()}|Select-Object -Unique)}else{$allowed}
if ($selected|Where-Object {$_ -cnotin $all}){throw 'Unknown engine id'}
if ($requested|Where-Object {$_ -cnotin $allowed}){throw 'Unknown or out-of-scope mode'}
$queue=@(foreach($engine in $selected) {
  foreach($mode in $requested) {
    if ($mode -in 'Auth','Credentials' -and $engine -in 'es62','es63','es66'){continue}
    if ($mode -eq 'Tls' -and $engine -notin 'es8','os2'){continue}
    if ($mode -in 'Shards','Operations' -and $engine -like 'solr*'){continue}
    [ordered]@{engine=$engine;mode=$mode;port=$Port;cloud=$false}
    $Port+=2
    if ($WithCloud -and $engine -like 'solr*' -and $mode -in 'Verify','Transfer','Workbench','Production'){
      [ordered]@{engine=$engine;mode=$mode;port=$Port;cloud=$true}
      $Port+=2
    }
  }
})
if(!$queue.Count){throw 'No tests selected'}
if($Plan){$queue|ConvertTo-Json;return}
if ($requested|Where-Object {$_ -in $window -or $_ -eq 'Production'}) {
  $node=& node -p 'process.versions.node.split(".")[0]'
  if($LASTEXITCODE -or [int]$node -lt 22){throw 'Select Node 22 or later for the Window suite'}
}
$run=New-Item -ItemType Directory -Path "$work\matrix-$([guid]::NewGuid().ToString('N'))"
$results=[Collections.Generic.List[object]]::new()
$failures=0
Write-Host "Matrix $($queue.Count) in $run"
foreach($check in $queue) {
  $folder=if($check.cloud){"$($check.engine)-cloud"}else{$check.engine}
  $name="$folder-$($check.mode)"
  $flags=@()
  if($check.cloud){$flags+='-Cloud'}
  $log="$run\$name.log"
  $tag="[$($results.Count+1)/$($queue.Count)] $name"
  $t0=[datetime]::UtcNow
  Write-Host "Starting $tag"
  try {
    & pwsh -NoProfile -NonInteractive -File "$PSScriptRoot\servers.ps1" -Engine $check.engine -Mode $check.mode -Port $check.port -ElasticRoot $ElasticRoot -Java8 $Java8 -Java17 $Java17 @flags *> $log
    if($LASTEXITCODE){throw "Exit $LASTEXITCODE"}
    $file="$evidence\$folder\$($check.mode).json"
    $result=Get-Content -LiteralPath $file -Raw |ConvertFrom-Json
    $verified=([datetime]$result.verifiedAt).ToUniversalTime()
    if(!$result.ok -or !$result.terminatedOwnedProcesses -or !$result.loopbackVerified -or $verified -lt $t0){throw 'No fresh verified evidence'}
    $check.ok=$true
    $check.id=if($result.id){$result.id}else{$result.identity}
    $check.digest=(Get-FileHash -LiteralPath $file).Hash.ToLowerInvariant()
    $check.checks=$result.checks.Count
    Write-Host "PASS $tag ($($check.checks) checks)"
  }catch{
    $failures++
    $check.ok=$false
    Write-Host "FAIL $tag. Inspect $log"
  }
  $check.seconds=[math]::Round(([datetime]::UtcNow-$t0).TotalSeconds,2)
  $results.Add($check)
  [ordered]@{set=$Set;scheduled=$queue.Count;failures=$failures;results=$results} |
    ConvertTo-Json -Depth 6 | Set-Content -LiteralPath "$run\summary.json" -Encoding utf8NoBOM
}
if($failures){throw "$failures acceptance failures in $run"}
