param([int]$AppPid,[string]$Capture,[int]$Width,[int]$Height,[switch]$Chinese,[int]$DragX,[int]$DragY,[int]$OffsetX,[int]$OffsetY)
$ErrorActionPreference='Stop'
Add-Type -AssemblyName System.Drawing
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class GPWindow {
  [StructLayout(LayoutKind.Sequential)] public struct Rect {public int x,y,right,bottom;}
  [DllImport("user32")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr id);
  [DllImport("user32")] public static extern uint GetDpiForWindow(IntPtr h);
  [DllImport("user32")] public static extern bool PrintWindow(IntPtr h, IntPtr dc, int flags);
  [DllImport("user32")] public static extern bool GetClientRect(IntPtr h, out Rect r);
  [DllImport("user32")] public static extern bool GetWindowRect(IntPtr h, out Rect r);
  [DllImport("user32")] public static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int w, int height, int flags);
  [DllImport("user32", CharSet=CharSet.Unicode)] public static extern bool PostMessage(IntPtr h, int msg, IntPtr w, IntPtr l);
}
'@
[void][GPWindow]::SetThreadDpiAwarenessContext(-4)
$app=Get-Process -Id $AppPid
if ($app.ProcessName -notlike 'searchdbpad-gpui*' -or !$app.MainWindowHandle) {throw 'GPUI preview window missing'}
$h=$app.MainWindowHandle
$r=New-Object GPWindow+Rect
[void][GPWindow]::GetClientRect($h,[ref]$r)
$scale=[GPWindow]::GetDpiForWindow($h)/96
if ($Width -and $Height) {
    $f=New-Object GPWindow+Rect
    [void][GPWindow]::GetWindowRect($h,[ref]$f)
    $w=[int]($Width*$scale)+$f.right-$f.x-$r.right
    $v=[int]($Height*$scale)+$f.bottom-$f.y-$r.bottom
    if (![GPWindow]::SetWindowPos($h,0,0,0,$w,$v,20)) {throw 'Resize failed'}
    Start-Sleep -Milliseconds 400
    [void][GPWindow]::GetClientRect($h,[ref]$r)
}
if ($Chinese) {
    foreach($c in '北京订单'.ToCharArray()) {
        [void][GPWindow]::PostMessage($h,0x102,[int]$c,1)
    }
}
if ($DragX -and $DragY) {
    foreach ($step in 0..12) {
        $x=[int](($DragX+$OffsetX*$step/12)*$scale)
        $y=[int](($DragY+$OffsetY*$step/12)*$scale)
        $point=($y -shl 16) -bor $x
        [void][GPWindow]::PostMessage($h,0x200,[int]($step -gt 0),$point)
        if ($step -eq 0) {[void][GPWindow]::PostMessage($h,0x201,1,$point)}
        Start-Sleep -Milliseconds 18
    }
    [void][GPWindow]::PostMessage($h,0x202,0,$point)
}
if ($Capture) {
    $bmp=New-Object Drawing.Bitmap($r.right,$r.bottom)
    $gfx=[Drawing.Graphics]::FromImage($bmp)
    $dc=$gfx.GetHdc()
    try { if(![GPWindow]::PrintWindow($h,$dc,3)) {throw 'PrintWindow failed'} }
    finally {$gfx.ReleaseHdc($dc);$gfx.Dispose()}
    $bmp.Save($Capture,[Drawing.Imaging.ImageFormat]::Png)
    $bmp.Dispose()
}
@{width=$r.right;height=$r.bottom;scale=$scale} | ConvertTo-Json -Compress
