#requires -Version 7.0
# Smoke the real npm scripts in new user directories. Only the test process
# tree may be closed. No keyboard input, clipboard or live connection.
[CmdletBinding()]
param([Parameter(Mandatory)][ValidatePattern('^[a-f0-9]{32}$')][string]$CheckId)
$ErrorActionPreference='Stop'
$repo=(Resolve-Path -LiteralPath "$PSScriptRoot\..\..").Path
$base="$repo\release\windows-check\$CheckId"
$meta=Get-Content -Raw -LiteralPath "$base\distribution.json"|ConvertFrom-Json
$native="$repo\.orca\windows\out\release\searchdbpad-gpui.exe"
$node=(Get-Command node.exe -CommandType Application | Select-Object -First 1).Source
$npm=(Resolve-Path -LiteralPath "$(Split-Path -Parent $node)\node_modules\npm\bin\npm-cli.js").Path
$work=(New-Item -ItemType Directory -Path "$repo\.orca\windows\entry-$([guid]::NewGuid().ToString('N'))").FullName
$evidence="$base\evidence\entry"
Write-Host "Workspace $work"
function Get-EntryDigest([string]$File){(Get-FileHash -LiteralPath $File).Hash.ToLowerInvariant()}
if ((Get-EntryDigest $native) -cne $meta.files.'win-unpacked/searchdbpad-gpui.exe' -or
    (Get-EntryDigest "$base\searchdbpad-gpui.exe") -cne (Get-EntryDigest $native)){throw 'Build and distribution differ'}
