# Windows PowerShell 7. Use only the preview process that this test starts.
param([Parameter(Mandatory)][string]$Executable, [switch]$MissingRuntime)
$ErrorActionPreference = 'Stop'
$exe = (Resolve-Path -LiteralPath $Executable).Path
if ([IO.Path]::GetFileName($exe) -ne 'searchdbpad-native.exe') { throw 'Unexpected executable' }
$run = Join-Path $PSScriptRoot ('..\..\.orca\phase2-tauri\menu-' + [guid]::NewGuid().ToString('N'))
$run = (New-Item -ItemType Directory -Path $run).FullName
$file = Join-Path $run 'example.json'
$sample = '{"query":{"term":{"sku":"000777"}}}'
Set-Content -LiteralPath $file -Value $sample -NoNewline -Encoding utf8
$listener = [Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback, 0)
$listener.Start()
$port = $listener.LocalEndpoint.Port
$listener.Stop()

Add-Type -TypeDefinition @'
using System;
using System.Text;
using System.Runtime.InteropServices;
public static class MenuCheck {
  private delegate bool Callback(IntPtr w, IntPtr p);
  [DllImport("user32.dll")] static extern bool EnumWindows(Callback cb, IntPtr p);
  [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr w, Callback cb, IntPtr p);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr w, out uint pid);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr w, StringBuilder name, int n);
  [DllImport("user32.dll")] static extern IntPtr GetMenu(IntPtr w);
  [DllImport("user32.dll")] static extern IntPtr GetSubMenu(IntPtr m, int index);
  [DllImport("user32.dll")] static extern int GetMenuItemID(IntPtr menu, int index);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr w);
  [DllImport("user32.dll")] static extern int GetDlgCtrlID(IntPtr w);
  [DllImport("user32.dll")] static extern IntPtr GetParent(IntPtr w);
  [DllImport("user32.dll")] public static extern bool IsWindow(IntPtr w);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern IntPtr SendMessage(IntPtr w, int msg, int id, StringBuilder s);
  public static string DialogText(uint pid, IntPtr dialog) {
    var message = new StringBuilder();
    EnumChildWindows(dialog, (w, _) => {
      uint owner;
      GetWindowThreadProcessId(w, out owner);
      if (owner == pid) {
        var text = new StringBuilder(512);
        SendMessage(w, 13, text.Capacity, text);
        message.Append(text);
      }
      return true;
    },IntPtr.Zero);
    return message.ToString();
  }
  [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr w, int msg, int id, IntPtr p);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr SendMessage(IntPtr w, int msg, int id, string s);
  [DllImport("user32.dll")] static extern bool SetWindowPos(IntPtr w, IntPtr after, int x,int y,int width,int height,int flags);
  public static IntPtr FindWindow(uint pid, string kind, IntPtr parent) {
    IntPtr found = IntPtr.Zero;
    Callback cb = (w, _) => {
      uint owner;
      GetWindowThreadProcessId(w, out owner);
      if (pid != owner || (!IsWindowVisible(w) && parent == IntPtr.Zero)) return true;
      var name = new StringBuilder(128);
      GetClassName(w, name, name.Capacity);
      if (kind == "main" ? GetMenu(w) == IntPtr.Zero : name.ToString() != kind) return true;
      if (kind == "Edit") {
        if (GetDlgCtrlID(w) != 1148 && GetDlgCtrlID(GetParent(w)) != 1148) return true;
      }
      found = w;
      if (parent == IntPtr.Zero) SetWindowPos(w, IntPtr.Zero,-5000,-5000,0,0,0x15);
      return false;
    };
    if (parent == IntPtr.Zero) EnumWindows(cb, IntPtr.Zero); else EnumChildWindows(parent, cb, IntPtr.Zero);
    return found;
  }
  public static bool InvokeMenu(IntPtr w, int index) {
    int id=GetMenuItemID(GetSubMenu(GetMenu(w),0),index);
    return id > 0 && PostMessage(w,0x111,id,IntPtr.Zero);
  }
}
'@

function Find-TestWindow([string]$Kind,[IntPtr]$Parent = [IntPtr]::Zero) {
  for ($i=0; $i -lt 90; $i++) {
    if ($process.HasExited) { throw "Preview exited $($process.ExitCode)" }
    $window = [MenuCheck]::FindWindow($process.Id, $Kind, $Parent)
    if ($window -ne [IntPtr]::Zero) { return $window }
    Start-Sleep -Milliseconds 80
  }
  throw "No $Kind for preview process"
}

