# PowerShell 7. Uses this checkout's isolated GNU toolchain. Builds only, never installs.
param([switch]$Fetch, [switch]$Package, [switch]$ParallelStartup)
$ErrorActionPreference='Stop'
$root=(Resolve-Path "$PSScriptRoot\..\..").Path
$env:RUSTUP_HOME="$root\.orca\phase1-rust\rustup"
$gnu="$env:RUSTUP_HOME\toolchains\stable-x86_64-pc-windows-gnu"
$env:CARGO_HOME="$root\.orca\phase2-tauri\cargo"
$env:CARGO_TARGET_DIR="$root\.orca\gpui-rc2\out"
$env:Path="$gnu\bin;$gnu\lib\rustlib\x86_64-pc-windows-gnu\bin;$root\.orca\phase2-tauri\w64devkit\bin;$env:Path"
$env:CC='gcc'
$env:AR='ar'
$env:CARGO_BUILD_JOBS='10'
$env:CARGO_PROFILE_RELEASE_BUILD_OVERRIDE_OPT_LEVEL='0'
$env:CARGO_PROFILE_RELEASE_CODEGEN_UNITS='16'
function Invoke-PreviewCargo {
    cargo @args
    if ($LASTEXITCODE) { throw "Cargo failed ($LASTEXITCODE) on $args" }
}
Push-Location $PSScriptRoot
try {
    if ($Fetch) { Invoke-PreviewCargo fetch --locked --target x86_64-pc-windows-gnu }
    . "$PSScriptRoot\shaders.ps1" -Destination "$root\.orca\gpui-rc2\shaders"
    Invoke-PreviewCargo fmt -- --check
    $suffix = ''
    if ($ParallelStartup) {
        $suffix = '\parallel'
        $overlay = & "$PSScriptRoot\parallel.ps1" -RootPath $root
        Set-Location -LiteralPath $overlay
    }
    foreach ($command in 'check','test','clippy') {
        $flags=@('--release','--all-targets','--all-features','--locked','--offline')
        if ($command -eq 'clippy') { $flags+=@('--','-D','warnings') }
        Invoke-PreviewCargo $command @flags
    }
    $exe="$env:CARGO_TARGET_DIR\release\searchdbpad-gpui.exe"
    Invoke-PreviewCargo build --release --features probe --locked --offline
    $probes = New-Item -ItemType Directory -Force -Path "$root\.orca\gpui-rc2$suffix"
    Copy-Item -LiteralPath $exe -Destination "$probes\searchdbpad-gpui-probe.exe"
    Invoke-PreviewCargo build --release --locked --offline
    if ($Package) {
        $out=New-Item -ItemType Directory -Force -Path "$root\release\gpui-rc2$suffix"
        $binary="$out\searchdbpad-gpui.exe"
        $product=(Get-Item -LiteralPath $exe).VersionInfo
        $version=$product.ProductVersion
        if($product.FileDescription -ne 'SearchDBPad Native' -or $version -notmatch '^\d+\.\d+\.\d+(-[a-z]+\.\d+)?$'){throw 'Expected the production binary and its version'}
        $zip="$out\SearchDBPad-GPUI-$version-x64.zip"
        Copy-Item -LiteralPath $exe -Destination $binary
        Compress-Archive -LiteralPath $binary -DestinationPath $zip -Force
        $archive=[IO.Compression.ZipFile]::OpenRead($zip)
        try {
            if ($archive.Entries.Count -ne 1 -or $archive.Entries[0].FullName -ne 'searchdbpad-gpui.exe') { throw 'Unexpected ZIP contents' }
            $stream=$archive.Entries[0].Open()
            try { $hash=(Get-FileHash -InputStream $stream).Hash } finally { $stream.Dispose() }
            if ($hash -ne (Get-FileHash -LiteralPath $exe).Hash) { throw 'ZIP verification failed' }
        } finally { $archive.Dispose() }
        $artifacts=@($binary,$zip)
        if(!$ParallelStartup){
            $artifacts+=& "$PSScriptRoot\installer\build.ps1" -Binary $binary -Destination $out
        }
        Get-FileHash -LiteralPath $artifacts | ForEach-Object {
            $_.Hash.ToLowerInvariant() + '  ' + (Split-Path $_.Path -Leaf)
        } | Set-Content -LiteralPath "$out\SHA256SUMS.txt" -Encoding ascii
    }
} finally {
    Pop-Location
}
