# Local Windows lifecycle exercise. No registered installation, no start-menu
# entries. All processes are children of this harness in a new test directory.
[CmdletBinding()]
param([switch]$Pilot)
$ErrorActionPreference='Stop'
$project=(Resolve-Path "$PSScriptRoot\..\..").Path
$work="$project\.orca\gpui-rc2"
$release="$project\release\gpui-rc2"
if ($Pilot){$release="$work\pilot"}
$binary="$release\searchdbpad-gpui.exe"
$version=(Get-Item -LiteralPath $binary).VersionInfo.ProductVersion
if ($version -notmatch '^0\.5\.0-rc\.\d+$' -or (Get-Item -LiteralPath $binary).VersionInfo.FileDescription -ne 'SearchDBPad Native'){throw 'Expected the production build'}
$setup="$release\SearchDBPad-Native-$version-x64-Setup.exe"
$old="$project\release\gpui-connections\searchdbpad-gpui.exe"
$hash=(Get-FileHash -LiteralPath $binary).Hash
$oldHash=(Get-FileHash -LiteralPath $old).Hash
if($oldHash -ne '285940ea30ff5a0f6a0227f238c5397f8b2f541087e324d8b71fab819da4f435'){throw 'Unexpected historical payload'}
$id=[guid]::NewGuid().ToString('N')
$bundle=(New-Item -ItemType Directory -Path "$work\kit-$id").FullName
$staging=(New-Item -ItemType Directory -Path "$bundle\staging").FullName
$priorSetup=& "$project\native\gpui-preview\installer\build.ps1" -PriorFixture -Binary $old -Destination $bundle
$zip="$release\SearchDBPad-GPUI-$version-x64.zip"
if($Pilot -and !(Test-Path -LiteralPath $zip)){
  Compress-Archive -LiteralPath $binary -DestinationPath $zip
}
$priorZip="$project\release\gpui-connections\SearchDBPad-GPUI-0.5.0-preview.8-x64.zip"
$files=[ordered]@{'current.setup'=$setup;'prior.fixture'=$priorSetup;'current.zip'=$zip;'prior.zip'=$priorZip}
$meta=[ordered]@{version=$version;executable=$hash;prior=$oldHash;files=[ordered]@{}}
foreach($key in $files.Keys) {
  Copy-Item -LiteralPath $files[$key] -Destination "$staging\$key"
  $meta.files[$key]=(Get-FileHash -LiteralPath $files[$key]).Hash
}
$meta |ConvertTo-Json -Depth 5|Set-Content -LiteralPath "$staging\payload.json" -Encoding utf8NoBOM
Copy-Item -LiteralPath "$PSScriptRoot\accept-windows.ps1" -Destination "$staging\accept-windows.ps1"
Copy-Item -LiteralPath "$PSScriptRoot\observe-windows.ps1" -Destination "$staging\observe-windows.ps1"
Copy-Item -LiteralPath "$PSScriptRoot\windows-check.md" -Destination "$staging\README.md"
$archive="$bundle\SearchDBPad-Check-$version-x64.zip"
[IO.Compression.ZipFile]::CreateFromDirectory($staging,$archive,[IO.Compression.CompressionLevel]::NoCompression,$false)
# Use non-ASCII characters spanning multiple Windows code pages and a space.
$unpacked="$bundle\工作台 한글"
[IO.Compression.ZipFile]::ExtractToDirectory($archive,$unpacked)
if((Get-ChildItem -LiteralPath $unpacked -Force).Count -ne 8){throw 'Unexpected acceptance kit content'}
foreach($scriptName in 'accept-windows.ps1','observe-windows.ps1'){
  if((Get-FileHash -LiteralPath "$unpacked\$scriptName").Hash -ne (Get-FileHash -LiteralPath "$PSScriptRoot\$scriptName").Hash){throw 'Invalid lifecycle script copy'}
}

