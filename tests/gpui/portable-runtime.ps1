#requires -Version 7.0
# Offline check of the exact ZIP payloads with no inherited development PATH.
# The only files tested and launched are current, locally built distributions.
[CmdletBinding()]
param()
$ErrorActionPreference='Stop'
if(!$IsWindows -or ![Environment]::Is64BitProcess){throw 'Use 64-bit PowerShell 7 on Windows'}
$root=(Resolve-Path -LiteralPath "$PSScriptRoot\..\..").Path
$release="$root\release\gpui-rc2"
$objdump="$root\.orca\phase2-tauri\w64devkit\bin\objdump.exe"
$work=(New-Item -ItemType Directory -Path "$root\.orca\gpui-rc2\runtime-$([guid]::NewGuid().ToString('N'))").FullName
$os=[Environment]::GetFolderPath('Windows')
$system=[Environment]::SystemDirectory
if($system -ne "$os\System32"){throw 'Expected the standard System32 folder'}
function Get-SearchDigest([string]$File){(Get-FileHash -LiteralPath $File -Algorithm SHA256).Hash.ToLowerInvariant()}
function Read-SearchImports([string]$File) {
  $facts=@(& $objdump -p $File | Select-String 'file format |^Subsystem\s|Delay Import Directory|DLL Name:')
  if($LASTEXITCODE -or !($facts -match 'file format pei-x86-64') -or
    !($facts -match 'Subsystem\s+00000002\s+\(Windows GUI\)') -or !($facts -match 'Entry d 0+ 0+ Delay Import Directory')){
    throw 'Unexpected architecture, subsystem or delay import directory'
  }
  $imports=@($facts|Where-Object Line -Match 'DLL Name:'|ForEach-Object {
    if($_.Line -notmatch 'DLL Name:\s+([a-zA-Z0-9_.-]+\.dll)\s*$'){throw 'Invalid library name'}
    $Matches[1].ToLowerInvariant()
  }|Sort-Object -Unique)
  if($imports.Count -lt 1 -or ($imports -notcontains 'd3d11.dll') -or ($imports -notcontains 'dwrite.dll')){
    throw 'Expected a native graphical client'
  }
  foreach($name in $imports){
    if($name -match '^api-ms-win-[a-z0-9-]+\.dll$'){continue}
    if(!(Test-Path -LiteralPath "$system\$name" -PathType Leaf)){throw 'Non-system import'}
  }
  return $imports
}

