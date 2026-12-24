# Repeat the complete four-process credentials scenario on a fresh local
# backend every time. Report every attempt, including failures. Never reuse
# a profile or retry an action inside an existing window.
[CmdletBinding()]
param(
  [ValidateRange(1,10)][int]$Count = 3,
  [ValidateRange(11000,62000)][int]$Port = 32820,
  [ValidateSet('es68','es7','es8','es9','os1','os2','solr8','solr9')][string]$Engine = 'es8'
)
$ErrorActionPreference = 'Stop'
$root=(Resolve-Path -LiteralPath "$PSScriptRoot\..\..").Path
$work="$root\.orca\gpui-rc2"
$ev="$root\release\gpui-rc2\evidence"
$base=(New-Item -ItemType Directory -Path "$work\repeat-$([guid]::NewGuid().ToString('N'))").FullName
$destination=(New-Item -ItemType Directory -Path "$ev\repeats" -Force).FullName
$probe=(Get-FileHash -LiteralPath "$work\searchdbpad-gpui-probe.exe").Hash.ToLowerInvariant()
$launcher=(Get-FileHash -LiteralPath "$PSScriptRoot\servers.ps1").Hash.ToLowerInvariant()
$results=[Collections.Generic.List[object]]::new()
$failures=0
Write-Host "Rehearsal $base"
foreach($i in 1..$Count) {
  $log="$base\$i.log"
  $start=[datetime]::UtcNow
  & pwsh -NoProfile -NonInteractive -File "$PSScriptRoot\servers.ps1" -Engine $Engine -Mode Credentials -Port ($Port+2*$i) *> $log
  $ok=($LASTEXITCODE -eq 0)
  $text=Get-Content -LiteralPath $log -Raw
  $id=[regex]::Match($text,'(?m)^Launching \w+ Credentials at http://127\.0\.0\.1:\d+(?:/solr)? for (sdbp-[a-f0-9]{32})\r?$').Groups[1].Value
  if(!$id -or $id -in @($results |ForEach-Object id)){throw 'No unique fixture ID'}
  $file="$work\runs\$id\report.json"
  if(!$text.Contains("Closed fixture $id")){throw 'Shutdown did not complete'}
  $result=[ordered]@{id=$id;ok=$ok;startedAt=$start.ToString('o');seconds=[math]::Round(([datetime]::UtcNow-$start).TotalSeconds,3)}
  if ($ok) {
    $data=Get-Content -LiteralPath $file -Raw | ConvertFrom-Json
    if(!$data.ok -or !$data.loopbackVerified -or !$data.terminatedOwnedProcesses -or $data.id -ne $id -or
       $data.mode -ne 'Credentials' -or $data.probeSha256 -ne $probe -or $data.harnessSha256 -ne $launcher -or
       $data.checks.Count -lt 10 -or !$data.clicks -or $data.screens.Count -ne 0){
      throw 'Wrong receipt'
    }
    $result.file="repeats/$id.json"
    $result.digest=(Get-FileHash -LiteralPath $file).Hash.ToLowerInvariant()
    Copy-Item -LiteralPath $file -Destination "$destination\$id.json"
  }else{
    $failures++
    $result.logSha256=(Get-FileHash -LiteralPath $log).Hash.ToLowerInvariant()
  }
  $results.Add($result)
  [ordered]@{engine=$Engine;count=$Count;probeSha256=$probe;failures=$failures;attempts=$results} |
    ConvertTo-Json -Depth 6 | Set-Content -LiteralPath "$base\attempts.json" -Encoding utf8NoBOM
  Write-Host "$i/$Count $id ok=$ok"
}
Copy-Item -LiteralPath "$base\attempts.json" -Destination "$destination\$Engine.json"
if($failures){throw "$failures of $Count credential trials failed. Inspect $base"}
