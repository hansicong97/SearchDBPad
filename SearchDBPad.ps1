#requires -Version 7.0
# Repository entry point for the Windows x64 application. No configuration
# migration, probe features, launcher shell, global installation or publication.
[CmdletBinding()]
param(
    [ValidateSet('Start','Dev','Prepare','Build','Test','Pack','Portable','Dist')]
    [string]$Action='Start'
)
$ErrorActionPreference='Stop'
if (!$IsWindows -or [Runtime.InteropServices.RuntimeInformation]::ProcessArchitecture -ne 'X64') {
    throw 'The native client requires Windows x64.'
}
$root=$PSScriptRoot
$project=Join-Path $root 'native\gpui-preview'
$work=Join-Path $root '.orca\windows'
$releaseRoot=Join-Path $root 'release\windows'
$manifest=Join-Path $project 'Cargo.toml'
$version=[regex]::Match([IO.File]::ReadAllText($manifest),'(?m)^version\s*=\s*"(\d+\.\d+\.\d+(?:-[a-z]+\.\d+)?)"').Groups[1].Value
if (!$version) { throw 'Invalid native version in Cargo.toml' }
$exeName='searchdbpad-gpui.exe'
$target=Join-Path $work 'out'
$binary=Join-Path $target "release\$exeName"
$receipt=Join-Path $work 'build.json'

function Get-SearchArtifactHash([string]$File) {
    (Get-FileHash -LiteralPath $File -Algorithm SHA256).Hash.ToLowerInvariant()
}
function Assert-SearchBinary([string]$File) {
    $item=Get-Item -LiteralPath $File
    if ($item.Attributes -band [IO.FileAttributes]::ReparsePoint -or
        $item.VersionInfo.FileDescription -cne 'SearchDBPad Native' -or
        $item.VersionInfo.ProductVersion -cne $version -or
        $item.VersionInfo.OriginalFilename -cne $exeName) {
        throw 'Invalid native binary, version or test driver. Run npm run build.'
    }
    $pe=[IO.BinaryReader]::new([IO.File]::OpenRead($item.FullName))
    try {
        if ($pe.ReadUInt16() -ne 0x5a4d) { throw 'Expected a Windows EXE' }
        $pe.BaseStream.Position=0x3c
        $header=$pe.ReadInt32()
        $pe.BaseStream.Position=$header
        if ($pe.ReadUInt32() -ne 0x4550 -or $pe.ReadUInt16() -ne 0x8664) { throw 'Expected an x64 PE file' }
        $pe.BaseStream.Position=$header+24
        if ($pe.ReadUInt16() -ne 0x20b) { throw 'Expected PE32+' }
        $pe.BaseStream.Position=$header+24+68
        if ($pe.ReadUInt16() -ne 2) { throw 'Expected Windows GUI subsystem' }
    } finally { $pe.Dispose() }
}
function Write-SearchReceipt([string]$Path,$Data) {
    $temp="$Path.$([guid]::NewGuid().ToString('N')).tmp"
    $Data | ConvertTo-Json -Depth 6 | Set-Content -LiteralPath $temp -Encoding utf8NoBOM
    [IO.File]::Move($temp,$Path,$true)
}
function Invoke-SearchCargo {
    & cargo.exe @args
    if ($LASTEXITCODE) { throw "Cargo $($args[0]) failed ($LASTEXITCODE)" }
}

if ($Action -in 'Start','Dev') {
    if ($Action -eq 'Dev' -or !(Test-Path -LiteralPath $binary -PathType Leaf) -or
        !(Test-Path -LiteralPath $receipt -PathType Leaf)) {
        # Never put build-tool variables or compiler paths in the GUI environment.
        & pwsh.exe -NoProfile -File $PSCommandPath -Action Build
        if ($LASTEXITCODE) { throw 'No successful native build. See the build output.' }
    }
    Assert-SearchBinary $binary
    $built=Get-Content -LiteralPath $receipt -Raw | ConvertFrom-Json
    if ($built.version -cne $version -or $built.sha256 -cne (Get-SearchArtifactHash $binary)) {
        throw 'The native build has changed. Run npm run build before starting.'
    }
    Write-Host "Starting SearchDBPad Native $version (Windows x64)"
    $client=Start-Process -FilePath $binary -WorkingDirectory (Split-Path $binary) -PassThru -Wait
    if ($client.ExitCode -ne 0) { throw "SearchDBPad exited with code $($client.ExitCode)" }
    return
}

