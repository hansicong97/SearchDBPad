#requires -Version 7.0
# Validate a fresh dist:win in isolation. Bind the existing, hash-checked RC.2
# scenarios to this package without changing the historical suite or its files.
[CmdletBinding()]
param(
  [ValidateSet('All','Prepare','Production','Entry','Editor','SearchTask','Lifecycle','Verify')][string]$Stage='All',
  [ValidateRange(11000,61000)][int]$Port=38910,
  [ValidatePattern('^[a-f0-9]{32}$')][string]$CheckId,
  [string]$ElasticRoot='D:\softwarePV\elasticsearch'
)
$ErrorActionPreference='Stop'
$repo=(Resolve-Path -LiteralPath "$PSScriptRoot\..\..").Path
$prepare=$Stage -in 'Prepare','All'
if($prepare) {
  if($CheckId){throw 'Do not reuse an existing check directory for a new run'}
  $CheckId=[guid]::NewGuid().ToString('N')
} elseif(!$CheckId){throw 'Supply the CheckId printed by Prepare'}
Write-Host "CheckId $CheckId"
$label="windows-check/$CheckId"
$target=Join-Path $repo "release/$label"
$lab=".orca\win-$CheckId"
$tools="$repo\$lab"
$exe='searchdbpad-gpui.exe'
function Get-SearchFileDigest([string]$File){
  $source=Get-Item -LiteralPath $File
  if($source.PSIsContainer -or $source.Attributes -band [IO.FileAttributes]::ReparsePoint){throw 'Expected regular file'}
  (Get-FileHash -LiteralPath $File).Hash.ToLowerInvariant()
}
function Assert-SearchDirectory([string]$Folder) {
  $item=Get-Item -LiteralPath $Folder
  if(!$item.PSIsContainer -or $item.Attributes -band [IO.FileAttributes]::ReparsePoint){throw 'Expected ordinary local folder'}
}
if($prepare){
  [void](New-Item -ItemType Directory -Path $tools)
  [void](New-Item -ItemType Directory -Path "$target\evidence\checks")
  Copy-Item -LiteralPath "$repo\release\windows\latest.json" -Destination "$target\distribution.json"
}
Assert-SearchDirectory $target
Assert-SearchDirectory $tools
$meta=Get-Content -LiteralPath "$target\distribution.json" -Raw |ConvertFrom-Json -AsHashtable
$v=$meta.version
if($meta.action -cne 'Dist' -or $meta.product -cne 'SearchDBPad Native' -or $v -cnotmatch '^0\.5\.0-rc\.\d+$' -or
    $meta.directory -cnotmatch ('^'+[regex]::Escape($v)+'-\d{8}-\d{6}-[a-f0-9]{8}$')){throw 'Run npm run dist:win before verification'}
$src="$repo\release\windows\$($meta.directory)"
Assert-SearchDirectory $src
Assert-SearchDirectory "$src\win-unpacked"
$zip="SearchDBPad-GPUI-$v-x64.zip"
$setup="SearchDBPad-Native-$v-x64-Setup.exe"
$names=@("win-unpacked/$exe",$zip,$setup)
if(($meta.files.Keys -join '|') -cne ($names -join '|')){throw 'Unexpected distribution files'}
$lines=Get-Content -LiteralPath "$src\SHA256SUMS.txt" -Encoding ascii
if($lines.Count -ne $names.Count){throw 'Unexpected checksum count'}
$proof=@(foreach($key in $names) {
  $hash=$meta.files[$key]
  if($hash -cnotmatch '^[\da-f]{64}$' -or $hash -cne (Get-SearchFileDigest "$src\$key") -or "$hash  $key" -cnotin $lines){throw 'Distribution hash mismatch'}
  "$hash  $([IO.Path]::GetFileName($key))"
})
if($prepare){
  # Use the actual portable ZIP, not a build with probe features.
  $file=[IO.Compression.ZipFile]::OpenRead("$src\$zip")
  try{
    if($file.Entries.Count -ne 1 -or $file.Entries[0].FullName -cne $exe -or
        $file.Entries[0].Length -ne (Get-Item -LiteralPath "$src\win-unpacked\$exe").Length){throw 'Unexpected payload'}
    [IO.Compression.ZipFileExtensions]::ExtractToFile($file.Entries[0],"$target\$exe",$false)
  }finally{$file.Dispose()}
  Copy-Item -LiteralPath "$src\$zip","$src\$setup" -Destination $target
  $proof|Set-Content -LiteralPath "$target\SHA256SUMS.txt" -Encoding ascii
}
foreach($key in $names){
  if((Get-SearchFileDigest "$target\$([IO.Path]::GetFileName($key))") -cne $meta.files[$key]){throw 'Payload or copy changed'}
}
$info=(Get-Item -LiteralPath "$target\$exe").VersionInfo
if($info.ProductVersion -cne $v -or $info.FileDescription -cne 'SearchDBPad Native'){throw 'Wrong executable'}
if($Stage -ne 'Verify' -and (Get-SearchFileDigest "$repo\.orca\windows\out\release\$exe") -cne $meta.files["win-unpacked/$exe"]){throw 'The current native build differs from this package'}

