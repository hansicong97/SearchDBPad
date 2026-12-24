# PowerShell 7. A private, non-shipping build controls GPUI's initial logical
# scale and test window size. Uses GPU surfaces and Win32 messages, no OS changes.
[CmdletBinding()]
param(
  [Alias('Stage')][ValidateSet('Build','Run','All')][string]$LayoutAction='All',
  [ValidateSet(0,96,144)][int]$Dpi=0,
  [ValidateSet(0,1366,1920)][int]$Width=0,
  [ValidateSet('All','ES','Engines')][string]$Set='All'
)
$ErrorActionPreference='Stop'
$root=(Resolve-Path -LiteralPath "$PSScriptRoot\..\..").Path
$work="$root\.orca\gpui-rc2"
$dir=New-Item -ItemType Directory -Path "$work\layout" -Force
$exe="$dir\searchdbpad-gpui.exe"
$project="$root\native\gpui-preview"
function Set-LayoutAnchor([string]$File,[string]$Before,[string]$After) {
  $source=[IO.File]::ReadAllText($File)
  if ([regex]::Matches($source,[regex]::Escape($Before)).Count -ne 1) { throw "Unexpected input in $File" }
  [IO.File]::WriteAllText($File,$source.Replace($Before,$After))
}
if($LayoutAction -ne 'Run'){
  $env:RUSTUP_HOME="$root\.orca\phase1-rust\rustup"
  $gnu="$env:RUSTUP_HOME\toolchains\stable-x86_64-pc-windows-gnu"
  $env:CARGO_HOME="$root\.orca\phase2-tauri\cargo"
  $env:CARGO_TARGET_DIR="$work\out"
  $env:Path="$gnu\bin;$gnu\lib\rustlib\x86_64-pc-windows-gnu\bin;$root\.orca\phase2-tauri\w64devkit\bin;$env:Path"
  $env:CC='gcc'
  $env:AR='ar'
  $env:CARGO_BUILD_JOBS='10'
  $env:CARGO_PROFILE_RELEASE_BUILD_OVERRIDE_OPT_LEVEL='0'
  $env:CARGO_PROFILE_RELEASE_CODEGEN_UNITS='16'
  . "$project\shaders.ps1" -Destination "$work\shaders"
  $overlay=& "$project\parallel.ps1" -RootPath $root -PlatformOnly
  # Require the driver to specify a scale. Do not make a standalone package.
  $fixture=@'
let actual_dpi = unsafe { GetDpiForWindow(hwnd) };
            assert!(actual_dpi > 0);
            let monitor_dpi = match std::env::var("SDBP_TEST_LAYOUT_DPI").as_deref() {
                Ok("96") => 96.0_f32,
                Ok("144") => 144.0_f32,
                _ => panic!("Use the isolated scale test launcher"),
            };
'@
  Set-LayoutAnchor "$overlay\gpui_platform_windows-0.3.0\src\window.rs" 'let monitor_dpi = unsafe { GetDpiForWindow(hwnd) } as f32;' $fixture
  # Windows normally caps tracking to the local monitor. Capture the full
  # client surface even when part of the test window is outside its bounds.
  Set-LayoutAnchor "$overlay\gpui_platform_windows-0.3.0\src\events.rs" 'let minmax_info = &mut *(lparam.0 as *mut MINMAXINFO);' @'
let minmax_info = &mut *(lparam.0 as *mut MINMAXINFO);
            minmax_info.ptMaxTrackSize.x = minmax_info.ptMaxTrackSize.x.max(3200);
            minmax_info.ptMaxTrackSize.y = minmax_info.ptMaxTrackSize.y.max(1900);
'@
  Set-LayoutAnchor "$overlay\Cargo.toml" '[package]' @'
[package]
autobins = false
'@
  Add-Content -LiteralPath "$overlay\Cargo.toml" -Value @'

[[bin]]
name = "gpui-layout-fixture"
path = "src/main.rs"
'@
  Push-Location $overlay
  try{
    & cargo build --release --bin gpui-layout-fixture --locked --offline
    if($LASTEXITCODE){throw 'Build failed'}
    Copy-Item -LiteralPath "$env:CARGO_TARGET_DIR\release\gpui-layout-fixture.exe" -Destination $exe
    & node "$PSScriptRoot\scale.cjs" --built
    if($LASTEXITCODE){throw 'Missing build proof'}
  }finally{Pop-Location}
}
if($LayoutAction -eq 'Build'){return}
foreach ($d in @(144,96)) {
  if ($Dpi -and $Dpi -ne $d){continue}
  foreach ($w in @(1920,1366)){
    if ($Width -and $Width -ne $w){continue}
    foreach($group in 'ES','Engines'){
      if ($Set -notin 'All',$group){continue}
      $options=@()
      if($group -eq 'Engines'){$options+='--engines'}
      $log="$dir\$($d)x$w-$group-$([guid]::NewGuid().ToString('N')).log"
      Write-Host "Test GPUI scale $d DPI, width $w ($group), $log"
      & node "$PSScriptRoot\package-smoke.cjs" "--layout=$($d)x$w" @options $exe > $log
      if ($LASTEXITCODE){ throw "Failed layout $d $w $group" }
      & node "$PSScriptRoot\scale.cjs" --capture $log
      if ($LASTEXITCODE){throw 'Incomplete capture'}
    }
  }
}
if (!$Dpi -and !$Width -and $Set -eq 'All') {
  & node "$PSScriptRoot\scale.cjs" --verify
  if ($LASTEXITCODE){throw 'Layout proof incomplete'}
}
