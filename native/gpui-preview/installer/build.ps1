# PowerShell 7. Local packaging only, never starts the installer.
[CmdletBinding()]
param(
  [Parameter(Mandatory)][string]$Binary,
  [Parameter(Mandatory)][string]$Destination,
  [switch]$PriorFixture
)
$ErrorActionPreference='Stop'
$project=(Resolve-Path "$PSScriptRoot\..\..\..").Path
$bin=(Resolve-Path -LiteralPath $Binary).Path
$out=(Resolve-Path -LiteralPath $Destination).Path
if ([IO.Path]::GetFileName($bin) -ne 'searchdbpad-gpui.exe'){throw 'Expected the native Windows production executable'}
$version=(Get-Item -LiteralPath $bin).VersionInfo.ProductVersion
if($PriorFixture){
    if ((Get-FileHash -LiteralPath $bin).Hash -ne '285940ea30ff5a0f6a0227f238c5397f8b2f541087e324d8b71fab819da4f435' -or
        !$out.StartsWith("$project\.orca\gpui-rc2\",[StringComparison]::OrdinalIgnoreCase)){
        throw 'The historical rehearsal is limited to the known development payload and isolated build tree'
    }
    $version='0.5.0-preview.8'
}
if ($version -notmatch '^(\d+)\.(\d+)\.(\d+)(?:-[a-z]+\.(\d+))?$'){throw 'Missing native product version'}
$numbers=$Matches[1],$Matches[2],$Matches[3],([int]$Matches[4]) -join '.'
if (!$PriorFixture -and (Get-Item -LiteralPath $bin).VersionInfo.FileDescription -ne 'SearchDBPad Native'){
    throw 'Refusing to package the test driver'
}
$dest="$out\SearchDBPad-Native-$version-x64-Setup.exe"
$compiler="$project\.orca\phase2-tauri\w64devkit\bin\makensis.exe"
if (!(Test-Path -LiteralPath $compiler)){ $compiler=(Get-Command makensis.exe -CommandType Application).Source }
$flags=@()
if($PriorFixture){$flags+='/DPRIOR_FIXTURE'}
& $compiler /V2 /INPUTCHARSET UTF8 @flags "/DVERSION=$version" "/DNUMBERS=$numbers" "/DSETUP=$dest" "/DPAYLOAD=$bin" "$PSScriptRoot\setup.nsi" | Out-Host
if ($LASTEXITCODE -or !(Test-Path -LiteralPath $dest)) {throw 'Native installer build failed'}
if ((Get-Item -LiteralPath $dest).VersionInfo.ProductVersion -ne $version) {throw 'Installer version does not match the payload'}
$dest
