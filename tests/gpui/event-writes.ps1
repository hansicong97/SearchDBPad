#requires -Version 7.0
# Diagnostic build only. No shipping source, release EXE, primary probes or
# original timing records are changed. Both formats use this same test binary.
[CmdletBinding()]
param(
  [ValidateSet('All','Build','Run')][string]$Action='All',
  [ValidateRange(11000,62000)][int]$Port=38210,
  [string]$Distribution='D:\softwarePV\elasticsearch\elasticsearch-8.6.1',
  [switch]$Pilot
)
$ErrorActionPreference='Stop'
$root=(Resolve-Path -LiteralPath "$PSScriptRoot\..\..").Path
$work="$root\.orca\gpui-rc2"
$project="$root\native\gpui-preview"
$stamp=[guid]::NewGuid().ToString('N')
$overlay=(New-Item -ItemType Directory -Path "$work\writes-$stamp").FullName
$program="$work\gpui-write-control.exe"
function Set-SearchWriteControl([string]$File,[string]$Original,[string]$Replacement) {
  $text=[IO.File]::ReadAllText($File)
  if([regex]::Matches($text,[regex]::Escape($Original)).Count -ne 1){throw "Unexpected input $File"}
  [IO.File]::WriteAllText($File,$text.Replace($Original,$Replacement))
}
if($Action -ne 'Run'){
  $env:RUSTUP_HOME="$root\.orca\phase1-rust\rustup"
  $gnu="$env:RUSTUP_HOME\toolchains\stable-x86_64-pc-windows-gnu"
  $env:CARGO_HOME="$root\.orca\phase2-tauri\cargo"
  $env:CARGO_TARGET_DIR="$work\out"
  $env:Path="$gnu\bin;$gnu\lib\rustlib\x86_64-pc-windows-gnu\bin;$root\.orca\phase2-tauri\w64devkit\bin;$env:Path"
  $env:CC='gcc'
  $env:AR='ar'
  $env:CARGO_BUILD_JOBS='10'
  $env:CARGO_PROFILE_RELEASE_BUILD_OVERRIDE_OPT_LEVEL='0'
  $env:CARGO_PROFILE_RELEASE_CODEGEN_UNITS='16'
  . "$project\shaders.ps1" -Destination "$work\shaders"
  Copy-Item -LiteralPath "$project\Cargo.toml","$project\Cargo.lock","$project\build.rs" -Destination $overlay
  Copy-Item -LiteralPath "$project\src","$project\resources" -Destination $overlay -Recurse
  Set-SearchWriteControl "$overlay\Cargo.toml" '"../transport"' '"../../../native/transport"'
  Set-SearchWriteControl "$overlay\Cargo.toml" '"../desktop"' '"../../../native/desktop"'
  Set-SearchWriteControl "$overlay\Cargo.toml" '[package]' @'
[package]
autobins = false
'@
  Add-Content -LiteralPath "$overlay\Cargo.toml" -Value @'

[[bin]]
name = "gpui-write-control"
path = "src/main.rs"
'@
  $probe="$overlay\src\probe.rs"
  Set-SearchWriteControl $probe '    out: File,' @'
    out: File,
    batched: bool,
    stats: Vec<(f64, u32, usize, u64)>,
    sink: PathBuf,
'@
  Set-SearchWriteControl $probe '            out,' @'
            out,
            batched: match env::var("SDBP_EVENT_WRITE").as_deref() {
                Ok("line") => true,
                Ok("fragments") => false,
                _ => panic!("Use the isolated event writer driver"),
            },
            stats: Vec::with_capacity(128),
            sink: dir.join("writer.json"),
'@
  Set-SearchWriteControl $probe '        writeln!(self.out, "{event}").unwrap();' @'
        struct Counter<'a> {
            file: &'a mut File,
            calls: u32,
            bytes: usize,
        }
        impl Write for Counter<'_> {
            fn write(&mut self, buffer: &[u8]) -> std::io::Result<usize> {
                let size = self.file.write(buffer)?;
                self.calls += 1;
                self.bytes += size;
                Ok(size)
            }
            fn flush(&mut self) -> std::io::Result<()> { self.file.flush() }
        }
        let mut dst = Counter { file: &mut self.out, calls: 0, bytes: 0 };
        let start = Instant::now();
        if self.batched {
            let mut bytes = serde_json::to_vec(&event).unwrap();
            bytes.push(b'\n');
            dst.write_all(&bytes).unwrap();
        } else {
            writeln!(dst, "{event}").unwrap();
        }
        self.stats.push((at, dst.calls, dst.bytes, start.elapsed().as_nanos() as u64));
