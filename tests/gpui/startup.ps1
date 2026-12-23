# Run serially. No other test, build or benchmark should use the desktop or
# the isolated launcher port while this PowerShell 7 session is measuring.
param(
    [ValidateSet('All','RegularUI','Compare','Cancellation')][string]$Set = 'Cancellation',
    [string]$Distribution = 'D:\softwarePV\elasticsearch\elasticsearch-8.6.1',
    [ValidateRange(1024,64000)][int]$Port = 19325
)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path "$PSScriptRoot\..\..").Path
$folder = if ($Set -eq 'Cancellation') { 'gpui-cancel' } else { 'gpui-startup' }
$base = "$root\.orca\$folder"
if ($env:GPUI_DISABLE_DIRECT_COMPOSITION -or $env:SDBP_GP_SERIAL_DEVICE) {
    throw 'Remove startup overrides from the benchmark shell'
}
$steps = @()
if ($Set -ne 'Compare') { $steps += 'Desktop','InputCheck','MockES','MockEngines' }
if ($Set -eq 'Cancellation') {
    $steps += 'AltDesktop','AltInputCheck','AltMockES','AltMockEngines',
              'AltStress','Stress','AltStress2','AltBenchmark','AltStress3'
} elseif ($Set -ne 'RegularUI') {
    $steps += 'AltDesktop','AltInputCheck','AltMockES','AltMockEngines',
              'Benchmark','AltBenchmark','Stress','AltStress','AltBenchmark2','Benchmark2'
}
foreach ($step in $steps) {
    $variant = if ($step.StartsWith('Alt')) { '\parallel' } else { '' }
    $mode = ($step -replace '^Alt','') -replace '[0-9]+$',''
    $app = "$root\release\$folder$variant\searchdbpad-gpui.exe"
    $exe = "$base$variant\searchdbpad-gpui-probe.exe"
    $log = "$base\$step.log"
    Write-Host "Starting $step"
    switch ($mode) {
        'MockES' { node "$PSScriptRoot\package-smoke.cjs" $app *> $log }
        'MockEngines' { node "$PSScriptRoot\package-smoke.cjs" --engines $app *> $log }
        default {
            pwsh -NoProfile -File "$PSScriptRoot\gp.ps1" -Mode $mode -Executable $exe -Distribution $Distribution -Port $Port *> $log
        }
    }
    $code = $LASTEXITCODE
    Get-Content -LiteralPath $log -Tail 4
    if ($code -or (Select-String -LiteralPath $log -Pattern '^CHECK ' -Quiet)) {
        throw "Inspect $log ($code)"
    }
}
