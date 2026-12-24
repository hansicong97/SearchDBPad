#requires -Version 5.1
# Standalone offline Windows x64 check. Extract the kit to a short writable
# path first. No server, registry, Start Menu or user profile access.
[CmdletBinding()]
param()
$ErrorActionPreference='Stop'
if(!$IsWindows -and $PSVersionTable.PSVersion.Major -gt 5){throw 'Run on Windows'}
if(![Environment]::Is64BitProcess -or ![Environment]::UserInteractive){throw 'Use x64 PowerShell in an interactive desktop'}
if(!$PSScriptRoot -or $PSScriptRoot.StartsWith('\\') -or $PSScriptRoot.Length -gt 145){throw 'Extract to a short, writable local directory'}
$work=$PSScriptRoot
$manifest=Get-Content -LiteralPath "$work\payload.json" -Encoding UTF8 -Raw|ConvertFrom-Json
$version=$manifest.version
$hash=$manifest.executable
$oldHash='285940ea30ff5a0f6a0227f238c5397f8b2f541087e324d8b71fab819da4f435'
if($version -notmatch '^0\.5\.0-rc\.\d+$' -or $hash -notmatch '^[0-9a-f]{64}$' -or $manifest.prior -ne $oldHash){throw 'Unexpected kit version'}
$priorZip='4a2a14adc8082ca61bc7a7244e0b97e4d358d29f211c3732defe6a3395575f48'
$setup="$work\current.setup"
$priorSetup="$work\prior.fixture"
foreach($file in @('current.setup','prior.fixture','current.zip','prior.zip')){
  $source=Get-Item -LiteralPath "$work\$file"
  if($source.Attributes -band [IO.FileAttributes]::ReparsePoint -or (Get-FileHash -LiteralPath $source.FullName).Hash -ne $manifest.files.$file){throw "File changed or missing: $file"}
}
if($manifest.files.'prior.zip' -ne $priorZip){throw 'Wrong historical ZIP'}
Add-Type -AssemblyName System.IO.Compression.FileSystem
Add-Type -AssemblyName System.Drawing
if(!('SearchKitWindow' -as [type])){
  Add-Type @'
using System;
using System.Runtime.InteropServices;
public static class SearchKitWindow {
  [StructLayout(LayoutKind.Sequential)] public struct Rect {public int x,y,right,bottom;}
  [DllImport("user32")] public static extern IntPtr SetThreadDpiAwarenessContext(IntPtr id);
  [DllImport("user32")] public static extern uint GetDpiForWindow(IntPtr h);
  [DllImport("user32")] public static extern bool PrintWindow(IntPtr h,IntPtr dc,int flags);
  [DllImport("user32")] public static extern bool GetClientRect(IntPtr h, out Rect r);
  [DllImport("user32")] public static extern bool GetWindowRect(IntPtr h, out Rect r);
  [DllImport("user32")] public static extern bool SetWindowPos(IntPtr h,IntPtr after,int x,int y,int w,int height,int flags);
  [DllImport("user32")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32")] public static extern bool PostMessage(IntPtr h, int msg, IntPtr w, IntPtr l);
}
'@
}
$windows=[Collections.Generic.List[object]]::new()
function Save-SearchWindow($Client,[string]$Name,[int]$Width,[int]$Height,[switch]$ChangeTheme){
  $priorDpi=[SearchKitWindow]::SetThreadDpiAwarenessContext(-4)
  try {
    $h=$Client.MainWindowHandle
    $ownerId=[uint32]0
    [void][SearchKitWindow]::GetWindowThreadProcessId($h,[ref]$ownerId)
    if(!$h -or $Client.HasExited -or $Client.Id -ne $ownerId){throw 'Test process no longer owns window'}
    $rect=New-Object SearchKitWindow+Rect
    $frame=New-Object SearchKitWindow+Rect
    $dpi=[SearchKitWindow]::GetDpiForWindow($h)
    $scale=$dpi/96
    if(!$dpi -or ![SearchKitWindow]::GetClientRect($h,[ref]$rect) -or ![SearchKitWindow]::GetWindowRect($h,[ref]$frame)){throw 'Window bounds missing'}
    $dx=[int]($Width*$scale)+$frame.right-$frame.x-$rect.right
    $dy=[int]($Height*$scale)+$frame.bottom-$frame.y-$rect.bottom
    if(![SearchKitWindow]::SetWindowPos($h,0,0,0,$dx,$dy,22)){throw 'Resize failed'}
    Start-Sleep -Milliseconds 580
    if(![SearchKitWindow]::GetClientRect($h,[ref]$rect) -or $rect.right -lt 600 -or $rect.bottom -lt 400){throw 'Incomplete client area'}
    $bmp=New-Object Drawing.Bitmap($rect.right,$rect.bottom)
    try {
      $g=[Drawing.Graphics]::FromImage($bmp)
      $dc=$g.GetHdc()
      try {if(![SearchKitWindow]::PrintWindow($h,$dc,3)){throw 'PrintWindow failed'}}
      finally {$g.ReleaseHdc($dc);$g.Dispose()}
      $colors=@{}
      for($y=10;$y -lt $rect.bottom;$y+=9){
        for($x=10;$x -lt $rect.right;$x+=7){$colors[$bmp.GetPixel($x,$y).ToArgb()]=$true}
      }
      if($colors.Count -lt 12){throw 'No usable rendered frame'}
      $file="$Name.png"
      $bmp.Save("$run\$file",[Drawing.Imaging.ImageFormat]::Png)
    }finally{$bmp.Dispose()}
    $windows.Add([ordered]@{file=$file;dpi=$dpi;requestedLogical=@($Width,$Height);pixels=@($rect.right,$rect.bottom);sha256=(Get-FileHash -LiteralPath "$run\$file").Hash})
    if($ChangeTheme){
      # Top-right appearance button of the new, unconnected portable build.
      # Only this child receives the messages. Never change a Windows setting.
      if($Client.HasExited -or $Client.MainWindowHandle -ne $h){throw 'Window changed'}
      $point=([int](26*$scale) -shl 16) -bor ($rect.right-[int](46*$scale))
      foreach($msg in @(0x200,0x201,0x202)){
        if(![SearchKitWindow]::PostMessage($h,$msg,[int]($msg -eq 0x201),$point)){throw 'Theme click failed'}
        Start-Sleep -Milliseconds 80
      }
      Start-Sleep -Milliseconds 1000
    }
  } finally {if($priorDpi -ne [intptr]::Zero){[void][SearchKitWindow]::SetThreadDpiAwarenessContext($priorDpi)}}
}
$token='install-'+[guid]::NewGuid().ToString('N')
$run=(New-Item -ItemType Directory -Path "$work\$token").FullName
$profileDir="$run\profile"
$local="$profileDir\Local"
$roaming="$profileDir\Roaming"
$install="$run\Sandbox Native"
$exe="$install\searchdbpad-gpui.exe"
$temp="$run\tmp"
$results=[Collections.Generic.List[string]]::new()
$runIds=[Collections.Generic.List[int]]::new()
$warnings=[ordered]@{colorProfile=0;otherLines=0}
foreach ($folder in @($profileDir,$local,$roaming,$temp,"$roaming\SearchDBPad","$local\SearchDBPad.Native","$local\SearchDBPad.Tauri")){
  New-Item -ItemType Directory -Path $folder|Out-Null
}
$electron="$roaming\SearchDBPad\untouched.test"
$tauri="$local\SearchDBPad.Tauri\untouched.test"
$library="$local\SearchDBPad.Native\library.secure"
foreach ($stamp in @($electron,$tauri,"$run\sdbp.setup-test")) {Set-Content -LiteralPath $stamp -Value $token -NoNewline}
$libraryHash=$null
Copy-Item -LiteralPath $setup -Destination "$run\Setup.exe"
Copy-Item -LiteralPath $priorSetup -Destination "$run\Before.exe"
function Test-SearchSetup([bool]$Condition,[string]$Message){
  if(!$Condition){throw $Message}
  $results.Add($Message)
  Write-Host "OK $Message"
}
function Assert-SearchProfiles {
  if((Get-Content -LiteralPath $electron -Raw) -ne $token -or
     (Get-Content -LiteralPath $tauri -Raw) -ne $token -or
     ($libraryHash -and (Get-FileHash -LiteralPath $library).Hash -ne $libraryHash)) {throw 'A protected test profile was modified'}
}
function Start-SearchChild([string]$BinaryPath,[string]$Arguments,[bool]$Visible=$false,[string]$LocalRoot=$local){
  $checked=(Resolve-Path -LiteralPath $BinaryPath).Path
  if(!$checked.StartsWith("$run\",[StringComparison]::OrdinalIgnoreCase) -or !(Test-Path -LiteralPath "$run\sdbp.setup-test")){throw 'Not an owned setup fixture'}
  $start=[Diagnostics.ProcessStartInfo]::new($checked,$Arguments)
  $start.UseShellExecute=$false
  # Keep the terminal readable. Retain counts only, never diagnostic text.
  $start.RedirectStandardError=$Visible
  $start.WorkingDirectory=$run
  if(!$Visible){$start.WindowStyle='Hidden';$start.CreateNoWindow=$true}
  foreach ($key in @('SDBP_GP_DIR','SDBP_GP_TEST_AUTH','SDBP_FIXTURE_SECRET')){[void]$start.EnvironmentVariables.Remove($key)}
  $start.EnvironmentVariables['APPDATA']=$roaming
  if(!$LocalRoot.StartsWith("$run\",[StringComparison]::OrdinalIgnoreCase)){throw 'Isolated LocalAppData required'}
  $start.EnvironmentVariables['LOCALAPPDATA']=$LocalRoot
  $start.EnvironmentVariables['TEMP']=$start.EnvironmentVariables['TMP']=$temp
  $process=[Diagnostics.Process]::Start($start)
  $runIds.Add($process.Id)
  return $process
}
function Invoke-SearchSetup([string]$Program='Setup.exe',[string]$Flags='', [int]$Expected=0){
  $child=Start-SearchChild "$run\$Program" "/S /ISOLATED $Flags"
  try{
    if(!$child.WaitForExit(90000)){$child.Kill();throw 'Installer timeout'}
    if($child.ExitCode -ne $Expected){throw "Installer exit $($child.ExitCode) expected $Expected at step $($results.Count)"}
  }finally{$child.Dispose()}
  Assert-SearchProfiles
}
$shortcut="$run\SearchDBPad Native.lnk"
$entry="$run\sandbox-registration.ini"
function Assert-SearchEntry([string]$ExpectedVersion,[string]$Step){
  $observation=& "$work\observe-windows.ps1" -Fixture $token -State Installed -Prior:($ExpectedVersion -ne $version)
  Test-SearchSetup ($observation.ok -and $observation.scope -ceq 'isolated' -and $observation.version -ceq $ExpectedVersion) $Step
}
function Invoke-SearchUninstall {
  $name="remove-$($results.Count).exe"
  if ((Get-Content -LiteralPath "$install\native.ini" -Raw) -notmatch 'Scope=isolated'){throw 'Refusing non-isolated uninstall'}
  # Run the same NSIS uninstaller from a sibling copy, so the process whose
  # exit code we observe is the one executing the uninstall section.
  Copy-Item -LiteralPath "$install\Uninstall.exe" -Destination "$run\$name"
  Invoke-SearchSetup $name "_?=$install"
  Test-SearchSetup (!(Test-Path -LiteralPath $exe) -and !(Test-Path -LiteralPath "$install\Uninstall.exe") -and !(Test-Path -LiteralPath "$install\native.ini")) 'uninstalled owned files and preserved all three profile fixtures'
}
function Test-SearchLaunch([string]$Name,[string]$Program=$exe){
  $localRoot=$local
  if($Name -eq 'fresh'){$localRoot=(New-Item -ItemType Directory -Path "$run\fresh").FullName}
  if($Name -eq 'portable-fresh'){$localRoot=(New-Item -ItemType Directory -Path "$run\portable-profile").FullName}
  $client=Start-SearchChild $Program '' $true $localRoot
  try{
    $stderr=$client.StandardError.ReadToEndAsync()
    $deadline=[datetime]::UtcNow.AddSeconds(25)
    while([datetime]::UtcNow -lt $deadline -and !$client.HasExited){
      $client.Refresh()
      if($client.MainWindowHandle -ne [IntPtr]::Zero -and $client.Responding){break}
      Start-Sleep -Milliseconds 80
    }
    if($client.HasExited -or !$client.MainWindowHandle){throw 'No installed window'}
    Start-Sleep -Milliseconds 520
    if($Name -eq 'fresh' -and !(Test-Path -LiteralPath "$localRoot\SearchDBPad.Native")){throw 'Missing independent data directory'}
    if($Name -eq 'upgraded'){
      Save-SearchWindow $client 'installed' 1366 768
      Save-SearchWindow $client 'installed-large' 1920 1080
    }
    if($Name -eq 'portable-fresh'){Save-SearchWindow $client 'portable' 1366 768 -ChangeTheme}
    if($Name -eq 'portable-upgraded'){Save-SearchWindow $client 'portable-large' 1920 1080}
    if(!$client.CloseMainWindow() -or !$client.WaitForExit(18000) -or $client.ExitCode){throw 'Installed app did not exit cleanly'}
    if(!$stderr.Wait(3500)){throw 'Incomplete client diagnostics'}
    foreach($line in ($stderr.Result -split '\r?\n')){
      if($line -match '^libpng warning: iCCP: known incorrect sRGB profile\s*$'){$warnings.colorProfile++}
      elseif($line.Trim()){$warnings.otherLines++}
    }
    Assert-SearchProfiles
    Test-SearchSetup $true "opened and closed the $Name production executable without connecting"
  }finally{
    if(!$client.HasExited){$client.Kill();[void]$client.WaitForExit(5000)}
    $client.Dispose()
  }
}

function Expand-SearchPortable([string]$Zip,[string]$Slot,[string]$ExpectedHash) {
  $destination=(New-Item -ItemType Directory -Path "$run\$Slot").FullName
  $program="$destination\searchdbpad-gpui.exe"
  $zipFile=[IO.Compression.ZipFile]::OpenRead("$work\$Zip")
  try {
    if($zipFile.Entries.Count -ne 1 -or $zipFile.Entries[0].FullName -cne 'searchdbpad-gpui.exe' -or $zipFile.Entries[0].Length -gt 250MB){throw 'Unexpected portable payload'}
    [IO.Compression.ZipFileExtensions]::ExtractToFile($zipFile.Entries[0],$program,$false)
  } finally {$zipFile.Dispose()}
  if((Get-FileHash -LiteralPath $program).Hash -ne $ExpectedHash){throw 'Portable binary did not match manifest'}
  $program
}

function Remove-SearchPortable([string]$Path,[string]$ExpectedHash){
  $target=(Resolve-Path -LiteralPath $Path).Path
  if($target -ne "$run\Portable current\searchdbpad-gpui.exe" -or
     (Get-FileHash -LiteralPath $target).Hash -ne $ExpectedHash -or
     (Get-Content -LiteralPath "$run\sdbp.setup-test" -Raw) -ne $token){throw 'Refusing to remove a non-fixture file'}
  Remove-Item -LiteralPath $target
  Assert-SearchProfiles
  Test-SearchSetup (!(Test-Path -LiteralPath $target)) 'removed just the owned portable executable and retained all profiles'
}

Write-Host "Isolated rehearsal $token"
$previousZipExe=Expand-SearchPortable 'prior.zip' 'Portable previous' $oldHash
$currentZipExe=Expand-SearchPortable 'current.zip' 'Portable current' $hash
$info=(Get-Item -LiteralPath $currentZipExe).VersionInfo
if($info.ProductVersion -ne $version -or $info.FileDescription -ne 'SearchDBPad Native'){throw 'Wrong native build'}
Test-SearchSetup $true 'validated both single-EXE archives and their production hashes'
Test-SearchLaunch 'portable-fresh' $currentZipExe
$themeLibrary="$run\portable-profile\SearchDBPad.Native\library.secure"
if(!(Test-Path -LiteralPath $themeLibrary)){throw 'New application theme was not saved'}
$profileSource='local theme only'
if(Test-Path -LiteralPath "$work\test-only\library.secure") {
  # Added after unpacking in the local development rehearsal only. A kit
  # handed to a tester never contains a user library or a credential file.
  $profileSource='synthetic lab workbench'
  Copy-Item -LiteralPath "$work\test-only\library.secure" -Destination $library
} else {
  Copy-Item -LiteralPath $themeLibrary -Destination $library
}
$libraryHash=(Get-FileHash -LiteralPath $library).Hash
Test-SearchSetup $true 'created an account-protected preference from a real desktop click'
Test-SearchLaunch 'portable-prior' $previousZipExe
Test-SearchLaunch 'portable-upgraded' $currentZipExe
Test-SearchLaunch 'portable-rollback' $previousZipExe
Remove-SearchPortable $currentZipExe $hash
$reinstalledZipExe=Expand-SearchPortable 'current.zip' 'Portable reinstalled' $hash
Test-SearchLaunch 'portable-reinstalled' $reinstalledZipExe

Invoke-SearchSetup
Test-SearchSetup ((Get-FileHash -LiteralPath $exe).Hash -eq $hash -and !(Test-Path "$install\prior.exe")) 'first installation verified from production SHA-256'
Assert-SearchEntry $version 'created matching project-only link and isolated uninstall entry'
Test-SearchLaunch 'fresh'
Invoke-SearchUninstall
$removed=& "$work\observe-windows.ps1" -Fixture $token -State Removed
Test-SearchSetup ($removed.ok -and $removed.scope -ceq 'isolated' -and !$removed.version) 'removed owned link and isolated uninstall entry'
Invoke-SearchSetup 'Before.exe'
Test-SearchSetup ((Get-FileHash -LiteralPath $exe).Hash -eq $oldHash) 'installed the pinned preview.8 payload using the new test installer'
Test-SearchLaunch 'prior'
$lock=[IO.File]::Open($exe,'Open','Read','Read')
try{Invoke-SearchSetup 'Setup.exe' '' 2}finally{$lock.Dispose()}
Test-SearchSetup ((Get-FileHash -LiteralPath $exe).Hash -eq $oldHash -and !(Test-Path "$install\prior.exe")) 'locked application prevented upgrade before touching the retained version'
$pending="$install\native.pending"
Set-Content -LiteralPath $pending -Value $token -NoNewline
Invoke-SearchSetup 'Setup.exe' '' 2
Test-SearchSetup ((Get-FileHash -LiteralPath $exe).Hash -eq $oldHash -and (Get-Content -LiteralPath $pending -Raw) -eq $token) 'interrupted staging file blocked a new upgrade safely'
if((Resolve-Path -LiteralPath $pending).Path -ne "$run\Sandbox Native\native.pending"){throw 'Unexpected staging path'}
Move-Item -LiteralPath $pending -Destination "$run\incomplete.test"
Invoke-SearchSetup
Test-SearchSetup ((Get-FileHash -LiteralPath $exe).Hash -eq $hash -and (Get-FileHash "$install\prior.exe").Hash -eq $oldHash) 'upgrade placed the verified new payload and retained preview.8'
Assert-SearchEntry $version 'upgrade updated isolated version and retained the correct shortcut target'
Test-SearchLaunch 'upgraded'
$lock=[IO.File]::Open($exe,'Open','Read','Read')
try {Invoke-SearchSetup 'Setup.exe' '/ROLLBACK' 2} finally {$lock.Dispose()}
Test-SearchSetup ((Get-FileHash -LiteralPath $exe).Hash -eq $hash -and (Get-FileHash "$install\prior.exe").Hash -eq $oldHash) 'locked rollback retained both programs'
Invoke-SearchSetup
Test-SearchSetup ((Get-FileHash "$install\prior.exe").Hash -eq $oldHash) 'same-version repair kept the previous version'
Invoke-SearchSetup 'Setup.exe' '/ROLLBACK'
Test-SearchSetup ((Get-FileHash -LiteralPath $exe).Hash -eq $oldHash -and !(Test-Path "$install\prior.exe")) 'rollback restored the preview.8 payload'
Assert-SearchEntry '0.5.0-preview.8' 'rollback restored the prior version in the isolated uninstall entry'
Test-SearchLaunch 'rolled-back'
Invoke-SearchSetup 'Setup.exe' '/ROLLBACK' 2
Test-SearchSetup ((Get-FileHash -LiteralPath $exe).Hash -eq $oldHash) 'second rollback refused without modifying active payload'
Invoke-SearchSetup
Invoke-SearchUninstall
Invoke-SearchSetup
Test-SearchSetup ((Get-FileHash -LiteralPath $exe).Hash -eq $hash) 'reinstalled after uninstall with the original protected profile'
Test-SearchLaunch 'reinstalled'
# Exercise one conflict at a time so a different preflight cannot hide a miss.
Move-Item -LiteralPath $entry -Destination "$run\owned.ini"
Set-Content -LiteralPath $entry -Value @('[Native]','Product=Other','InstallLocation=Other') -Encoding ascii
$entryHash=(Get-FileHash -LiteralPath $entry).Hash
Invoke-SearchSetup 'Setup.exe' '' 2
Test-SearchSetup ((Get-FileHash -LiteralPath $entry).Hash -eq $entryHash) 'foreign uninstall record blocked repair and was unchanged'
Move-Item -LiteralPath $entry -Destination "$run\foreign.ini"
Move-Item -LiteralPath "$run\owned.ini" -Destination $entry
Move-Item -LiteralPath $shortcut -Destination "$run\owned.lnk"
# Edit a private copy using a Unicode shell API. Verify the two independent
# conflict fixtures before using their return codes as evidence of refusal.
[IO.File]::Copy("$run\owned.lnk",$shortcut,$false)
$shell=New-Object -ComObject Shell.Application
$folderShell=$shell.NameSpace($run)
$link=$folderShell.ParseName([IO.Path]::GetFileName($shortcut)).GetLink
$link.Path="$run\Before.exe"
$link.Save($shortcut)
$changed=$folderShell.ParseName([IO.Path]::GetFileName($shortcut)).GetLink
if($changed.Path -ne "$run\Before.exe" -or $changed.Arguments){throw 'Invalid foreign shortcut fixture'}
$linkHash=(Get-FileHash -LiteralPath $shortcut).Hash
Invoke-SearchSetup 'Setup.exe' '' 2
Test-SearchSetup ((Get-FileHash -LiteralPath $shortcut).Hash -eq $linkHash) 'foreign shortcut target blocked repair and was unchanged'
$link.Path=$exe
$link.Arguments='--different'
$link.Save($shortcut)
$changed=$folderShell.ParseName([IO.Path]::GetFileName($shortcut)).GetLink
if($changed.Path -ne $exe -or $changed.Arguments -cne '--different'){throw 'Invalid argument conflict fixture'}
$linkHash=(Get-FileHash -LiteralPath $shortcut).Hash
Invoke-SearchSetup 'Setup.exe' '' 2
Test-SearchSetup ((Get-FileHash -LiteralPath $shortcut).Hash -eq $linkHash) 'edited shortcut arguments blocked repair and were unchanged'
Move-Item -LiteralPath $shortcut -Destination "$run\edited.lnk"
Move-Item -LiteralPath "$run\owned.lnk" -Destination $shortcut
$unexpected="$install\prior.exe"
if(Test-Path -LiteralPath $unexpected){throw 'Fresh reinstall still has prior.exe'}
Set-Content -LiteralPath $unexpected -Value $token -NoNewline
Invoke-SearchSetup 'Setup.exe' '' 2
Test-SearchSetup ((Get-Content -LiteralPath $unexpected -Raw) -eq $token) 'untracked previous executable blocked repair and was unchanged'
Move-Item -LiteralPath $entry -Destination "$run\verified.ini"
Move-Item -LiteralPath "$run\foreign.ini" -Destination $entry
Move-Item -LiteralPath $shortcut -Destination "$run\verified.lnk"
Move-Item -LiteralPath "$run\edited.lnk" -Destination $shortcut
Set-Content -LiteralPath "$install\unrelated.test" -Value $token -NoNewline
Invoke-SearchUninstall
Test-SearchSetup ((Get-FileHash -LiteralPath $entry).Hash -eq $entryHash -and
  (Get-FileHash -LiteralPath $shortcut).Hash -eq $linkHash -and (Get-Content -LiteralPath $unexpected -Raw) -eq $token) 'uninstall preserved unrelated registration, shortcut and untracked previous file'
Invoke-SearchSetup 'Setup.exe' '' 2
Test-SearchSetup (!(Test-Path $exe) -and (Get-Content "$install\unrelated.test" -Raw) -eq $token) 'unrelated file survived uninstall, foreign directory blocked new installation'
$report=[ordered]@{
  ok=$true;scope='Isolated offline lifecycle, local link and simulated uninstall record. No Start Menu or registry changes. Clean machine status requires independent attestation.'
  version=$version;mode='isolated';run=$token;profileSource=$profileSource;unchangedProfiles=$true
  powershell=$PSVersionTable.PSVersion.ToString();windowsBuild=[Environment]::OSVersion.Version.ToString()
  sha256=$hash;installerSha256=(Get-FileHash -LiteralPath $setup).Hash;previousSha256=$oldHash
  portableSha256=$manifest.files.'current.zip';previousPortableSha256=$priorZip
  observerSha256=(Get-FileHash -LiteralPath "$work\observe-windows.ps1").Hash
  mixedPath=[bool]($run -match '[\u4e00-\u9fff]' -and $run -match '[\uac00-\ud7af]' -and $run.Contains(' '))
  warnings=$warnings
  windows=$windows;checks=$results;processCount=$runIds.Count;completedAt=[datetime]::UtcNow.ToString('o')
}
$utf8=New-Object Text.UTF8Encoding($false)
[IO.File]::WriteAllText("$run\results.json",($report|ConvertTo-Json -Depth 8),$utf8)
# The only hand-off artifact is this allowlisted receipt. Never compress the
# whole run directory, which also holds isolated encrypted profile fixtures.
$receipt="$run\SearchDBPad-Windows-Results.zip"
$paths=@('results.json','installed.png','installed-large.png','portable.png','portable-large.png')
$zip=[IO.Compression.ZipFile]::Open($receipt,[IO.Compression.ZipArchiveMode]::Create)
try{
  foreach($file in $paths){
    $item=Get-Item -LiteralPath "$run\$file"
    if($item.PSIsContainer -or $item.Attributes -band [IO.FileAttributes]::ReparsePoint){throw 'Unexpected receipt input'}
    [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip,$item.FullName,$file)
  }
}finally{$zip.Dispose()}
Write-Host "PASS. Review $token\SearchDBPad-Windows-Results.zip before sharing. Do not share test profiles."