$localRust="$root\.orca\phase1-rust\rustup"
$gnu="$localRust\toolchains\stable-x86_64-pc-windows-gnu"
$toolkit="$root\.orca\phase2-tauri\w64devkit\bin"
if ((Test-Path -LiteralPath "$gnu\bin\cargo.exe") -and (Test-Path -LiteralPath "$toolkit\gcc.exe")) {
    $env:RUSTUP_HOME=$localRust
    $env:CARGO_HOME="$root\.orca\phase2-tauri\cargo"
    $env:Path="$gnu\bin;$gnu\lib\rustlib\x86_64-pc-windows-gnu\bin;$toolkit;$env:Path"
    $env:CC='gcc'
    $env:AR='ar'
} elseif (!(Get-Command cargo.exe -CommandType Application -ErrorAction SilentlyContinue)) {
    throw 'Configure stable Rust x64 and a Windows C/C++ toolchain. See native/gpui-preview/README.md.'
}
if (!$env:CARGO_HOME) { $env:CARGO_HOME=Join-Path $HOME '.cargo' }
$env:CARGO_TARGET_DIR=$target
if (!$env:CARGO_BUILD_JOBS) {$env:CARGO_BUILD_JOBS=[Math]::Min(10,[Environment]::ProcessorCount)}
$env:CARGO_PROFILE_RELEASE_BUILD_OVERRIDE_OPT_LEVEL='0'
$env:CARGO_PROFILE_RELEASE_CODEGEN_UNITS='16'
$hostTriple=(& rustc.exe -vV | Where-Object {$_ -match '^host: '}) -replace '^host: ',''
if ($LASTEXITCODE -or $hostTriple -notin 'x86_64-pc-windows-gnu','x86_64-pc-windows-msvc') {
    throw 'Use a Rust toolchain targeting Windows x64'
}
$env:CARGO_BUILD_TARGET=$null
if ($Action -eq 'Prepare') {
    foreach ($spec in @($manifest,"$root\native\transport\Cargo.toml","$root\native\desktop\Cargo.toml")) {
        Invoke-SearchCargo fetch --manifest-path $spec --locked --target $hostTriple
    }
    return
}
$shader=Get-Item -Path "$env:CARGO_HOME\registry\src\*\gpui_renderer_d3d11-0.3.0\src\shaders.hlsl" -ErrorAction SilentlyContinue
if (!$shader) { throw 'Missing locked GPUI dependencies. Run npm run prepare:native once with network access.' }
. "$project\shaders.ps1" -Destination "$work\shaders" -ReuseIdentical
if ($Action -eq 'Test') {
    foreach ($spec in @("$root\native\Cargo.toml","$root\native\transport\Cargo.toml","$root\native\desktop\Cargo.toml",$manifest)) {
        $flags=@('--release','--offline','--locked','--manifest-path',$spec)
        Invoke-SearchCargo test @flags
        if ($spec -eq "$root\native\transport\Cargo.toml") { Invoke-SearchCargo test @flags --features desktop }
    }
    return
}
Write-Host "Building SearchDBPad Native $version using $hostTriple"
Invoke-SearchCargo build --release --offline --locked --manifest-path $manifest --bin searchdbpad-gpui
Assert-SearchBinary $binary
$hash=Get-SearchArtifactHash $binary
Write-SearchReceipt $receipt ([ordered]@{version=$version;target=$hostTriple;sha256=$hash})
Write-Host "Built $binary"
if ($Action -eq 'Build') { return }

# Isolate every package. A later failed build must not replace an earlier ZIP.
$batch="$version-$([datetime]::UtcNow.ToString('yyyyMMdd-HHmmss'))-$([guid]::NewGuid().ToString('N').Substring(0,8))"
$dir=(New-Item -ItemType Directory -Path "$releaseRoot\$batch").FullName
$unpacked=(New-Item -ItemType Directory -Path "$dir\win-unpacked").FullName
$app=Join-Path $unpacked $exeName
Copy-Item -LiteralPath $binary -Destination $app
Assert-SearchBinary $app
if ((Get-SearchArtifactHash $app) -cne $hash) { throw 'Unexpected unpacked program' }
$files=[ordered]@{"win-unpacked/$exeName"=$hash}
if ($Action -in 'Portable','Dist') {
    $label="SearchDBPad-GPUI-$version-x64.zip"
    $zip=Join-Path $dir $label
    Compress-Archive -LiteralPath $app -DestinationPath $zip
    $archive=[IO.Compression.ZipFile]::OpenRead($zip)
    try {
        if ($archive.Entries.Count -ne 1 -or $archive.Entries[0].FullName -cne $exeName) {
            throw 'Unexpected portable archive layout'
        }
        $payload=$archive.Entries[0].Open()
        try { $inside=(Get-FileHash -InputStream $payload -Algorithm SHA256).Hash.ToLowerInvariant() }
        finally { $payload.Dispose() }
        if ($inside -cne $hash) { throw 'Portable archive differs from the tested build' }
    } finally { $archive.Dispose() }
    $files.Add($label,(Get-SearchArtifactHash $zip))
}
if ($Action -eq 'Dist') {
    $installer=& "$project\installer\build.ps1" -Binary $app -Destination $dir
    $setupName="SearchDBPad-Native-$version-x64-Setup.exe"
    if ($installer -ne "$dir\$setupName") { throw 'Unexpected installer output' }
    $files.Add($setupName,(Get-SearchArtifactHash $installer))
}
$files.Keys | ForEach-Object { $files[$_]+'  '+$_ } |
    Set-Content -LiteralPath "$dir\SHA256SUMS.txt" -Encoding ascii
$release=[ordered]@{
    product='SearchDBPad Native'
    version=$version
    action=$Action
    target=$hostTriple
    directory=$batch
    files=$files
}
Write-SearchReceipt "$releaseRoot\latest.json" $release
Write-Host "PASS $Action $dir"
