# PowerShell 7. By default this validates local archives and their receipts.
# -Fetch downloads only missing official archives. -Expand fills missing
# per-version directories, never merges files into an existing distribution.
[CmdletBinding()]
param(
  [switch]$Fetch,
  [switch]$Expand,
  [ValidateSet('es68','es7','es9','os1','os1security','os2','solr8','solr9')]
  [string[]]$Engine,
  [string]$Gpg='C:\Program Files\Git\usr\bin\gpg.exe'
)
$ErrorActionPreference='Stop'
$project=(Resolve-Path -LiteralPath "$PSScriptRoot\..\..").Path
$work="$project\.orca\gpui-replacement"
$cache=(New-Item -ItemType Directory -Force -Path "$work\engines").FullName
$files=Get-Content -LiteralPath "$PSScriptRoot\official-engines.json" -Raw|ConvertFrom-Json
if($Engine){$files=@($files|Where-Object id -In $Engine)}
if(!$files){throw 'No matching distribution'}
$verified=[Collections.Generic.List[object]]::new()
$origin=@('artifacts.elastic.co','artifacts.opensearch.org','archive.apache.org')
$gpgHome=$null
$signer='C5B7498965EFD1C2924BA9D539D319879310D3FC'
function Get-SearchArchiveFile([string]$Url,[string]$Digest='') {
  $uri=[uri]$Url
  $name=[IO.Path]::GetFileName($uri.LocalPath)
  if($uri.Host -notin $origin -or $uri.Scheme -ne 'https' -or $uri.Port -ne 443 -or
      $uri.UserInfo -or $uri.Query -or $name -notmatch '^[A-Za-z0-9][A-Za-z0-9.\-_]+$'){
    throw 'Invalid official archive URL'
  }
  if (!(Test-Path -LiteralPath $name -PathType Leaf)){
    if(!$Fetch){throw "Missing $name. Use -Fetch to allow the official download."}
    $part=$name+'.'+[guid]::NewGuid().ToString('N')+'.download'
    & curl.exe --disable -fLsS --connect-timeout 30 --retry 3 --max-time 15600 --proto '=https' --proto-redir '=https' --output $part $Url
    if($LASTEXITCODE){throw "Could not download $name"}
    if($Digest -and (Get-FileHash -LiteralPath $part -Algorithm SHA512).Hash -ne $Digest){throw "Damaged download for $name"}
    Rename-Item -LiteralPath $part -NewName $name
  }
  $name
}
function Expand-SearchArchive([string]$Name,[string]$Id) {
  if($Id -notin 'es68','es7','es9','os1','os1security','os2','solr8','solr9'){throw 'Unexpected local directory'}
  if(Test-Path -LiteralPath $Id){
    $required=if($Id -like 'solr*'){'server\start.jar'}elseif($Id -eq 'os1security'){'plugins\opensearch-security'}else{'lib'}
    if(!(Test-Path -LiteralPath "$Id\$required")){throw "Incomplete existing $Id. Refusing to replace it."}
    return
  }
  $tar="$env:SystemRoot\System32\tar.exe"
  $listing=@(& $tar -tf $Name)
  if($LASTEXITCODE -or !$listing.Count -or ($listing|Where-Object {$_ -match '(^[\\/]|:|(^|[\\/])\.\.([\\/]|$))'})){throw "Invalid archive structure $Id"}
  $stage='expand-'+[guid]::NewGuid().ToString('N')
  New-Item -ItemType Directory -Path $stage | Out-Null
  & $tar -xf $Name -C $stage --strip-components 1
  if($LASTEXITCODE){throw "Extraction failed for $Id"}
  if((Resolve-Path -LiteralPath $stage).Path -ne "$cache\$stage" -or (Test-Path -LiteralPath $Id)){throw 'Unexpected staged directory'}
  Rename-Item -LiteralPath $stage -NewName $Id
}
Push-Location -LiteralPath $cache
try{
  foreach($entry in $files){
    if($entry.sha512 -notmatch '^[a-f0-9]{128}$' -or $entry.check -notin 'signature','sha512'){throw 'Unpinned artifact'}
    $name=Get-SearchArchiveFile $entry.url $entry.sha512
    if((Get-Item -LiteralPath $name).Length -ne $entry.bytes -or (Get-FileHash -LiteralPath $name -Algorithm SHA512).Hash -ne $entry.sha512){
      throw "Archive failed pinned hash or length check: $name"
    }
    if($entry.check -eq 'sha512'){
      $receipt=Get-SearchArchiveFile ($entry.url+'.sha512')
      $checksum=[regex]::Match((Get-Content -Raw -LiteralPath $receipt),'[0-9a-fA-F]{128}').Value
      if ($checksum -ne $entry.sha512){throw "Issuer checksum mismatch for $name"}
    }else{
      if(!$gpgHome){
        $key=Get-SearchArchiveFile 'https://artifacts.opensearch.org/publickeys/opensearch.pgp'
        $gpgHome='./verify-'+[guid]::NewGuid().ToString('N')
        New-Item -ItemType Directory -Path $gpgHome|Out-Null
        if(!(Test-Path -LiteralPath $Gpg)){$Gpg=(Get-Command gpg.exe -CommandType Application).Source}
        $flags=@('--no-options','--batch','--no-autostart','--homedir',$gpgHome)
        $keys=& $Gpg @flags --with-colons --show-keys $key
        if($LASTEXITCODE -or !($keys -match "fpr:+$signer")){throw 'Unexpected OpenSearch signing key'}
        # Detached signatures need a public key only. Decode it directly,
        # avoiding an import, secret-key agent or default account keyring.
        & $Gpg @flags --output "$gpgHome/issuer.gpg" --dearmor $key
        if($LASTEXITCODE){throw 'Cannot prepare temporary public keyring'}
        $flags+=@('--no-default-keyring','--keyring','issuer.gpg','--no-auto-key-retrieve')
      }
      $signature=Get-SearchArchiveFile ($entry.url+'.sig')
      $verifiedBy=& $Gpg @flags --status-fd 1 --verify $signature $name
      if($LASTEXITCODE -or !($verifiedBy -match "VALIDSIG (?:$signer |[0-9A-F]{40} .+ $signer$)")){throw "Unexpected signature $name"}
    }
    Write-Host "Verified $name by pinned SHA-512 and $($entry.check)"
    if($Expand){Expand-SearchArchive $name $entry.id}
    $verified.Add($entry)
  }
}finally{Pop-Location}
$evidence=New-Item -ItemType Directory -Force -Path "$project\release\gpui-rc2\evidence"
$label=if($Engine){'archives-'+($Engine -join '-')}else{'archives'}
[ordered]@{verifiedAt=[datetime]::UtcNow.ToString('o'); openSearchSigner=$signer; files=$verified} |
  ConvertTo-Json -Depth 6 | Set-Content -LiteralPath "$evidence\$label.json" -Encoding utf8NoBOM
