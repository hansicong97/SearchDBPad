param([string]$Theme='light',[int]$Width=1366,[string]$Steps='home')
$ErrorActionPreference='Stop'
$dir=(New-Item -ItemType Directory ".orca/v8-$([guid]::NewGuid().ToString('N'))").FullName
$bin="$pwd/.orca/windows/out/release"
$env:LOCALAPPDATA=$dir
$env:APPDATA=$dir
$env:TEMP=$dir
$env:TMP=$dir
$env:SDBP_TEST_PATH=$dir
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
$mock=Start-Process node.exe -ArgumentList 'tests/gpui/v8-mock.cjs' -WindowStyle Hidden -PassThru
try {
for($i=0;$i -lt 60 -and !(Test-Path "$dir/port");$i++){Start-Sleep -Milliseconds 100}
$port=Get-Content "$dir/port"
& "$bin/examples/v8-fixture.exe" "$dir/SearchDBPad.Native" $port $Theme
if($LASTEXITCODE){throw 'fixture failed'}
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
 }elseif($step.StartsWith('=')){
 foreach($ch in $step.Substring(1).ToCharArray()){[void][V8]::PostMessage($h,258,[int]$ch,1)}
 Start-Sleep -Milliseconds 270
 }elseif($step -match '^wait(\d+)$'){Start-Sleep -Milliseconds $Matches[1]}
 elseif($step -match '^[a-z0-9-]+$'){
 $bmp=[Drawing.Bitmap]::new($c.r,$c.b)
 $g=[Drawing.Graphics]::FromImage($bmp);$dc=$g.GetHdc()
 try{if(![V8]::PrintWindow($h,$dc,3)){throw 'capture failed'}}finally{$g.ReleaseHdc($dc);$g.Dispose()}
 $bmp.Save("$dir/$step.png")
 $out=[Drawing.Bitmap]::new($bmp,$Width,768)
 $out.Save("$pwd/.orca/v8-$Theme-$Width-$step.png");$out.Dispose();$bmp.Dispose()
 }
}
if(Test-Path "$dir/requests"){Get-Content "$dir/requests"}
}finally{
 if($app -and !$app.HasExited){[void]$app.CloseMainWindow();if(!$app.WaitForExit(2000)){$app.Kill()}}
 if(!$mock.HasExited){$mock.Kill()}
}