# The fixture scripts also hash each other. Use a private copy at the same
# depth, changing only paths. Compare each byte to the expected copy on rerun.
$sources=@('servers.ps1','solr-cloud.ps1','matrix.ps1','production.cjs','same-node.cjs',
  'cross.cjs','gp.cjs','package-window.ps1','package-driver.cjs','verify-matrix.cjs',
  'release-editor.ps1','release-editor.cjs','editor-window.ps1','search-task.cjs','search-task.ps1',
  'replacement-checks.cjs','cancel-report.cjs','accept-windows.ps1','observe-windows.ps1',
  'install.ps1','verify-receipt.ps1','receipt-tests.ps1','windows-check.md','lifecycle-checks.json')
foreach($name in $sources){
  $content=[IO.File]::ReadAllText("$PSScriptRoot\$name")
  if($name -eq 'install.ps1'){
    # Keep the old synthetic profile reference as an input for restoration.
    $content=$content.Replace('$release="$project\release\gpui-rc2"','$release="$project\release\'+$label.Replace('/','\')+'"')
  }else{
    $content=$content.Replace('release/gpui-rc2',"release/$label").Replace('release\gpui-rc2',"release\$($label.Replace('/','\'))")
  }
  if($name -in 'release-editor.cjs','search-task.cjs'){
    $content=$content.Replace('../live/','../../tests/live/')
  }
  if($name -in 'release-editor.ps1','search-task.ps1'){
    $content=$content.Replace("'tests\gpui\","'$lab\")
  }
  $file="$tools\$name"
  if($prepare){[IO.File]::WriteAllText($file,$content)}
  if([IO.File]::ReadAllText($file) -cne $content){throw "Validation driver changed: $name"}
}
if($Stage -eq 'Prepare'){Write-Host 'PASS isolated portable and installer inputs';return}
function Invoke-SearchDistributionTest([string]$Script,[string[]]$Options){
  & pwsh.exe -NoProfile -File "$tools\$Script" @Options
  if($LASTEXITCODE){throw "$Script failed for $CheckId"}
}
if($Stage -in 'Production','All'){
  Invoke-SearchDistributionTest 'matrix.ps1' @('-Set','Production','-WithCloud','-Port',$Port,'-ElasticRoot',$ElasticRoot)
  & node "$tools\production.cjs" --verify
  if($LASTEXITCODE){throw 'Verify every comparison and screenshot'}
}
if($Stage -in 'Entry','All'){
  & pwsh.exe -NoProfile -File "$PSScriptRoot\windows-entry.ps1" -CheckId $CheckId
  if($LASTEXITCODE){throw 'Native launch checks failed'}
}
$distribution="$ElasticRoot\elasticsearch-8.6.1"
if($Stage -in 'Editor','All'){
  Invoke-SearchDistributionTest 'release-editor.ps1' @('-Distribution',$distribution,'-Port',($Port+30))
}
if($Stage -in 'SearchTask','All'){
  Invoke-SearchDistributionTest 'search-task.ps1' @('-Distribution',$distribution,'-Port',($Port+32))
}
if($Stage -in 'Lifecycle','All'){
  Invoke-SearchDistributionTest 'install.ps1' @()
}
if($Stage -in 'Verify','All'){
  & node "$PSScriptRoot\windows-release.cjs" $CheckId
  if($LASTEXITCODE){throw 'Incomplete distribution verification'}
}
