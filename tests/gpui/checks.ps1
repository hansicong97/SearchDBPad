# PowerShell 7. Run locally with this project's Rust GNU cache and Node 22 on PATH.
# Desktop builds run separately via native/gpui-preview/windows.ps1.
[CmdletBinding()]
param()
$ErrorActionPreference='Stop'
$project=(Resolve-Path -LiteralPath "$PSScriptRoot\..\..").Path
$lab="$project\.orca\gpui-rc2"
$run=(New-Item -ItemType Directory -Path "$lab\checks-$([guid]::NewGuid().ToString('N'))").FullName
$out=(New-Item -ItemType Directory -Force -Path "$project\release\gpui-rc2\evidence\checks").FullName
$env:TEMP=(New-Item -ItemType Directory -Path "$run\tmp").FullName
$env:TMP=$env:TEMP
$env:RUSTUP_HOME="$project\.orca\phase1-rust\rustup"
$gnu="$env:RUSTUP_HOME\toolchains\stable-x86_64-pc-windows-gnu"
$env:CARGO_HOME="$project\.orca\phase2-tauri\cargo"
$env:CARGO_TARGET_DIR="$lab\out"
$env:Path="$gnu\bin;$gnu\lib\rustlib\x86_64-pc-windows-gnu\bin;$project\.orca\phase2-tauri\w64devkit\bin;$env:Path"
$env:CC='gcc'
$env:AR='ar'
$env:CARGO_BUILD_JOBS='10'
$env:CARGO_PROFILE_RELEASE_BUILD_OVERRIDE_OPT_LEVEL='0'
$env:CARGO_PROFILE_RELEASE_CODEGEN_UNITS='16'
$env:NO_COLOR='1'
$checks=[Collections.Generic.List[object]]::new()
function Invoke-CheckedStep([string]$Name,[string]$Exe,[string[]]$Options) {
  $path="$run\$Name.log"
  Write-Host "Checking $Name"
  $t=[datetime]::UtcNow
  & $Exe @Options *> $path
  $code=$LASTEXITCODE
  if($code -ne 0) {
    Get-Content -LiteralPath $path -Tail 20
    throw "$Name failed ($code). See $path"
  }
  $log=[IO.File]::ReadAllText($path) -replace '\x1b\[[0-9;]*m',''
  $row=[ordered]@{name=$Name;exitCode=$code;startedAt=$t.ToString('o')
    seconds=[math]::Round(([datetime]::UtcNow-$t).TotalSeconds,2)
    logSha256=(Get-FileHash -LiteralPath $path).Hash.ToLowerInvariant()}
  if ($Name.EndsWith('-tests')) {
    $pattern=switch($Exe){
      'node' {'(?m)^# pass (\d+)'}
        'cargo' {'test result: ok\. (\d+) passed; 0 failed'}
    }
    $passed=0
    foreach($m in [regex]::Matches($log,$pattern)){$passed+=[int]$m.Groups[1].Value}
    if (!$passed){throw "Could not verify test count in $path"}
    $row.passed=$passed
    Write-Host "Passed $passed"
  }
  $checks.Add($row)
}
function Write-CheckResult([string]$Name,[hashtable]$Details) {
  $report=[ordered]@{set=$Name;ok=$true;verifiedAt=[datetime]::UtcNow.ToString('o')
    details=$Details;checks=$checks.ToArray()}
  $report |ConvertTo-Json -Depth 7 | Set-Content -LiteralPath "$out\$Name.json" -Encoding utf8NoBOM
  Write-Host "PASS $Name ($($checks.Count) steps)"
  $checks.Clear()
}

Push-Location $project
try {
  Write-Host "Local logs $run"
  & {
    foreach($pkg in @('core','transport-default','transport','desktop')){
      $file=switch($pkg){
        'core' {'native/Cargo.toml'}
        'desktop' {'native/desktop/Cargo.toml'}
        default {'native/transport/Cargo.toml'}
      }
      $flags=@('--manifest-path',$file)
      if($pkg -ne 'transport-default'){
        Invoke-CheckedStep "$pkg-fmt" cargo (@('fmt')+$flags+@('--','--check'))
      }
      $flags+=@('--offline','--locked')
      if($pkg -eq 'transport'){$flags+='--all-features'}
      Invoke-CheckedStep "$pkg-tests" cargo (@('test')+$flags)
      Invoke-CheckedStep "$pkg-clippy" cargo (@('clippy')+$flags+@('--all-targets','--','-D','warnings'))
    }
    Invoke-CheckedStep 'accept-build' cargo @('build','--release','--locked','--offline','--manifest-path','native/desktop/Cargo.toml','--example','accept')
    Write-CheckResult 'native' @{compiler=(rustc -V);driverSha256=(Get-FileHash "$env:CARGO_TARGET_DIR\release\examples\accept.exe").Hash.ToLowerInvariant()}
  }
}finally{Pop-Location}
