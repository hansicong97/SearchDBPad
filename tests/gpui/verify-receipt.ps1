# PowerShell 7. Read the offline test receipt without extraction or execution.
# This checks consistency, not who ran the kit or whether Windows was clean.
[CmdletBinding()]
param(
  [Parameter(Mandatory)][string]$Receipt,
  [switch]$Pilot,
  [ValidateSet(0,96,120,144)][int]$ExpectedDpi=0
)
$ErrorActionPreference='Stop'
$project=(Resolve-Path "$PSScriptRoot\..\..").Path
$release="$project\release\gpui-rc2"
if($Pilot){$release="$project\.orca\gpui-rc2\pilot"}
$current=Get-Item -LiteralPath "$release\searchdbpad-gpui.exe"
$version=$current.VersionInfo.ProductVersion
if($version -notmatch '^0\.5\.0-rc\.\d+$'){throw 'Unknown build'}
$source=Get-Item -LiteralPath $Receipt
if ($source.PSIsContainer -or $source.Length -gt 48MB -or $source.Attributes -band [IO.FileAttributes]::ReparsePoint) {throw 'Expected a local receipt file'}
function Read-CheckedEntry($Entry,[int]$Cap){
  if(!$Entry -or $Entry.Length -lt 16 -or $Entry.Length -gt $Cap){throw 'Outside receipt size bounds'}
  $stream=$Entry.Open()
  try {
    $data=New-Object byte[] $Entry.Length
    $offset=0
    while ($offset -lt $data.Length) {
      $n=$stream.Read($data,$offset,($data.Length-$offset))
      if(!$n){throw 'Short receipt entry'}
      $offset+=$n
    }
    if ($stream.ReadByte() -ne -1){throw 'Trailing receipt bytes'}
    return ,$data
  }finally{$stream.Dispose()}
}
$receiptHash=(Get-FileHash -LiteralPath $source.FullName).Hash
$zip=[IO.Compression.ZipFile]::OpenRead($source.FullName)
try{
  $names=@('results.json','installed.png','installed-large.png','portable.png','portable-large.png')
  if($zip.Entries.Count -ne 5 -or ($names|Where-Object {!$zip.GetEntry($_)})){throw 'Only the five expected receipt files are accepted'}
  $metadata=Read-CheckedEntry $zip.GetEntry('results.json') 65536
  $data=[Text.UTF8Encoding]::new($false,$true).GetString($metadata)|ConvertFrom-Json -Depth 10 -NoEnumerate
  $labels=Get-Content -LiteralPath "$PSScriptRoot\lifecycle-checks.json" -Raw -Encoding utf8 | ConvertFrom-Json
  if($data -isnot [pscustomobject] -or $data.checks -isnot [array] -or $data.windows -isnot [array] -or
     $data.checks.Count -ne $labels.Count -or $labels.Count -ne 36 -or
     $data.profileSource -cnotin @('local theme only','synthetic lab workbench') -or
     $data.scope -cne 'Isolated offline lifecycle, local link and simulated uninstall record. No Start Menu or registry changes. Clean machine status requires independent attestation.' -or
     $data.powershell -notmatch '^\d+\.\d+\.\d+(\.\d+)?$' -or $data.windowsBuild -notmatch '^\d+\.\d+\.\d+\.\d+$') {
    throw 'Incomplete lifecycle scope'
  }
  for($i=0;$i -lt $labels.Count;$i++) {
    if($data.checks[$i] -isnot [string] -or $data.checks[$i] -cne $labels[$i]){throw 'Lifecycle steps missing or out of order'}
  }
  if ($data.ok -isnot [bool] -or !$data.ok -or $data.unchangedProfiles -isnot [bool] -or !$data.unchangedProfiles -or
      $data.mode -cne 'isolated' -or $data.version -cne $version -or $data.run -notmatch '^install-[a-f0-9]{32}$' -or
      $data.checks.Count -ne 36 -or $data.processCount -ne 29 -or $data.windows.Count -ne 4 -or
      $data.previousSha256 -ne '285940ea30ff5a0f6a0227f238c5397f8b2f541087e324d8b71fab819da4f435' -or
      $data.previousPortableSha256 -ne '4a2a14adc8082ca61bc7a7244e0b97e4d358d29f211c3732defe6a3395575f48' -or
      $data.observerSha256 -isnot [string] -or $data.observerSha256 -ne (Get-FileHash -LiteralPath "$PSScriptRoot\observe-windows.ps1").Hash -or
      $data.mixedPath -isnot [bool] -or
      $data.sha256 -ne (Get-FileHash -LiteralPath $current.FullName).Hash -or
      $data.portableSha256 -ne (Get-FileHash -LiteralPath "$release\SearchDBPad-GPUI-$version-x64.zip").Hash -or
      $data.installerSha256 -ne (Get-FileHash -LiteralPath "$release\SearchDBPad-Native-$version-x64-Setup.exe").Hash) {throw 'Lifecycle result does not match this build'}
  $scale=@()
  foreach($name in $names[1..4]){
    $rows=@($data.windows|Where-Object {$_.file -ceq $name})
    if($rows.Count -ne 1){throw 'Missing or duplicate window'}
    $row=$rows[0]
    $bytes=Read-CheckedEntry $zip.GetEntry($name) 12MB
    $stream=[IO.MemoryStream]::new($bytes,$false)
    try{$hash=(Get-FileHash -InputStream $stream).Hash}finally{$stream.Dispose()}
    if($bytes.Length -lt 57 -or [BitConverter]::ToString($bytes,0,16) -cne '89-50-4E-47-0D-0A-1A-0A-00-00-00-0D-49-48-44-52' -or
       [BitConverter]::ToString($bytes,$bytes.Length-12,12) -cne '00-00-00-00-49-45-4E-44-AE-42-60-82' -or
       $hash -ne $row.sha256){throw 'Invalid screenshot or digest'}
    if($row.dpi -isnot [long] -or $row.requestedLogical -isnot [array] -or $row.requestedLogical.Count -ne 2 -or
       $row.pixels -isnot [array] -or $row.pixels.Count -ne 2) {throw 'Invalid display metadata'}
    $dpi=[int]$row.dpi
    if ($dpi -lt 72 -or $dpi -gt 576 -or ($ExpectedDpi -and $dpi -ne $ExpectedDpi)){throw 'Unexpected DPI'}
    $scale+=$dpi
    $logical=if($name -like '*large*'){@(1920,1080)}else{@(1366,768)}
    foreach ($i in 0,1){
      $px=[Net.IPAddress]::NetworkToHostOrder([BitConverter]::ToInt32($bytes,16+4*$i))
      if($row.requestedLogical[$i] -ne $logical[$i] -or $row.pixels[$i] -ne $px -or [math]::Abs($px-($logical[$i]*$dpi/96)) -gt 2){
        throw 'Image size does not match requested logical viewport at observed DPI'
      }
    }
  }
  [pscustomobject]@{
    valid=$true;checks=$data.checks.Count;build=$version;receiptSha256=$receiptHash
    dpi=@($scale|Sort-Object -Unique);verifiedImages=4;cleanMachine='requires external confirmation'
    registration='not exercised in isolated mode'
  }
}finally{$zip.Dispose()}
