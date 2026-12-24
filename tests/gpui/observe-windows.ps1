#requires -Version 5.1
# Read-only installed-state check for an authorized clean Windows test system.
# The offline lifecycle harness supplies a test id. In that mode this script
# only checks the sandbox files and never opens a registry key or Start Menu.
[CmdletBinding(DefaultParameterSetName='InstalledSystem')]
param(
  [Parameter(Mandatory)][ValidateSet('Installed','Removed')][string]$State,
  [Parameter(Mandatory,ParameterSetName='Fixture')][ValidatePattern('^install-[0-9a-f]{32}$')][string]$Fixture,
  [Parameter(ParameterSetName='Fixture')][switch]$Prior
)
$ErrorActionPreference='Stop'
if(![Environment]::Is64BitProcess -or ![Environment]::Is64BitOperatingSystem -or
   ($PSVersionTable.PSVersion.Major -gt 5 -and !$IsWindows)){throw 'Requires 64-bit Windows PowerShell'}
$manifest=Get-Content -LiteralPath "$PSScriptRoot\payload.json" -Encoding UTF8 -Raw | ConvertFrom-Json
$expectedVersion=$manifest.version
$expectedHash=$manifest.executable
if($expectedVersion -notmatch '^0\.5\.0-rc\.\d+$' -or $expectedHash -notmatch '^[0-9a-f]{64}$'){throw 'Invalid kit information'}
$kind='user'
$values=@{}
$keyExists=$false
if($PSCmdlet.ParameterSetName -eq 'Fixture'){
  $kind='isolated'
  $folder=Join-Path $PSScriptRoot $Fixture
  if((Get-Content -LiteralPath "$folder\sdbp.setup-test" -Raw) -cne $Fixture){throw 'Missing installation fixture'}
  $directory="$folder\Sandbox Native"
  $shortcut="$folder\SearchDBPad Native.lnk"
  $entry="$folder\sandbox-registration.ini"
  $keyExists=Test-Path -LiteralPath $entry
  if($keyExists){
    $bytes=[IO.File]::ReadAllBytes($entry)
    if($bytes[0] -ne 255 -or $bytes[1] -ne 254){throw 'Expected a Unicode registration fixture'}
    foreach($line in (Get-Content -LiteralPath $entry -Encoding Unicode)){
      if($line -match '^([^=]+)=(.*)$'){$values.Add($Matches[1],$Matches[2])}
    }
  }
  if($Prior){
    $expectedVersion='0.5.0-preview.8'
    $expectedHash=$manifest.prior
  }
} else {
  $local=[Environment]::GetFolderPath('LocalApplicationData')
  $programs=[Environment]::GetFolderPath('Programs')
  foreach($p in @($local,$programs)){
    if($p -notmatch '^[a-z]:\\' -or [IO.DriveInfo]::new([IO.Path]::GetPathRoot($p)).DriveType -ne 'Fixed'){
      throw 'Redirected profile folders are outside this test'
    }
  }
  $directory="$local\Programs\SearchDBPad Native"
  $shortcut="$programs\SearchDBPad Native.lnk"
  $view=[Microsoft.Win32.RegistryView]::Registry32
  $base=[Microsoft.Win32.RegistryKey]::OpenBaseKey([Microsoft.Win32.RegistryHive]::CurrentUser,$view)
  try {
    $subkey=$base.OpenSubKey('Software\Microsoft\Windows\CurrentVersion\Uninstall\SearchDBPad.Native',$false)
    $keyExists=$null -ne $subkey
    if($keyExists){
      try {
        foreach($field in @('Product','InstallLocation','DisplayName','DisplayVersion','DisplayIcon','UninstallString','NoModify','NoRepair')){
          $expectedKind=if($field -in 'NoModify','NoRepair'){'DWord'}else{'String'}
          if($subkey.GetValueKind($field).ToString() -ne $expectedKind){throw "Wrong registry value type for $field"}
          $values[$field]=$subkey.GetValue($field,$null,[Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
        }
      }finally{$subkey.Dispose()}
    }
  }finally{$base.Dispose()}
}
$exe="$directory\searchdbpad-gpui.exe"
$uninstall="$directory\Uninstall.exe"
$meta="$directory\native.ini"
$parts=@($exe,$uninstall,$meta,$shortcut)
if($State -eq 'Installed'){
  if(!$keyExists){throw 'Missing current-user uninstall entry'}
  foreach($item in $parts){
    $file=Get-Item -LiteralPath $item
    if($file.Attributes -band [IO.FileAttributes]::ReparsePoint -or $file.PSIsContainer -or !$file.Length){throw 'Missing or redirected component'}
  }
  $expected=[ordered]@{
    Product='SearchDBPad.GPUI.User.v1'
    InstallLocation=$directory
    DisplayName='SearchDBPad Native'
    DisplayVersion=$expectedVersion
    DisplayIcon=$exe
    UninstallString='"'+$uninstall+'"'
    NoModify='1'
    NoRepair='1'
  }
  foreach($field in $expected.Keys){
    if([string]$values[$field] -cne $expected[$field]){throw "Unexpected uninstall entry field: $field"}
  }
  $fields=Get-Content -LiteralPath $meta
  foreach($pair in @("Version=$expectedVersion","Scope=$kind","Product=$($expected.Product)")){
    if($pair -cnotin $fields){throw 'Application identity mismatch'}
  }
  if((Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash -ne $expectedHash){throw 'Executable does not match this kit'}
  # WScript.Shell loses characters outside the current code page in both
  # the link and the target path. Read the existing Unicode shell item only.
  $shell=New-Object -ComObject Shell.Application
  $parent=$item=$link=$null
  try{
    $parent=$shell.NameSpace([IO.Path]::GetDirectoryName($shortcut))
    $item=$parent.ParseName([IO.Path]::GetFileName($shortcut))
    $link=$item.GetLink
    if($link.Path -ne $exe -or $link.Arguments -or $link.Description -cne $expected.DisplayName){throw 'Shortcut identity or arguments differ'}
  }finally{
    foreach($obj in @($link,$item,$parent,$shell)){
      if($null -ne $obj){[void][Runtime.InteropServices.Marshal]::ReleaseComObject($obj)}
    }
  }
} else {
  if($keyExists){throw 'An uninstall entry is still present'}
  foreach($item in $parts){
    if(Test-Path -LiteralPath $item){throw 'A registered component is still present'}
  }
}
[pscustomobject]@{ok=$true;scope=$kind;state=$State;kitVersion=$manifest.version;version=if($State -eq 'Installed'){$expectedVersion}else{$null};
  observedUtc=[datetime]::UtcNow.ToString('o');windowsBuild=[Environment]::OSVersion.Version.ToString()}
