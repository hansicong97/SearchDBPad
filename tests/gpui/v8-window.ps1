param([ValidatePattern('^[a-z0-9_-]+$')][string]$Theme='light',[int]$Width=1366,[string]$Steps='home',
      [ValidateSet('normal','solr8','solr-lower','solr-partial','solr-omitted','first-timeout','third-timeout','early','shard-failure','second-denied','queue-denied','panel-denied','second-missing','overflow','empty-stats','missing-source','slow','late-schema','late-mapping')]
      [string]$Scenario='normal',
      [switch]$IsolatedOutput,[switch]$Empty)
$ErrorActionPreference='Stop'
$repo=(Resolve-Path -LiteralPath "$PSScriptRoot\..\..").Path
$scratch=Join-Path $repo '.orca'
$bin=Join-Path $scratch 'windows\out\release'
$leaf="v8-$([guid]::NewGuid().ToString('N'))"
$dir=Join-Path $scratch $leaf
function Assert-V8Directory([string]$Path) {
 for($p=$Path;$p;$p=[IO.Path]::GetDirectoryName($p)){
  $item=Get-Item -LiteralPath $p -Force
  if(!$item.PSIsContainer -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)){throw 'Unsafe fixture path'}
 }
 if((Resolve-Path -LiteralPath $Path).Path -cne $Path){throw 'Unexpected fixture directory'}
}
$prior=@{}
foreach($key in 'LOCALAPPDATA','APPDATA','TEMP','TMP','SDBP_TEST_PATH','SDBP_BROWSE_SCENARIO'){
 $prior[$key]=[Environment]::GetEnvironmentVariable($key)
}
$app=$mock=$null
$complete=$false
Assert-V8Directory $scratch
$outputRoot=$scratch
if($IsolatedOutput){
 $outputRoot=(New-Item -ItemType Directory -Path "$scratch\$leaf-evidence").FullName
 Assert-V8Directory $outputRoot
 Write-Host "V8 evidence $outputRoot"
}
[void](New-Item -ItemType Directory -Path $dir)
try {
Assert-V8Directory $dir
foreach($key in $prior.Keys){[Environment]::SetEnvironmentVariable($key,$dir)}
$env:SDBP_BROWSE_SCENARIO=$Scenario
[IO.File]::WriteAllText("$dir\requests",'')
Add-Type -AssemblyName System.Drawing
Add-Type @'
using System;
using System.Runtime.InteropServices;
public class V8 {
 [StructLayout(LayoutKind.Sequential)] public struct Rect {public int x,y,r,b;}
 [DllImport("user32")] public static extern uint GetDpiForWindow(IntPtr h);
 [DllImport("user32")] public static extern bool GetClientRect(IntPtr h,out Rect rect);
 [DllImport("user32")] public static extern bool GetWindowRect(IntPtr h,out Rect rect);
 [DllImport("user32")] public static extern bool PrintWindow(IntPtr h, IntPtr dc, int flags);
 [DllImport("user32")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr id);
 [DllImport("user32")] public static extern bool SetWindowPos(IntPtr h,IntPtr insert,int x,int y,int w,int height,int flags);
 [DllImport("user32",CharSet=CharSet.Unicode)] public static extern bool PostMessage(IntPtr h,int msg,int key,int param);
 [DllImport("user32")] public static extern uint GetWindowThreadProcessId(IntPtr h,out uint pid);
}
'@
[void][V8]::SetThreadDpiAwarenessContext(-4)
$mock=Start-Process node.exe -WorkingDirectory $repo -ArgumentList 'tests/gpui/v8-mock.cjs' -WindowStyle Hidden -PassThru -RedirectStandardError "$dir/mock.err.txt"
for($i=0;$i -lt 60 -and !(Test-Path "$dir/port");$i++){Start-Sleep -Milliseconds 100}
$port=Get-Content "$dir/port"
if(!$Empty){
 & "$bin/examples/v8-fixture.exe" "$dir/SearchDBPad.Native" $port $Theme
 if($LASTEXITCODE){throw 'fixture failed'}
}
$app=Start-Process "$bin/searchdbpad-gpui.exe" -PassThru -RedirectStandardError "$dir/err.txt"
for($i=0;$i -lt 120 -and !$app.MainWindowHandle;$i++){Start-Sleep -Milliseconds 100;$app.Refresh()}
Start-Sleep -Milliseconds 1800
$app.Refresh();$h=$app.MainWindowHandle
function Assert-Window {
 $owner=0u
 [void][V8]::GetWindowThreadProcessId($h,[ref]$owner)
 if(!$h -or $app.HasExited -or $owner -ne $app.Id){throw "window not owned $h $owner $($app.Id) $($app.ExitCode)"}
}
Assert-Window
$scale=[V8]::GetDpiForWindow($h)/96.0
$c=New-Object V8+Rect
$r=New-Object V8+Rect
[void][V8]::GetWindowRect($h,[ref]$r)
[void][V8]::GetClientRect($h,[ref]$c)
[void][V8]::SetWindowPos($h,0,0,0,([int]($Width*$scale)+$r.r-$r.x-$c.r),([int](768*$scale)+$r.b-$r.y-$c.b),20)
Start-Sleep -Milliseconds 900
[void][V8]::GetClientRect($h,[ref]$c)
"$dir $($c.r)x$($c.b)"
foreach($step in $Steps.Split(';')){
 Assert-Window
 if($step -match '^(\d+),(\d+)$'){
 $xy=([int]($scale*[int]$Matches[2]) -shl 16)+[int]($scale*[int]$Matches[1])
 foreach($m in 512,513,514){[void][V8]::PostMessage($h,$m,[int]($m -eq 513),$xy);Start-Sleep -Milliseconds 55}
 Start-Sleep -Milliseconds 390
 }elseif($step -match '^move(\d+),(\d+)$'){
 $xy=([int]($scale*[int]$Matches[2]) -shl 16)+[int]($scale*[int]$Matches[1])
 [void][V8]::PostMessage($h,512,0,$xy)
 Start-Sleep -Milliseconds 370
 }elseif($step -match '^([rd])(\d+),(\d+)$'){
 $xy=([int]($scale*[int]$Matches[3]) -shl 16)+[int]($scale*[int]$Matches[2])
 $right=$Matches[1] -eq 'r'
 $messages=if($right){512,516,517}else{512,513,514,515,514}
 foreach($m in $messages){
  $button=if($m -eq 516){2}elseif($m -in 513,515){1}else{0}
  [void][V8]::PostMessage($h,$m,$button,$xy)
  Start-Sleep -Milliseconds 35
 }
 Start-Sleep -Milliseconds 360
 }elseif($step -match '^drag(\d+),(\d+),(\d+),(\d+)$'){
 $x=[int]($scale*[int]$Matches[1]);$y=[int]($scale*[int]$Matches[2])
 $nx=[int]($scale*[int]$Matches[3]);$ny=[int]($scale*[int]$Matches[4])
 [void][V8]::PostMessage($h,513,1,(($y -shl 16)+$x))
 for($i=1;$i -le 8;$i++){
  Start-Sleep -Milliseconds 45
  $at=([int]($y+($ny-$y)*$i/8) -shl 16)+[int]($x+($nx-$x)*$i/8)
  [void][V8]::PostMessage($h,512,1,$at)
 }
 [void][V8]::PostMessage($h,514,0,$at)
 Start-Sleep -Milliseconds 300
 }elseif($step -eq 'request-close'){
 [void][V8]::PostMessage($h,16,0,0)
 Start-Sleep -Milliseconds 480
 }elseif($step -match '^key(8|9|13|27|32|35|36|37|38|39|40|113)$'){
 [void][V8]::PostMessage($h,256,[int]$Matches[1],1)
 [void][V8]::PostMessage($h,257,[int]$Matches[1],1)
 Start-Sleep -Milliseconds 260
 }elseif($step -match '^erase([1-9]|[12][0-9]|30)$'){
 $count=[int]$Matches[1]
 foreach($key in @(35)+(@(8)*$count)){
  [void][V8]::PostMessage($h,256,$key,1)
  [void][V8]::PostMessage($h,257,$key,1)
  Start-Sleep -Milliseconds 55
 }
 Start-Sleep -Milliseconds 150
 }elseif($step.StartsWith('=')){
 foreach($ch in $step.Substring(1).Replace('{port}',[string]$port).ToCharArray()){[void][V8]::PostMessage($h,258,[int]$ch,1)}
 Start-Sleep -Milliseconds 270
 }elseif($step -match '^catalog:(es|os|solr)$'){
  # First connection to this engine in a fresh fixture. Wait for the actual
  # catalog request, then let the tree paint before clicking a resource.
  $request=switch($Matches[1]){
   'es'   {'GET /_cat/indices?format=json&h=index '}
   'os'   {'GET /products/_cat/indices?format=json&h=index '}
   'solr' {'GET /solr/admin/cores?action=STATUS&indexInfo=false&wt=json '}
  }
  $deadline=[DateTime]::UtcNow.AddSeconds(6)
  while(!([string](Get-Content -LiteralPath "$dir/requests" -Raw)).Contains($request)){
   Assert-Window
   if([DateTime]::UtcNow -ge $deadline){throw "Missing fixture catalog request for $step"}
   Start-Sleep -Milliseconds 80
  }
  Start-Sleep -Milliseconds 650
 }elseif($step -match '^wait(\d+)$'){Start-Sleep -Milliseconds $Matches[1]}
 elseif($step -match '^[a-z0-9-]+$'){
 $bmp=[Drawing.Bitmap]::new($c.r,$c.b)
 $g=[Drawing.Graphics]::FromImage($bmp);$dc=$g.GetHdc()
 try{if(![V8]::PrintWindow($h,$dc,3)){throw 'capture failed'}}finally{$g.ReleaseHdc($dc);$g.Dispose()}
 $bmp.Save("$dir/$step.png")
 $out=[Drawing.Bitmap]::new($bmp,$Width,768)
 $out.Save("$dir/.scaled.png");$out.Dispose();$bmp.Dispose()
 [IO.File]::Move("$dir/.scaled.png","$outputRoot/v8-$Theme-$Width-$step.png",!$IsolatedOutput)
 }
}
Get-Content -LiteralPath "$dir/requests"
$complete=$true
}finally{
 foreach($key in $prior.Keys){
  if($null -eq $prior[$key]){Remove-Item -LiteralPath "Env:\$key" -ErrorAction SilentlyContinue}
  else{[Environment]::SetEnvironmentVariable($key,$prior[$key])}
 }
 $stopped=$true
 foreach($owned in $app,$mock){
  if(!$owned){continue}
  try{
   if($owned -eq $app -and !$owned.HasExited){[void]$owned.CloseMainWindow();[void]$owned.WaitForExit(2000)}
   if(!$owned.HasExited){$owned.Kill()}
   if(!$owned.WaitForExit(10000)){$stopped=$false}
  }catch{$stopped=$false}finally{$owned.Dispose()}
 }
 try{
  if(!$stopped -or $dir -cne (Join-Path $repo '.orca' $leaf)){throw 'Fixture still running or path changed'}
  Assert-V8Directory $dir
  if(Get-ChildItem -LiteralPath $dir -Force -Recurse -Attributes ReparsePoint | Select-Object -First 1){throw 'Linked fixture contents'}
  if($complete){
   [IO.File]::Move("$dir\requests","$outputRoot\v8-$Theme-$Width-requests.log",!$IsolatedOutput)
  }else{
   # Keep diagnostic files, never the disposable client profile.
   foreach($file in Get-ChildItem -LiteralPath $dir -File -Force){
    if($file.Name -in 'err.txt','mock.err.txt','requests' -or $file.Extension -eq '.png'){
     [IO.File]::Move($file.FullName,"$scratch\$leaf.failed-$($file.Name)")
    }
   }
   Write-Host "V8 diagnostics: $scratch\$leaf.failed-*"
  }
  Remove-Item -LiteralPath $dir -Recurse -Force
 }catch{
  Write-Warning "Kept V8 fixture $dir. Check for running processes, links or open files." -WarningAction Continue
 }
}