Add-Type -AssemblyName System.Drawing
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class EntryWindow {
    [StructLayout(LayoutKind.Sequential)] public struct Rect { public int x,y,right,bottom; }
    [DllImport("user32")] public static extern bool GetClientRect(IntPtr hwnd, out Rect rect);
    [DllImport("user32")] public static extern uint GetWindowThreadProcessId(IntPtr h,out uint pid);
    [DllImport("user32")] public static extern uint GetDpiForWindow(IntPtr hwnd);
    [DllImport("user32")] public static extern bool PrintWindow(IntPtr hwnd, IntPtr dc, int flags);
    [DllImport("user32")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr id);
}
'@
function Test-EntryOwnership($Child,$Session){
  if(!$Child -or $Session.HasExited -or $Child.HasExited){return $false}
  $p=$Child
  for($depth=0;$depth -lt 16 -and $p;$depth++){
    if($p.Id -eq $Session.Id){return $true}
    if($p.StartTime -lt $Session.StartTime){break}
    $p=$p.Parent
  }
  return $false
}
function Test-EntryCommand([string]$Command,[string]$Label){
  $expected=$native
  $digest=Get-EntryDigest $expected
  $folder=(New-Item -ItemType Directory -Path "$work\$Label").FullName
  $info=[Diagnostics.ProcessStartInfo]::new($node)
  $info.WorkingDirectory=$repo
  $info.CreateNoWindow=$true
  $info.UseShellExecute=$false
  $info.RedirectStandardOutput=$true
  $info.RedirectStandardError=$true
  $info.ArgumentList.Add($npm)
  if($Command -ne 'start'){$info.ArgumentList.Add('run')}
  $info.ArgumentList.Add($Command)
  foreach($key in @($info.Environment.Keys)){
    if($key -match '^(SDBP_|GPUI_|npm_config_)'){[void]$info.Environment.Remove($key)}
  }
  $info.Environment['USERPROFILE']=$folder
  foreach($key in 'APPDATA','LOCALAPPDATA','TEMP','npm_config_cache'){
    $info.Environment[$key]=(New-Item -ItemType Directory -Path "$folder\$key").FullName
  }
  $info.Environment['TMP']=$info.Environment['TEMP']
  $info.Environment['npm_config_offline']='true'
  $info.Environment['npm_config_update_notifier']='false'
  $info.Environment['CARGO_NET_OFFLINE']='true'
  $info.Environment['HOME']=$folder
  $token=[guid]::NewGuid().ToString('N')
  $stamps=@("$folder\APPDATA\searchdbpad","$folder\LOCALAPPDATA\SearchDBPad.Tauri")
  foreach($stamp in $stamps){
    [void](New-Item -ItemType Directory -Path $stamp)
    [IO.File]::WriteAllText("$stamp\untouched.test",$token)
  }
  $session=[Diagnostics.Process]::Start($info)
  try{
    $stderr=$session.StandardError.ReadToEndAsync()
    $stdout=$session.StandardOutput.ReadToEndAsync()
    $until=[DateTime]::UtcNow.AddSeconds(100)
    $app=$null
    do {
      Start-Sleep -Milliseconds 250
      if($session.HasExited){throw "Premature exit from $Command ($($session.ExitCode))"}
      foreach($candidate in (Get-Process -Name 'searchdbpad-gpui' -ErrorAction SilentlyContinue)){
        if(!$candidate.MainWindowHandle -or !(Test-EntryOwnership $candidate $session)){continue}
        if($candidate.Path -ne $expected){throw 'Unexpected client launched'}
        $app=$candidate
        break
      }
    }while(!$app -and [DateTime]::UtcNow -lt $until)
    if(!$app){throw 'No owned main window'}
    Start-Sleep -Milliseconds 1400
    $app.Refresh()
    $handle=$app.MainWindowHandle
    $owner=0u
    [void][EntryWindow]::GetWindowThreadProcessId($handle,[ref]$owner)
    if(!$handle -or $owner -ne $app.Id -or !$app.Responding -or !(Test-EntryOwnership $app $session)){throw 'Window unavailable'}
    $prior=[EntryWindow]::SetThreadDpiAwarenessContext(-4)
    try {
      $rect=New-Object EntryWindow+Rect
      $dpi=[EntryWindow]::GetDpiForWindow($handle)
      if(!$dpi -or ![EntryWindow]::GetClientRect($handle,[ref]$rect) -or $rect.right -lt 600 -or $rect.bottom -lt 360){throw 'Window too small'}
      $bmp=[Drawing.Bitmap]::new($rect.right,$rect.bottom)
      try{
        $g=[Drawing.Graphics]::FromImage($bmp)
        $dc=$g.GetHdc()
        try{if(![EntryWindow]::PrintWindow($handle,$dc,3)){throw 'Capture failed'}}
        finally{$g.ReleaseHdc($dc);$g.Dispose()}
        $colors=@{}
        for($x=5;$x -lt $rect.right;$x+=13){
          for($y=5;$y -lt $rect.bottom;$y+=11){$colors[$bmp.GetPixel($x,$y).ToArgb()]=$true}
        }
        if($colors.Count -lt 12){throw 'No rendered content'}
        $bmp.Save("$work\$Label.png",[Drawing.Imaging.ImageFormat]::Png)
      }finally{$bmp.Dispose()}
    }finally{if($prior -ne [intptr]::Zero){[void][EntryWindow]::SetThreadDpiAwarenessContext($prior)}}
    if(!(Test-EntryOwnership $app $session) -or $app.MainWindowHandle -ne $handle -or !$app.CloseMainWindow()){throw 'Main window close failed'}
    if(!$app.WaitForExit(12000) -or $app.ExitCode -ne 0 -or !$session.WaitForExit(14000) -or $session.ExitCode -ne 0){throw 'Unexpected client exit'}
    if((Get-EntryDigest $expected) -cne $digest){throw 'Entry program changed'}
    if(!(Test-Path -LiteralPath "$folder\LOCALAPPDATA\SearchDBPad.Native")){throw 'Missing isolated native store'}
      if(!$stdout.GetAwaiter().GetResult().Contains("Starting SearchDBPad Native $($meta.version)")){throw 'Missing launch receipt'}
    foreach($stamp in $stamps){
      if([IO.File]::ReadAllText("$stamp\untouched.test") -cne $token -or @(Get-ChildItem -LiteralPath $stamp -Force).Count -ne 1){throw 'Isolated legacy marker changed'}
    }
    $count=[regex]::Matches($stderr.GetAwaiter().GetResult(),'libpng warning: iCCP: known incorrect sRGB profile').Count
    Write-Host "PASS $Command $($app.ProcessName) $($rect.right)x$($rect.bottom) closed"
    [ordered]@{command=$Command;exe=[IO.Path]::GetFileName($expected);sha256=$digest;exit=0;responsive=$true;profileVerified=$true
      untouched=$true;file="$Label.png";image=(Get-EntryDigest "$work\$Label.png");width=$rect.right;height=$rect.bottom;dpi=$dpi;pngWarnings=$count}
  }finally{
    if(!$session.HasExited){$session.Kill($true);[void]$session.WaitForExit(8000)}
    $session.Dispose()
  }
}
$rows=@(
  Test-EntryCommand 'start' 'start'
  Test-EntryCommand 'dev' 'dev'
)
[void](New-Item -ItemType Directory -Path $evidence)
foreach($row in $rows){Copy-Item -LiteralPath "$work\$($row.file)" -Destination $evidence}
[ordered]@{version=$meta.version;checkedAt=[datetime]::UtcNow.ToString('o')
  scripts=(Get-EntryDigest "$repo\package.json");launcher=(Get-EntryDigest "$repo\SearchDBPad.ps1")
  harness=(Get-EntryDigest $PSCommandPath);windows=$rows}|
  ConvertTo-Json -Depth 6|Set-Content -LiteralPath "$evidence\result.json" -Encoding utf8NoBOM
