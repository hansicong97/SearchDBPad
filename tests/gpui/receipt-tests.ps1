# Negative cases are derived only from a successful, local synthetic kit run.
# Never extract, open an installer or execute a command from the receipt.
[CmdletBinding()]
param([Parameter(Mandatory)][string]$Receipt)
$ErrorActionPreference='Stop'
$root=(Resolve-Path -LiteralPath "$PSScriptRoot\..\..").Path
$work="$root\.orca\gpui-rc2"
$file=(Resolve-Path -LiteralPath $Receipt).Path
if(!$file.StartsWith("$work\",[StringComparison]::OrdinalIgnoreCase) -or
   $file.Substring($work.Length) -notmatch '^\\kit-[a-f0-9]{32}\\empty\\install-[a-f0-9]{32}\\SearchDBPad-Windows-Results\.zip$'){
  throw 'Only local fresh-profile acceptance receipts are test inputs'
}
$verify="$PSScriptRoot\verify-receipt.ps1"
$success=& $verify -Receipt $file
if(!$success.valid -or $success.dpi.Count -ne 1){throw 'Positive control failed'}
$dir=(New-Item -ItemType Directory -Path "$work\invalid-receipts-$([guid]::NewGuid().ToString('N'))").FullName
$cases=[ordered]@{
  missing='Only the five expected receipt files are accepted'
  extra='Only the five expected receipt files are accepted'
  duplicate='Only the five expected receipt files are accepted'
  incomplete='Incomplete lifecycle scope'
  reordered='Lifecycle steps missing or out of order'
  version='Lifecycle result does not match this build'
  hash='Lifecycle result does not match this build'
  observer='Lifecycle result does not match this build'
  modifiedProfile='Lifecycle result does not match this build'
  differentDpi='Unexpected DPI'
  inconsistent='Image size does not match requested logical viewport at observed DPI'
  wrongDigest='Invalid screenshot or digest'
  truncated='Invalid screenshot or digest'
}
$tested=@()
foreach($case in $cases.Keys) {
  $bad=Join-Path $dir "$case.zip"
  Copy-Item -LiteralPath $file -Destination $bad
  $zip=[IO.Compression.ZipFile]::Open($bad,[IO.Compression.ZipArchiveMode]::Update)
  try{
    $meta=$zip.GetEntry('results.json')
    $reader=[IO.StreamReader]::new($meta.Open())
    try{$data=$reader.ReadToEnd() | ConvertFrom-Json -Depth 10}finally{$reader.Dispose()}
    switch($case) {
      'missing' {$zip.GetEntry('portable.png').Delete()}
      'extra' {[void]$zip.CreateEntry('unexpected.txt')}
      'duplicate' {[void]$zip.CreateEntry('portable.png')}
      'incomplete' {$data.checks=$data.checks[0..34]}
      'reordered' {($data.checks[3],$data.checks[4])=($data.checks[4],$data.checks[3])}
      'version' {$data.version='0.5.0-invalid'}
      'hash' {$data.installerSha256='0'*64}
      'observer' {$data.observerSha256='0'*64}
      'modifiedProfile' {$data.unchangedProfiles=$false}
      'differentDpi' {$data.windows[0].dpi=0}
      'inconsistent' {$data.windows[0].pixels[0]++}
      'wrongDigest' {$data.windows[0].sha256='0'*64}
      'truncated' {
        $entry=$zip.GetEntry($data.windows[0].file)
        $stream=$entry.Open()
        try {
          $stream.SetLength(60)
          $stream.Position=0
          $data.windows[0].sha256=(Get-FileHash -InputStream $stream).Hash
        }finally{$stream.Dispose()}
      }
    }
    $stream=$meta.Open()
    try{
      $stream.SetLength(0)
      $bytes=[Text.Encoding]::UTF8.GetBytes(($data|ConvertTo-Json -Depth 10 -Compress))
      $stream.Write($bytes,0,$bytes.Length)
    }finally{$stream.Dispose()}
  }finally{$zip.Dispose()}
  $errorMessage=$null
  try{[void](& $verify -Receipt $bad)}
  catch{$errorMessage=$_.Exception.Message}
  if($errorMessage -cne $cases[$case]){throw "Unexpected verification of $case ($errorMessage)"}
  $tested+=$case
}
$unexpectedDpi=if($success.dpi[0] -eq 96){144}else{96}
$errorMessage=$null
try{[void](& $verify -Receipt $file -ExpectedDpi $unexpectedDpi)}
catch{$errorMessage=$_.Exception.Message}
if($errorMessage -cne 'Unexpected DPI'){throw 'Mismatched display accepted'}
$tested+='wrongDisplay'
if((Get-FileHash -LiteralPath $file).Hash -ne $success.receiptSha256){throw 'Source receipt changed'}
$proof=[ordered]@{
  receiptSha256=$success.receiptSha256
  verifierSha256=(Get-FileHash -LiteralPath $verify).Hash
  labelsSha256=(Get-FileHash -LiteralPath "$PSScriptRoot\lifecycle-checks.json").Hash
  testSha256=(Get-FileHash -LiteralPath $PSCommandPath).Hash
  positive=$success.valid
  rejected=$tested
}
$proof|ConvertTo-Json|Set-Content -LiteralPath "$root\release\gpui-rc2\evidence\checks\receipt.json" -Encoding utf8NoBOM
Write-Host "PASS original and $($tested.Count) negative receipt cases"