# Run the portable kit exactly as shipped, using only built-in Windows
# PowerShell and a new child directory. The second pass uses a known protected
# synthetic workbench from this checkout. It never enters the archive.
function Invoke-SearchKit([bool]$FromLab){
  $folder=if($FromLab){$unpacked}else{"$bundle\empty"}
  if(!$FromLab){[IO.Compression.ZipFile]::ExtractToDirectory($archive,$folder)}
  $hostExe="$env:WINDIR\System32\WindowsPowerShell\v1.0\powershell.exe"
  if($FromLab){$hostExe=(Get-Command pwsh.exe).Source}
  & $hostExe -NoProfile -NonInteractive -File "$folder\accept-windows.ps1" | Out-Host
  if($LASTEXITCODE){throw "Lifecycle failed ($LASTEXITCODE)"}
  $runs=@(Get-ChildItem -LiteralPath $folder -Filter install-* -Directory)
  if($runs.Count -ne 1){throw 'Expected a fresh acceptance directory'}
  $run=$runs[0].FullName
  $verified=& "$PSScriptRoot\verify-receipt.ps1" -Receipt "$run\SearchDBPad-Windows-Results.zip" -Pilot:$Pilot
  if(!$verified.valid -or $verified.verifiedImages -ne 4){throw 'Invalid offline check receipt'}
  $result=Get-Content -LiteralPath "$run\results.json" -Encoding utf8 -Raw |ConvertFrom-Json
  $expected=if($FromLab){'synthetic lab workbench'}else{'local theme only'}
  if(!$result.ok -or !$result.unchangedProfiles -or $result.version -cne $version -or
      $result.profileSource -ne $expected -or $result.sha256 -ne $hash -or
      $result.windows.Count -ne 4 -or $result.installerSha256 -ne $meta.files.'current.setup'){
    throw 'Unexpected lifecycle evidence'
  }
  $run
}
Write-Host "Checking $archive"
$empty=Invoke-SearchKit $false
$fixture=Get-Content -LiteralPath "$project\release\gpui-rc2\evidence\live\es8\Workbench.json" -Raw|ConvertFrom-Json
if(!$fixture.ok -or $fixture.mode -ne 'Workbench' -or $fixture.id -notmatch '^sdbp-[a-f0-9]{32}$'){throw 'Need a Workbench evidence run first'}
$testOnly=(New-Item -ItemType Directory -Path "$unpacked\test-only").FullName
Copy-Item -LiteralPath "$work\runs\$($fixture.id)\gp-1\protected\library.secure" -Destination $testOnly
$lab=Invoke-SearchKit $true
if(!$Pilot){& "$PSScriptRoot\receipt-tests.ps1" -Receipt "$empty\SearchDBPad-Windows-Results.zip"}
$evidence=New-Item -ItemType Directory -Path "$release\evidence" -Force
foreach($trial in @('lab','empty')){
  $source=if($trial -eq 'lab'){$lab}else{$empty}
  $suffix=if($trial -eq 'lab'){''}else{'-empty'}
  $result=Get-Content -LiteralPath "$source\results.json" -Encoding utf8 -Raw|ConvertFrom-Json
  $result|Add-Member -NotePropertyName receiptSha256 -NotePropertyValue (Get-FileHash -LiteralPath "$source\SearchDBPad-Windows-Results.zip").Hash
  $result|Add-Member -NotePropertyName sourceFixture -NotePropertyValue $(if($suffix){$null}else{$fixture.id})
  $result|Add-Member -NotePropertyName kitSha256 -NotePropertyValue (Get-FileHash -LiteralPath $archive).Hash
  foreach($pic in $result.windows) {
    if($pic.file -notmatch '^(portable|installed)(-large)?\.png$' -or (Get-FileHash -LiteralPath "$source\$($pic.file)").Hash -ne $pic.sha256){throw 'Unexpected screenshot'}
    $newName=$pic.file.Replace('.png',"$suffix.png")
    Copy-Item -LiteralPath "$source\$($pic.file)" -Destination "$evidence\$newName"
    $pic.file=$newName
  }
  $result|ConvertTo-Json -Depth 8|Set-Content -LiteralPath "$evidence\installer$suffix.json" -Encoding utf8NoBOM
}
Copy-Item -LiteralPath $archive -Destination $release
Get-FileHash -LiteralPath $archive | ForEach-Object {
  $_.Hash.ToLowerInvariant() + '  ' + (Split-Path $_.Path -Leaf)
} |Set-Content -LiteralPath "$release\CHECK-KIT-SHA256.txt" -Encoding ascii
Write-Host "PASS two isolated lifecycle runs. Published the offline acceptance kit in $release"
