# Accept only client input and fixed fixture paths for the sibling test application.
param([Parameter(Mandatory)][int]$AppPid)
$ErrorActionPreference = 'Stop'
$process = Get-Process -Id $AppPid
$expected = (Resolve-Path "$PSScriptRoot\..\..\.orca\gpui-rc2\searchdbpad-gpui-probe.exe").Path
$parentId = (Get-Process -Id $PID).Parent.Id
if (!$parentId -or $process.Parent.Id -ne $parentId -or $process.Path -ne $expected) {throw 'Not a sibling test build'}
$null = . "$PSScriptRoot\window.ps1" -AppPid $AppPid
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class GPPoint {
  [StructLayout(LayoutKind.Sequential)] public struct Point {public int x,y;}
  private delegate bool EnumProc(IntPtr hwnd, IntPtr param);
  [DllImport("user32")] private static extern bool EnumWindows(EnumProc filter, IntPtr param);
  [DllImport("user32")] private static extern IntPtr GetDlgItem(IntPtr hwnd, int id);
  [DllImport("user32")] private static extern bool PostMessage(IntPtr hwnd, int msg, IntPtr wParam, IntPtr lParam);
  [DllImport("user32")] private static extern bool EnumChildWindows(IntPtr h, EnumProc filter, IntPtr param);
  [DllImport("user32")] private static extern int GetDlgCtrlID(IntPtr h);
  [DllImport("user32", CharSet=CharSet.Unicode)] private static extern IntPtr SendMessageTimeout(IntPtr hwnd, int msg, IntPtr w, string text, int flags, int ms, out IntPtr result);
  [DllImport("user32", CharSet=CharSet.Unicode)] private static extern IntPtr SendMessageTimeout(IntPtr hwnd, int msg, IntPtr w, System.Text.StringBuilder text, int flags, int ms, out IntPtr result);
  // On Windows 11 the ComboBox often has id 0 and the filename edit is
  // the child with id 1001. Open also uses 1148 on ComboBoxEx32.
  [DllImport("user32")] private static extern IntPtr GetParent(IntPtr h);
  public static bool Fill(uint pid, IntPtr dialog, string path) {
    int matches=0;
    IntPtr edit=IntPtr.Zero;
    EnumChildWindows(dialog,(c,p)=>{
      if(!Own(c,pid) || Kind(c)!="Edit")return true;
      var combo=GetParent(c);
      if(Own(combo,pid) && Kind(combo)=="ComboBox" &&
         ((GetDlgCtrlID(c)==1148 && GetDlgCtrlID(combo)==1148) ||
         (GetDlgCtrlID(c)==1001 && (GetDlgCtrlID(combo)==1148 || Kind(GetParent(combo))=="FloatNotifySink")))){
        matches++; edit=c;
      }
      return true;
    },IntPtr.Zero);
    if(matches!=1 || edit==IntPtr.Zero || !Own(edit,pid))return false;
    if(String.IsNullOrEmpty(path))return true;
    IntPtr result;
    if(SendMessageTimeout(edit,12,IntPtr.Zero,path,2,1000,out result)==IntPtr.Zero || result==IntPtr.Zero) return false;
    var captured=new System.Text.StringBuilder(path.Length+3);
    return SendMessageTimeout(edit,13,(IntPtr)captured.Capacity,captured,2,1000,out result)!=IntPtr.Zero && captured.ToString()==path;
  }
  public static bool Invoke(uint pid, IntPtr dialog, int id) {
    if(!Own(dialog,pid) || !IsWindowEnabled(dialog) || (id!=1 && id!=2))return false;
    var b=GetDlgItem(dialog,id);
    return Own(b,pid) && IsWindowEnabled(b) && Kind(b)=="Button" && PostMessage(b,245,IntPtr.Zero,IntPtr.Zero);
  }
  [DllImport("user32")] private static extern bool IsWindowVisible(IntPtr hwnd);
  [DllImport("user32")] private static extern bool IsWindowEnabled(IntPtr hwnd);
  [DllImport("user32", CharSet=CharSet.Unicode)] private static extern int GetClassName(IntPtr hwnd, System.Text.StringBuilder result, int size);
  private static bool Own(IntPtr h, uint pid) {
    uint owner;
    return GetWindowThreadProcessId(h,out owner)!=0 && owner==pid && IsWindowVisible(h);
  }
  private static string Kind(IntPtr h) {
    var name=new System.Text.StringBuilder(80);
    GetClassName(h,name,80);
    return name.ToString();
  }
  public static IntPtr Dialog(uint pid) {
    IntPtr dialog=IntPtr.Zero;
    EnumWindows((h,v)=>{
      if(!Own(h,pid) || Kind(h)!="#32770" || !IsWindowEnabled(h))return true;
      dialog=h; return false;
    },IntPtr.Zero);
    return dialog;
  }
  [DllImport("user32")] public static extern bool ClientToScreen(IntPtr h, ref Point p);
  [DllImport("user32")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
}
'@
function Invoke-FixturePicker([string]$Path) {
    $hwnd=[GPPoint]::Dialog($AppPid)
    if ($hwnd -eq [IntPtr]::Zero -or ![GPPoint]::Fill($AppPid,$hwnd,$Path)){return $false}
    $number=if($Path){1}else{2}
    Start-Sleep -Milliseconds 140
    return [GPPoint]::Invoke($AppPid,$hwnd,$number)
}
[Console]::WriteLine("ready")
while ($null -ne ($command = [Console]::ReadLine())) {
    if ($command -in 'picker-save','picker-open','picker-cancel','picker-authority','picker-invalid') {
        $runs=(Resolve-Path -LiteralPath "$PSScriptRoot\..\..\.orca\gpui-rc2\runs").Path
        $run=$env:SDBP_FIXTURE_DIR
        if (!$run -or (Split-Path -Parent $run) -ne $runs -or (Split-Path -Leaf $run) -notmatch '^sdbp-[a-f0-9]{32}$') {throw 'Unknown fixture'}
        $folder=Join-Path $run 'gp-1'
        foreach($dir in $run,$folder){
            if ((Get-Item -LiteralPath $dir).Attributes -band [IO.FileAttributes]::ReparsePoint){throw 'Fixture must not be redirected'}
        }
        $path=''
        if ($command -in 'picker-open','picker-authority','picker-invalid') {
            $leaf=switch($command){
                'picker-authority'{'authority.pem'}
                'picker-invalid'{'invalid.pem'}
                default{'input.json'}
            }
            $path=Join-Path $folder $leaf
            $file=Get-Item -LiteralPath $path
            if ($file.Attributes -band [IO.FileAttributes]::ReparsePoint -or $file.PSIsContainer){throw 'Expected a regular fixture file'}
        } elseif ($command -eq 'picker-save') {
            $path=Join-Path $folder 'export.json'
            if (Test-Path -LiteralPath $path){throw 'Refusing to overwrite a file'}
        }
        $until=[datetime]::UtcNow.AddSeconds(8)
        do {
            if ($process.HasExited -or [datetime]::UtcNow -gt $until) {throw 'No file picker owned by this probe'}
            Start-Sleep -Milliseconds 130
        } until (Invoke-FixturePicker $path)
        [Console]::WriteLine("picked")
        continue
    }
    if ($command -eq 'close'){
        [uint32]$owner=0
        [void][GPPoint]::GetWindowThreadProcessId($h,[ref]$owner)
        if ($process.HasExited -or $owner -ne $AppPid -or ![GPWindow]::PostMessage($h,0x10,0,0)){throw 'Fixture close request failed'}
        [Console]::WriteLine("ok")
        continue
    }
    $hoverOnly = $command.StartsWith('hover,')
    if ($hoverOnly){$command=$command.Substring(6)}
    if ($command -notmatch '^(\d{1,4}),(\d{1,4}),(-?\d)$') {throw 'Input must be a client point'}
    $scale=[GPWindow]::GetDpiForWindow($h)/96
    $px=[int]([int]$Matches[1]*$scale)
    $py=[int]([int]$Matches[2]*$scale)
    $wheel=[int]$Matches[3]
    [uint32]$owner=0
    [void][GPPoint]::GetWindowThreadProcessId($h,[ref]$owner)
    if ($process.HasExited -or $owner -ne $AppPid -or ![GPWindow]::GetClientRect($h,[ref]$r) -or $px -le 0 -or $py -le 0 -or $px -ge $r.right -or $py -ge $r.bottom) {throw 'Out of bounds'}
    $point=($py -shl 16) -bor $px
    if (![GPWindow]::PostMessage($h,0x200,0,$point)) {throw 'Move failed'}
    if ($hoverOnly) {
        [Console]::WriteLine("ok")
        continue
    }
    if ($wheel) {
        $p=[GPPoint+Point]::new()
        $p.x=$px
        $p.y=$py
        if (![GPPoint]::ClientToScreen($h,[ref]$p)) {throw 'No screen coordinate'}
        $point=($p.y -shl 16) -bor ($p.x -band 65535)
        if (![GPWindow]::PostMessage($h,0x20a,(($wheel*120) -shl 16),$point)) {throw 'Scroll failed'}
    } else {
        if (![GPWindow]::PostMessage($h,0x201,1,$point)) {throw 'Mouse down failed'}
        Start-Sleep -Milliseconds 22
        if (![GPWindow]::PostMessage($h,0x202,0,$point)) {throw 'Mouse up failed'}
    }
    [Console]::WriteLine("ok")
}
