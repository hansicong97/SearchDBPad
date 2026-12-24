# PowerShell 7. Only the Node parent's disposable, uninstrumented GPUI process.
# The input alphabet is closed. Never use global input, a clipboard or SendKeys.
[CmdletBinding()]
param(
  [Parameter(Mandatory)][int]$AppPid,
  [Parameter(Mandatory)][string]$Executable,
  [Parameter(Mandatory)][string]$OutputDir
)
$ErrorActionPreference='Stop'
$root=(Resolve-Path -LiteralPath "$PSScriptRoot\..\..").Path
if($Executable -notin "$root\release\gpui-rc2\searchdbpad-gpui.exe","$root\release\gpui-rc2\parallel\searchdbpad-gpui.exe" -or
  (Resolve-Path -LiteralPath $OutputDir).Path -ne "$root\.orca\live\$env:SDBP_LIVE_ID" -or
  $env:SDBP_LIVE_ID -notmatch '^sdbp-[a-f0-9]{32}$'){throw 'Editor driver is restricted to the packaged fixture'}
# Reuse the original window owner, address and DPI checks. The first command
# selects the single orders index. The same step reports back on stdout.
. "$PSScriptRoot\package-window.ps1" -Step Select -AppPid $AppPid -Executable $Executable -OutputDir $OutputDir
$queries=@{
  Invalid='not-json'
  Beijing='{"query":{"term":{"user.profile.delivery.region":"北京"}},"sort":[{"created_at":"desc"}]}'
  Paid='{"query":{"term":{"status":"paid"}}}'
}
function Set-EditorSample([string]$Name){
  Invoke-PreviewClick 350 174
  foreach($pair in @(@(8,0x0E0001),@(46,0x1530001))){
    for($i=0;$i -lt 105;$i++){
      Send-PreviewMessage 0x100 $pair[0] $pair[1]
      Send-PreviewMessage 0x101 $pair[0] ($pair[1] -bor 3221225472L)
      Start-Sleep -Milliseconds 5
    }
  }
  Start-Sleep -Milliseconds 160
  foreach($ch in $queries[$Name].ToCharArray()){
    Send-PreviewMessage 0x102 ([int]$ch) 1
    Start-Sleep -Milliseconds 8
  }
  Start-Sleep -Milliseconds 220
}
function Get-EditorStatus($Surface) {
  # Field projection puts status first. Check five visible rows plus a sixth
  # blank one so a result with extra documents cannot accidentally pass.
  foreach ($i in 0..5) {
    $mid=54+($height-84)*0.49+4+37+30+($i+0.5)*33
    if($mid+8 -gt $height-30){throw 'Window too short to verify six rows'}
    $reds=0
    $greens=0
    for($y=[int](($mid-7)*$scale);$y -lt ($mid+7)*$scale;$y++){
      for($x=[int](375*$scale);$x -lt 383*$scale;$x++){
        $pixel=$Surface.GetPixel($x,$y)
        if($pixel.R-$pixel.G -gt 50 -and $pixel.R-$pixel.B -gt 45){$reds++}
        if($pixel.G-$pixel.R -gt 50 -and $pixel.B-$pixel.R -gt 35){$greens++}
      }
    }
    if($reds -gt 5 -and !$greens){'failed'}
    elseif($greens -gt 5 -and !$reds){'paid'}
    else{'none'}
  }
}
function Get-ExitButton($Surface){
  # Only act on the explicitly requested close guard, with its red button
  # at the lower left of the centered dialog. Other forms are left alone.
  $hits=0
  $top=[int]$rect.bottom
  $bottom=0
  for($y=[int](($height/2+10)*$scale);$y -lt ($height/2+88)*$scale;$y++){
    for($x=[int](($width/2-245)*$scale);$x -lt ($width/2-150)*$scale;$x++){
      $pixel=$Surface.GetPixel($x,$y)
      if($pixel.R-$pixel.G -gt 50 -and $pixel.R-$pixel.B -gt 45){
        $hits++
        $top=[Math]::Min($top,$y)
        $bottom=[Math]::Max($bottom,$y)
      }
    }
  }
  if($hits -lt 15 -or $bottom-$top -gt 35*$scale){throw 'Missing unique exit confirmation'}
  ($top+$bottom)/(2*$scale)
}
function Send-EditorEscape {
  Send-PreviewMessage 0x100 27 0x10001
  Send-PreviewMessage 0x101 27 0xc0010001L
}
while($null -ne ($command=[Console]::ReadLine())){
  $response=[ordered]@{step=$command}
  switch -CaseSensitive ($command) {
    {$_ -cin 'Invalid','Beijing','Paid'} { Set-EditorSample $_ }
    'Run' {
      $surface=Read-PreviewSurface ''
      try{$enabled=Test-ButtonPixel $surface.GetPixel([int](($width-178)*$scale),[int](16*$scale))}
      finally{$surface.Dispose()}
      if(!$enabled){throw 'Run button not visible'}
      Invoke-PreviewClick ($width-178) 27
    }
    'NewTab' { Invoke-PreviewClick 442 70 }
    'FirstTab' { Invoke-PreviewClick 320 70 }
    'SecondTab' { Invoke-PreviewClick 500 70 }
    'Stop' { Send-EditorEscape }
    'AskExit' { Send-PreviewMessage 0x10 0 0 }
    'KeepEditing' { Send-EditorEscape }
    'Exit' {
      $surface=Read-PreviewSurface ''
      try{$exitY=Get-ExitButton $surface}finally{$surface.Dispose()}
      Invoke-PreviewClick ($width/2-204) $exitY
    }
    {$_ -cin 'invalid-query','five-orders','waiting','stopped','one-order','restored','exit-guard','back','sample'} {
      $name=if($_ -eq 'sample'){''}else{$_}
      $surface=Read-PreviewSurface $name
      try{
        $response.rows=@(Get-EditorStatus $surface)
        if($_ -eq 'exit-guard'){$response.guarded=(Get-ExitButton $surface) -gt 0}
      }finally{$surface.Dispose()}
    }
    default {throw 'Unknown editor fixture command'}
  }
  [Console]::WriteLine(($response|ConvertTo-Json -Depth 3 -Compress))
  if($command -ceq 'Exit'){break}
}
