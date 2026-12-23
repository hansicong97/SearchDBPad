# Collect a single target process tree. PrivateMemorySize64 is private commit,
# not private working set. Shared pages in WS can be counted multiple times.
[CmdletBinding()]
param([Parameter(Mandatory)][ValidateRange(1,2147483647)][int]$RootPid)
$ErrorActionPreference = 'Stop'
$stamp = [DateTimeOffset]::UtcNow
$root = Get-Process -Id $RootPid
$snapshot = @(Get-Process | ForEach-Object {
  $parentId = $_.Parent.Id
  if ($parentId -or $_.Id -eq $RootPid) {
    [pscustomobject]@{ ProcessId = $_.Id; ParentProcessId = $parentId; Name = $_.Name + '.exe'
      WorkingSetSize = $_.WorkingSet64; PrivatePageCount = $_.PrivateMemorySize64 }
  }
})
function Read-Children($item) {
  $item
  foreach ($child in $snapshot) {
    if ($child.ParentProcessId -eq $item.ProcessId) {
      Read-Children $child
    }
  }
}
$tree = @(Read-Children ($snapshot | Where-Object ProcessId -eq $RootPid))
$gpuAvailable = $false
try {
  $gpu = @(Get-CimInstance Win32_PerfFormattedData_GPUPerformanceCounters_GPUProcessMemory)
  $gpuAvailable = $gpu.Count -gt 0
} catch {
  $gpu = @()
}
$rows = @(foreach ($item in $tree) {
  $devices = @($gpu | Where-Object Name -like "pid_$($item.ProcessId)_*")
  [ordered]@{
    pid = $item.ProcessId
    name = $item.Name
    parent = $item.ParentProcessId
    workingSetBytes = [long]$item.WorkingSetSize
    privateBytes = [long]$item.PrivatePageCount
    dedicatedGpuBytes = if ($devices.Count) { [long]($devices | Measure-Object DedicatedUsage -Sum).Sum }
    sharedGpuBytes = if ($devices.Count) { [long]($devices | Measure-Object SharedUsage -Sum).Sum }
    adapters = @($devices | ForEach-Object Name)
  }
})
$totals = [ordered]@{}
foreach ($key in 'workingSetBytes','privateBytes','dedicatedGpuBytes','sharedGpuBytes') {
  $samples = @($rows | ForEach-Object { if ($null -ne $_[$key]) { $_[$key] } })
  $totals[$key] = if ($samples.Count) { [long]($samples | Measure-Object -Sum).Sum }
}
if ($root.HasExited) { throw 'Application exited during snapshot' }
[ordered]@{
  time = $stamp.ToString('o')
  gpuCounterAvailable = $gpuAvailable
  processes = $rows
  totals = $totals
} | ConvertTo-Json -Depth 6 -Compress