function Test-SearchPortableRuntime([string]$Variant) {
  $source=if($Variant -eq 'stock'){$release}else{"$release\parallel"}
  $exe='searchdbpad-gpui.exe'
  $version=(Get-Item -LiteralPath "$source\$exe").VersionInfo.ProductVersion
  if($version -cne '0.5.0-rc.2'){throw 'Unexpected client version'}
  $name="SearchDBPad-GPUI-$version-x64.zip"
  $zip="$source\$name"
  $digest=Get-SearchDigest "$source\$exe"
  $zipDigest=Get-SearchDigest $zip
  $proof=Get-Content -LiteralPath "$source\SHA256SUMS.txt"
  if($proof[0] -cne "$digest  $exe" -or $proof[1] -cne "$zipDigest  $name"){throw 'Package mismatch'}
  $fresh=(New-Item -ItemType Directory -Path "$work\$Variant").FullName
  $program="$fresh\$exe"
  $archive=[IO.Compression.ZipFile]::OpenRead($zip)
  try{
    if($archive.Entries.Count -ne 1 -or $archive.Entries[0].FullName -cne $exe){throw 'Expected single executable'}
    [IO.Compression.ZipFileExtensions]::ExtractToFile($archive.Entries[0],$program,$false)
  }finally{$archive.Dispose()}
  if((Get-SearchDigest $program) -cne $digest){throw 'Different extracted binary'}
  $imports=@(Read-SearchImports $program)
  $profile=(New-Item -ItemType Directory -Path "$work\profile-$Variant").FullName
  $info=[Diagnostics.ProcessStartInfo]::new($program)
  $info.UseShellExecute=$false
  $info.WorkingDirectory=$fresh
  $info.Environment.Clear()
  $info.Environment['SystemRoot']=$info.Environment['WINDIR']=$os
  $info.Environment['PATH']="$system;$os"
  # Driver and input-method modules can expand these independently of PATH.
  # Keep the Windows drive and redirect global cache variables in this child.
  $info.Environment['SystemDrive']=[IO.Path]::GetPathRoot($os).TrimEnd('\')
  $info.Environment['ProgramData']=$info.Environment['ALLUSERSPROFILE']=(New-Item -ItemType Directory -Path "$profile\ProgramData").FullName
  $info.RedirectStandardError=$true
  $info.Environment['USERPROFILE']=$profile
  foreach($name in 'APPDATA','LOCALAPPDATA','TEMP'){
    $info.Environment[$name]=(New-Item -ItemType Directory -Path "$profile\$name").FullName
  }
  $info.Environment['TMP']=$info.Environment['TEMP']
  $child=[Diagnostics.Process]::Start($info)
  try{
    $diagnostics=$child.StandardError.ReadToEndAsync()
    $deadline=[DateTime]::UtcNow.AddSeconds(18)
    do{
      Start-Sleep -Milliseconds 150
      $child.Refresh()
      if($child.HasExited){throw 'Unexpected client exit'}
      if([DateTime]::UtcNow -gt $deadline){throw 'No main window in time'}
    }while(!$child.MainWindowHandle -or !$child.Responding)
    Start-Sleep -Milliseconds 1500
    $child.Refresh()
    if($child.MainModule.FileName -ne $program -or !$child.Responding){throw 'Expected a responsive unpacked program'}
    # Only retain counts and the names of directly imported dependencies.
    # Do not retain machine-specific paths or third-party module names.
    $modules=@($child.Modules |Where-Object {$_.FileName -ne $program})
    $other=@($modules|Where-Object {!$_.FileName.StartsWith("$os\",[StringComparison]::OrdinalIgnoreCase)})
    $forbidden=@($modules|Where-Object {$_.ModuleName -match '^(electron|node|webview2loader|libgcc|libstdc\+\+|libwinpthread)([._-]|$)'})
    $required=@('d3d11.dll','dwrite.dll','dxgi.dll','icuuc.dll')
    if($forbidden.Count -or ($required|Where-Object {$modules.ModuleName -notcontains $_})){throw 'Unexpected set of loaded libraries'}
    if(!$child.CloseMainWindow() -or !$child.WaitForExit(12000) -or $child.ExitCode -ne 0){throw 'Expected normal close'}
    if((Get-SearchDigest $program) -cne $digest -or @(Get-ChildItem -LiteralPath $fresh -Force).Count -ne 1){
      throw 'Portable program changed its application directory'
    }
    Write-Host "PASS $Variant $($imports.Count) imports, $($modules.Count) loaded modules, $($other.Count) outside Windows"
    [ordered]@{variant=$Variant;version=$version;sha256=$digest;zipSha256=$zipDigest;nativeGui64=$true
      imports=$imports;contracts=@($imports|Where-Object {$_ -like 'api-ms-win-*'}).Count
      systemOnlyPath=$true;loaded=$modules.Count;outsideWindows=$other.Count;required=$required
      singleFile=$true;responsive=$true;exit=$child.ExitCode
      pngWarnings=[regex]::Matches($diagnostics.GetAwaiter().GetResult(),'libpng warning: iCCP: known incorrect sRGB profile').Count}
  }finally{
    if(!$child.HasExited){$child.Kill();[void]$child.WaitForExit(6000)}
    $child.Dispose()
  }
}
$checks=@(Test-SearchPortableRuntime 'stock';Test-SearchPortableRuntime 'parallel')
if(($checks[0].imports -join '|') -cne ($checks[1].imports -join '|')){throw 'Review changed dependencies between builds'}
$report=[ordered]@{scriptSha256=Get-SearchDigest $PSCommandPath;os=[Environment]::OSVersion.Version.ToString();checks=$checks}
$report|ConvertTo-Json -Depth 5 | Set-Content -LiteralPath "$work\runtime.json" -Encoding utf8NoBOM
Copy-Item -LiteralPath "$work\runtime.json" -Destination "$release\evidence\checks\runtime.json"