function Invoke-TestPage([string]$Expression) {
  $script:seq++
  $ct = [Threading.CancellationTokenSource]::new(5000)
  try {
    $packet = @{id=$seq;method='Runtime.evaluate';params=@{expression=$Expression;returnByValue=$true}} | ConvertTo-Json -Depth 5 -Compress
    $bytes = [ArraySegment[byte]]::new([Text.Encoding]::UTF8.GetBytes($packet))
    $socket.SendAsync($bytes,[Net.WebSockets.WebSocketMessageType]::Text,$true,$ct.Token).GetAwaiter().GetResult() | Out-Null
    $buffer = [ArraySegment[byte]]::new([byte[]]::new(65536))
    $r = $socket.ReceiveAsync($buffer,$ct.Token).GetAwaiter().GetResult()
    $packet = [Text.Encoding]::UTF8.GetString($buffer.Array,0,$r.Count) | ConvertFrom-Json
    if ($packet.id -ne $seq -or $packet.result.exceptionDetails) { throw 'Unexpected debugger response' }
    return $packet.result.result.value
  } finally { $ct.Dispose() }
}
function Wait-TestPage([string]$Expression) {
  for ($i=0; $i -lt 60; $i++) {
    if (Invoke-TestPage $Expression) { return }
    Start-Sleep -Milliseconds 100
  }
  throw "Expected $Expression"
}

$seq = 0
$socket = [Net.WebSockets.ClientWebSocket]::new()
$environment = @{
  WEBVIEW2_USER_DATA_FOLDER = Join-Path $run 'profile'
  WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = "--remote-debugging-port=$port --disable-gpu"
}
if ($MissingRuntime) {
  $environment.WEBVIEW2_BROWSER_EXECUTABLE_FOLDER = (New-Item -Type Directory -Path (Join-Path $run 'empty')).FullName
}
$process = Start-Process -FilePath $exe -PassThru -WindowStyle Hidden -Environment $environment
try {
  if ($MissingRuntime) {
    $dialog = Find-TestWindow '#32770'
    $text = [MenuCheck]::DialogText($process.Id, $dialog)
    [MenuCheck]::PostMessage($dialog,0x10,0,0) | Out-Null
    if ($text -notlike '*WebView2*' -or !$process.WaitForExit(5000) -or $process.ExitCode -ne 1) {
      throw "Expected native runtime error dialog and exit code 1, received '$text' exit=$($process.ExitCode)"
    }
    Write-Output "PASS empty runtime folder — $text"
    return
  }
  $main = Find-TestWindow 'main'
  for ($i=0; $i -lt 80; $i++) {
    try {
      $pages = Invoke-RestMethod -Uri "http://127.0.0.1:$port/json/list" -TimeoutSec 2 -NoProxy
      $page = $pages | Where-Object { $_.type -eq 'page' -and $_.url -like 'http://tauri.localhost/*' } | Select-Object -First 1
      if ($page) { break }
    } catch {}
    Start-Sleep -Milliseconds 120
  }
  if (!$page) { throw 'No local preview page' }
  $socket.ConnectAsync([uri]$page.webSocketDebuggerUrl,[Threading.CancellationToken]::None).GetAwaiter().GetResult() | Out-Null
  Wait-TestPage '!!document.querySelector("#editor")'
  $original = Invoke-TestPage 'document.querySelector("#editor").value'
  if (![MenuCheck]::InvokeMenu($main,1)) { throw 'Missing settings' }
  Wait-TestPage 'document.activeElement.id==="url"'
  Write-Output 'PASS settings menu'
  foreach ($action in @('cancel','replace')) {
    if (![MenuCheck]::InvokeMenu($main,0)) { throw 'Missing file menu' }
    $dialog = Find-TestWindow '#32770'
    if ($action -eq 'cancel') {
      [MenuCheck]::PostMessage($dialog,0x111,2,0) | Out-Null
      for ($i=0; $i -lt 40 -and [MenuCheck]::IsWindow($dialog); $i++) { Start-Sleep -Milliseconds 100 }
      if ([MenuCheck]::IsWindow($dialog)) { throw 'Picker did not close' }
      if ((Invoke-TestPage 'document.querySelector("#editor").value') -ne $original) { throw 'Editor changed after cancel' }
      Write-Output 'PASS cancelled picker retained text'
    } else {
      Start-Sleep -Milliseconds 500
      $edit = Find-TestWindow 'Edit' $dialog
      [MenuCheck]::SendMessage($edit,12,0,$file) | Out-Null
      Start-Sleep -Milliseconds 220
      [MenuCheck]::PostMessage($dialog,0x111,1,0) | Out-Null
      Wait-TestPage '!!document.querySelector("dialog[open] button.primary")'
      if ((Invoke-TestPage 'document.querySelector("#editor").value') -ne $original) { throw 'Changed before confirmation' }
      Invoke-TestPage 'document.querySelector("dialog button.primary").click()' | Out-Null
      Wait-TestPage '!document.querySelector("dialog[open]")'
      if ((Invoke-TestPage 'document.querySelector("#editor").value') -ne $sample) { throw 'Wrong editor text' }
      Wait-TestPage 'document.querySelector("#state").dataset.state==="idle"'
      Write-Output 'PASS picked query, preview, replacement without running'
    }
  }
  [MenuCheck]::InvokeMenu($main,3) | Out-Null
  if (!$process.WaitForExit(6000) -or $process.ExitCode) { throw 'Menu exit failed' }
  Write-Output 'PASS exit'
} finally {
  $socket.Dispose()
  if (!$process.HasExited) {
    $process.CloseMainWindow() | Out-Null
    if (!$process.WaitForExit(3000)) { $process.Kill($true) }
  }
}
