# Create an isolated, locked workspace from the original registry archive.
# No edits to the Cargo cache, checked-out transport, or normal workspace.
param([string]$RootPath, [switch]$PlatformOnly)
$ErrorActionPreference = 'Stop'
$crate = 'gpui_platform_windows-0.3.0'
$sha = '95287a8a84146797f782a341fabb59650cb433cb24c5b02711406c3a5b30b700'
$archive = @(Get-Item "$env:CARGO_HOME\registry\cache\*\$crate.crate")
if ($archive.Count -ne 1 -or (Get-FileHash -LiteralPath $archive[0]).Hash -ne $sha) {
    throw 'Expected exactly the pinned GPUI 0.3.0 Windows archive'
}
$dir = New-Item -ItemType Directory -Path "$RootPath\.orca\gpui-rc2\build-$([guid]::NewGuid().ToString('N'))"
tar.exe -xzf $archive[0].FullName -C $dir.FullName
if ($LASTEXITCODE) { throw 'Could not extract GPUI Windows sources' }
function Update-PreviewAnchor([string]$File, [string]$Before, [string]$After) {
    $content = [IO.File]::ReadAllText($File).Replace("`r`n","`n")
    if ([regex]::Matches($content,[regex]::Escape($Before)).Count -ne 1) {
        throw "Unexpected anchor count in $File"
    }
    [IO.File]::WriteAllText($File,$content.Replace($Before,$After))
}
Copy-Item -LiteralPath "$PSScriptRoot\src","$PSScriptRoot\resources" -Destination $dir -Recurse
Copy-Item -LiteralPath "$PSScriptRoot\build.rs" -Destination $dir
Copy-Item -LiteralPath "$PSScriptRoot\Cargo.toml","$PSScriptRoot\Cargo.lock" -Destination $dir
Update-PreviewAnchor "$dir\Cargo.toml" '"../transport"' '"../../../native/transport"'
Update-PreviewAnchor "$dir\Cargo.toml" '"../desktop"' '"../../../native/desktop"'
Add-Content -LiteralPath "$dir\Cargo.toml" -Value "`n[patch.crates-io]`ngpui_platform_windows = { path = `"$crate`" }"
$locked = "source = `"registry+https://github.com/rust-lang/crates.io-index`"`nchecksum = `"$sha`"`n"
Update-PreviewAnchor "$dir\Cargo.lock" $locked ''
# The scale test uses the locked upstream platform without the startup experiment.
if ($PlatformOnly) { return $dir.FullName }
Copy-Item -LiteralPath "$PSScriptRoot\parallel.rs" -Destination "$dir\$crate\src"
Update-PreviewAnchor "$dir\$crate\Cargo.toml" '"Win32_UI_Input_Ime",' '"Win32_UI_Input_Ime", "Win32_UI_TextServices",'
Update-PreviewAnchor "$dir\$crate\src\platform.rs" 'let graphics = GraphicsSession::new(self.disable_direct_composition)?;' @'
#[path = "parallel.rs"]
        mod parallel;
        let graphics = parallel::create(self.disable_direct_composition)?;
'@
return $dir.FullName
