# Invoked only by package-smoke.cjs. The Node driver must be the parent of
# both this process and a freshly launched, uninstrumented preview.
[CmdletBinding()]
param(
  [Parameter(Mandatory)][int]$AppPid,
  [Parameter(Mandatory)][string]$Executable,
  [Parameter(Mandatory)][ValidateSet('Connect','Select','Run','Results','Close')][string]$Step,
  [Parameter(Mandatory)][string]$OutputDir,
  [ValidateSet('elasticsearch','opensearch','solr')][string]$Engine = 'elasticsearch',
  [ValidatePattern('^http://127\.0\.0\.1:[1-9][0-9]{3,4}(/solr)?$')][string]$Endpoint
)
$ErrorActionPreference = 'Stop'
$node = (Get-Process -Id $PID).Parent
$app = Get-Process -Id $AppPid
if ($node.ProcessName -ne 'node' -or $app.Parent.Id -ne $node.Id -or
    $app.ProcessName -ne 'searchdbpad-gpui' -or $app.Path -ne $Executable) {
  throw 'Only the GPUI preview owned by the current Node test may receive messages.'
}

Add-Type -AssemblyName System.Drawing
Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class PackageWindow {
  [StructLayout(LayoutKind.Sequential)] public struct Rect { public int x, y, right, bottom; }
  [DllImport("user32")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr id);
  [DllImport("user32")] public static extern uint GetDpiForWindow(IntPtr h);
  [DllImport("user32")] public static extern bool GetClientRect(IntPtr h, out Rect r);
  [DllImport("user32")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32")] public static extern bool PrintWindow(IntPtr h, IntPtr dc, int flags);
  [DllImport("user32", CharSet=CharSet.Unicode)]
  public static extern bool PostMessage(IntPtr h, int msg, IntPtr w, IntPtr l);
}
'@
[void][PackageWindow]::SetThreadDpiAwarenessContext(-4)
$timeout = [DateTime]::UtcNow.AddSeconds(12)
do {
  $app.Refresh()
  if ($app.HasExited) { throw 'Test window exited early.' }
  $handle = $app.MainWindowHandle
  if ($handle) { break }
  Start-Sleep -Milliseconds 120
} while ([DateTime]::UtcNow -lt $timeout)
if (!$handle) { throw 'No GPUI window for the new test process.' }

function Send-PreviewMessage([int]$message, [long]$w, [long]$l) {
  [uint32]$owner = 0
  [void][PackageWindow]::GetWindowThreadProcessId($handle, [ref]$owner)
  if ($app.HasExited -or $owner -ne $AppPid) { throw 'Window ownership changed.' }
  if (![PackageWindow]::PostMessage($handle, $message, $w, $l)) { throw 'PostMessage failed.' }
}

if ($Step -eq 'Close') {
  Send-PreviewMessage 0x10 0 0
  return
}

$rect = New-Object PackageWindow+Rect
if (![PackageWindow]::GetClientRect($handle, [ref]$rect)) { throw 'GetClientRect failed.' }
$scale = [PackageWindow]::GetDpiForWindow($handle) / 96
$width = $rect.right / $scale
$height = $rect.bottom / $scale
if ($width -lt 1040 -or $height -lt 570) { throw 'Expected the initial wide workbench layout.' }
$prefix = if ($Engine -eq 'elasticsearch') { 'package' } else { $Engine }

function Invoke-PreviewClick([double]$x, [double]$y) {
  $point = ([int]($y * $scale) -shl 16) -bor [int]($x * $scale)
  Send-PreviewMessage 0x200 0 $point
  Start-Sleep -Milliseconds 65
  Send-PreviewMessage 0x201 1 $point
  Start-Sleep -Milliseconds 55
  Send-PreviewMessage 0x202 0 $point
  Start-Sleep -Milliseconds 100
}

function Read-PreviewSurface([string]$name) {
  $bitmap = New-Object Drawing.Bitmap($rect.right, $rect.bottom)
  $graphics = [Drawing.Graphics]::FromImage($bitmap)
  $dc = $graphics.GetHdc()
  try {
    if (![PackageWindow]::PrintWindow($handle, $dc, 3)) { throw 'PrintWindow failed.' }
  } finally {
    $graphics.ReleaseHdc($dc)
    $graphics.Dispose()
  }
  if ($name) {
    $bitmap.Save((Join-Path $OutputDir "$name.png"), [Drawing.Imaging.ImageFormat]::Png)
  }
  return $bitmap
}

function Test-ButtonPixel($pixel) {
  $pixel.R -lt 40 -and $pixel.G -gt 90 -and $pixel.G -lt 155 -and $pixel.B -gt 85
}

# Compare text pixels, excluding the input border and most of the caret.
function Measure-TextChange($before, $after, [double]$y) {
  $changes = 0
  for ($row = [int](($y - 9) * $scale); $row -le ($y + 9) * $scale; $row++) {
    for ($col = [int](32 * $scale); $col -lt 202 * $scale; $col++) {
      $a = $before.GetPixel($col, $row)
      $b = $after.GetPixel($col, $row)
      if ([Math]::Abs([int]$a.G - $b.G) -gt 48) { $changes++ }
    }
  }
  return $changes
}

$info = [ordered]@{ step = $Step; width = $rect.right; height = $rect.bottom; scale = $scale }
switch ($Step) {
  'Connect' {
    if (!$Endpoint -or ([uri]$Endpoint).Port -le 1024) { throw 'Expected a disposable loopback endpoint.' }
    Start-Sleep -Milliseconds 650
    $info.engineClicks = switch ($Engine) { 'opensearch' { 1 } 'solr' { 2 } default { 0 } }
    for ($i = 0; $i -lt $info.engineClicks; $i++) {
      Invoke-PreviewClick 105 153
      Start-Sleep -Milliseconds 340
    }
    $initial = Read-PreviewSurface "$prefix-initial"
    # Find the solid green Connect button in the left pane. The address input
    # center is one Basic row, two gaps and two half-control heights above it.
    $pixels = @(foreach ($y in 225..374) {
      if (Test-ButtonPixel $initial.GetPixel([int](40 * $scale), [int]($y * $scale))) { $y }
    })
    if ($pixels.Count -lt 25 -or $pixels.Count -gt 35) { throw 'No unique Connect button.' }
    $buttonY = ($pixels[0] + $pixels[-1]) / 2
    $inputY = $buttonY - 82
    $info.inputY = $inputY
    Invoke-PreviewClick 145 $inputY
    # Clear characters on both sides of the caret, without Ctrl+A, SendKeys
    # or a clipboard. Send the standard Backspace and Delete scan codes.
    foreach ($pair in @(@(8, 0x0E0001), @(46, 0x1530001))) {
      foreach ($i in 1..32) {
        Send-PreviewMessage 0x100 $pair[0] $pair[1]
        Send-PreviewMessage 0x101 $pair[0] ($pair[1] -bor 3221225472L)
        Start-Sleep -Milliseconds 6
      }
    }
    Start-Sleep -Milliseconds 200
    $empty = Read-PreviewSurface ''
    $info.cleared = Measure-TextChange $initial $empty $inputY
    if ($info.cleared -lt 120) { throw 'Address did not clear. Refusing to use the default endpoint.' }
    foreach ($char in $Endpoint.ToCharArray()) {
      Send-PreviewMessage 0x102 ([int]$char) 1
      Start-Sleep -Milliseconds 10
    }
    Start-Sleep -Milliseconds 250
    $typed = Read-PreviewSurface "$prefix-address"
    $info.typed = Measure-TextChange $empty $typed $inputY
    $info.changed = Measure-TextChange $initial $typed $inputY
    $initial.Dispose()
    $empty.Dispose()
    $typed.Dispose()
    if ($info.typed -lt 120 -or $info.changed -lt 40) { throw 'No new address visible. Skipping Connect.' }
    Invoke-PreviewClick 110 $buttonY
  }
  'Select' {
    # Only one synthetic index is offered, immediately below the cluster row.
    Invoke-PreviewClick 89 184
  }
  'Run' {
    $target = Read-PreviewSurface "$prefix-selected"
    $x = $width - 178
    $enabled = Test-ButtonPixel $target.GetPixel([int]($x * $scale), [int](16 * $scale))
    $target.Dispose()
    if (!$enabled) { throw 'Expected the enabled green Run button after selecting orders.' }
    Invoke-PreviewClick $x 27
  }
  'Results' {
    $rows = Read-PreviewSurface "$prefix-results"
    # Verify the status dots in four successive rows. Geometry follows
    # view.rs (54px bar, 49% editor and 4px split), then grid.rs
    # (37px tabs, 30px header, 33px rows, 128px ID and 12px cell padding).
    $info.markers = @(foreach ($i in 0..3) {
      $center = 54 + ($height - 84) * 0.49 + 4 + 37 + 30 + $i * 33 + 16.5
      $red = 0
      $green = 0
      for ($y = [int](($center - 7) * $scale); $y -lt ($center + 7) * $scale; $y++) {
        for ($x = [int](375 * $scale); $x -lt 383 * $scale; $x++) {
          $p = $rows.GetPixel($x, $y)
          if ($p.R - $p.G -gt 50 -and $p.R - $p.B -gt 45) { $red++ }
          if ($p.G - $p.R -gt 50 -and $p.B - $p.R -gt 35) { $green++ }
        }
      }
      if ($red -gt 5 -and !$green) { 'failed' }
      elseif ($green -gt 5 -and !$red) { 'paid' }
      else { 'unknown' }
    })
    if ($Engine -eq 'solr') {
      # The synthetic sku identifiers have different lengths. Measure the
      # extent of the actual accent-colored key in column one, excluding the
      # disclosure chevron. This checks visual order without OCR or a clipboard.
      $info.keyExtents = @(foreach ($i in 0..3) {
        $center = 54 + ($height - 84) * 0.49 + 4 + 37 + 30 + $i * 33 + 16.5
        $last = [int](259 * $scale)
        for ($y = [int](($center - 8) * $scale); $y -lt ($center + 8) * $scale; $y++) {
          for ($x = [int](259 * $scale); $x -lt 354 * $scale; $x++) {
            $p = $rows.GetPixel($x, $y)
            if ($p.G - $p.R -gt 38 -and $p.B - $p.R -gt 29 -and $x -gt $last) { $last = $x }
          }
        }
        [Math]::Round($last / $scale - 259, 2)
      })
    }
    $rows.Dispose()
  }
}
$info | ConvertTo-Json -Compress