'@
  Set-SearchWriteControl $probe '            Some("quit") => cx.quit(),' @'
            Some("quit") => {
                let p = self.probe.as_ref().unwrap();
                let mut file = File::create_new(&p.sink).unwrap();
                serde_json::to_writer(&mut file, &(p.batched, &p.stats)).unwrap();
                cx.quit();
            }
'@
  Push-Location $overlay
  try{
    & cargo build --release --bin gpui-write-control --locked --offline --features probe
    if($LASTEXITCODE){throw 'Diagnostic build failed'}
    if(Test-Path -LiteralPath $program){Copy-Item -LiteralPath $program -Destination "$overlay\previous.exe"}
    Copy-Item -LiteralPath "$env:CARGO_TARGET_DIR\release\gpui-write-control.exe" -Destination $program
    Write-Host 'Built diagnostic probe only' (Get-FileHash -LiteralPath $program).Hash
  }finally{Pop-Location}
}
if($Action -eq 'Build'){return}

if([IO.Path]::GetFileName($Distribution.TrimEnd('\','/')) -ne 'elasticsearch-8.6.1'){throw 'Require ES 8.6.1'}
# Copy the actual timing driver to the same depth. Only retarget imports and
# choose which method writes events. Never change polling or timing windows.
$temp=(New-Item -ItemType Directory -Path "$root\.orca\gp-events-$stamp").FullName
$driver="$temp\gp.cjs"
Copy-Item -LiteralPath "$PSScriptRoot\gp.cjs" -Destination $driver
Set-SearchWriteControl $driver "require('../live/phase-two-ui.cjs')" "require('../../tests/live/phase-two-ui.cjs')"
Set-SearchWriteControl $driver "require('./cross.cjs')" "require('../../tests/gpui/event-writes.cjs')"
Set-SearchWriteControl $driver '  const log = fs.openSync(path.join(folder,' @'
  env.SDBP_EVENT_WRITE = report.label
  const log = fs.openSync(path.join(folder,
'@
$launcher="$temp\run-local-es.ps1"
Copy-Item -LiteralPath "$root\tests\live\run-local-es.ps1" -Destination $launcher
Set-SearchWriteControl $launcher "'tests\native-ui\run.cjs'" "'.orca\gp-events-$stamp\gp.cjs'"
$oldMode=$env:SDBP_GP_MODE
$oldExe=$env:SDBP_GP_EXE
$log=if($Pilot){"$work\EventPilot.log"}else{"$work\EventWrites.log"}
try {
  $env:SDBP_GP_MODE=if($Pilot){'crosscheck'}else{'cross'}
  $env:SDBP_GP_EXE=$program
  if(Test-Path -LiteralPath $log){Copy-Item -LiteralPath $log -Destination "$overlay\previous.log"}
  & $launcher -Mode nativeui -Distribution $Distribution -Port $Port *> $log
  if($LASTEXITCODE){throw 'Check event control log'}
  $flags=@('--verify')
  if($Pilot){$flags+='--pilot'}
  & node "$PSScriptRoot\event-writes.cjs" @flags
  if($LASTEXITCODE){throw 'Reject incomplete measurement'}
}catch{
  Get-Content -LiteralPath $log -Tail 10
  throw
}finally{
  $env:SDBP_GP_MODE=$oldMode
  $env:SDBP_GP_EXE=$oldExe
}
