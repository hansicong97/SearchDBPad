# PowerShell 7, Windows. Run after npm run build. No user profile or existing
# Elasticsearch data/configuration is reused. All writes stay in a fresh folder.
[CmdletBinding()]
param(
  [Parameter(Mandatory)][string]$Distribution,
  [string]$Java8Home = $env:JAVA_HOME,
  [ValidateRange(1024,64000)][int]$Port = 19281,
  [ValidateSet('probe','workbench','ui','auth','nativeui')][string]$Mode = 'workbench',
  [switch]$NativeProbe,
  [switch]$PreviewAsar,
  [switch]$Benchmark,
  [switch]$LatencyOnly
)
$ErrorActionPreference = 'Stop'
$project = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..\..')).Path
$homeDir = (Resolve-Path -LiteralPath $Distribution).Path
if ($homeDir -notmatch '\\elasticsearch-(6|8)\.(\d+)\.(\d+)(?:-.*)?$') { throw 'Expected an Elasticsearch 6.x or 8.x Windows distribution' }
$major = [int]$Matches[1]
$expected = "$major.$($Matches[2]).$($Matches[3])"
if ($Mode -eq 'auth' -and $major -ne 8) { throw 'The disposable file realm test requires Elasticsearch 8' }
if ($NativeProbe -and ($major -ne 8 -or $Mode -notin @('workbench','ui'))) { throw 'Native comparison requires ES 8 and workbench or ui mode' }
if ($LatencyOnly -and !$Benchmark) { throw 'LatencyOnly requires -Benchmark' }
if ($Benchmark -and ($Mode -ne 'workbench' -or !(Test-Path -LiteralPath (Join-Path $project '.orca\bench\v041\dist\main\index.js')))) {
  throw 'Benchmark requires workbench mode and the compiled v0.4.1 baseline'
}
if ($NativeProbe -and !(Test-Path -LiteralPath (Join-Path $project 'native\probes\es8-readonly\target\debug\es8-readonly.exe'))) {
  throw 'Build the native ES8 test probe first'
}
$launcher = Join-Path $homeDir 'bin\elasticsearch.bat'
if (!(Test-Path -LiteralPath $launcher -PathType Leaf)) { throw 'Elasticsearch launcher is missing' }
if ($major -eq 6 -and (!$Java8Home -or !(Test-Path -LiteralPath (Join-Path $Java8Home 'bin\java.exe')))) { throw 'Set -Java8Home for Elasticsearch 6' }
$electron = Join-Path $project 'node_modules\electron\dist\electron.exe'
$test = Join-Path $PSScriptRoot 'workbench.cjs'
if ($PreviewAsar -and ($Mode -eq 'probe' -or $Benchmark)) { throw 'The preview check requires a desktop run without benchmarking' }
$appEntry = if ($Mode -eq 'nativeui') { 'tests\native-ui\run.cjs' }
  elseif ($PreviewAsar) { 'release\phase1-preview\win-unpacked\resources\app.asar' }
  else { 'dist\main\index.js' }
if ($Mode -ne 'probe' -and !(Test-Path -LiteralPath (Join-Path $project $appEntry))) { throw 'Build the selected desktop client first' }

$id = 'sdbp-' + [guid]::NewGuid().ToString('N')
$run = Join-Path $project ".orca\live\$id"
$base = "http://127.0.0.1:$Port"
$transport = $Port + 100
foreach ($p in @($Port, $transport)) {
  $listener = [Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback, $p)
  try { $listener.Start() } finally { $listener.Stop() }
}
$conf = Join-Path $run 'config'
foreach ($name in @('config','logs','data','tmp','config\jvm.options.d','profile')) {
  New-Item -ItemType Directory -Path (Join-Path $run $name) -Force | Out-Null
}
Copy-Item -LiteralPath (Join-Path $homeDir 'config\log4j2.properties') -Destination $conf
# Keep JVM version flags while redirecting every JVM diagnostic to this run.
$opts = Get-Content -LiteralPath (Join-Path $homeDir 'config\jvm.options') |
  Where-Object { $_ -notmatch '^-Xm[sx]|HeapDumpPath|ErrorFile|Xloggc:|Xlog:gc|^.*\+AlwaysPreTouch|^.*UseGCLogFileRotation|^.*NumberOfGCLogFiles|^.*GCLogFileSize' }
$opts | Set-Content -LiteralPath (Join-Path $conf 'jvm.options') -Encoding utf8NoBOM
$dir = $run.Replace('\','/')
$lines = @(
  "cluster.name: $id", 'node.name: query-fixture', 'network.host: 127.0.0.1',
  'http.host: 127.0.0.1', "http.port: $Port", 'discovery.type: single-node',
  "path.data: '$dir/data'", "path.logs: '$dir/logs'"
)
if ($major -eq 8) {
  $security = if ($Mode -eq 'auth') { 'true' } else { 'false' }
  $lines += @("transport.port: $transport", "xpack.security.enabled: $security",
    'xpack.security.autoconfiguration.enabled: false', 'xpack.ml.enabled: false',
    'ingest.geoip.downloader.enabled: false', 'xpack.watcher.enabled: false')
} else {
  $lines += "transport.tcp.port: $transport"
  if ($expected -ne '6.2.4') {
    $lines += @('xpack.security.enabled: false', 'xpack.ml.enabled: false', 'xpack.watcher.enabled: false')
  }
}
$lines | Set-Content -LiteralPath (Join-Path $conf 'elasticsearch.yml') -Encoding utf8NoBOM
$previous = @{}
foreach ($key in @('ES_PATH_CONF','ES_TMPDIR','ES_JAVA_HOME','JAVA_HOME','ES_JAVA_OPTS','SDBP_LIVE_URL','SDBP_LIVE_ID','SDBP_LIVE_DIR','SDBP_LIVE_PASSWORD','SDBP_NATIVE_PROBE','SDBP_LIVE_MODE','NODE_ENV','ELECTRON_RUN_AS_NODE','SDBP_BENCH','SDBP_START')) {
  $previous[$key] = [Environment]::GetEnvironmentVariable($key)
}
$env:ES_PATH_CONF = $conf
$env:ES_TMPDIR = Join-Path $run 'tmp'
$env:ES_JAVA_HOME = if ($major -eq 8) { Join-Path $homeDir 'jdk' } else { $Java8Home }
$env:JAVA_HOME = $env:ES_JAVA_HOME
$heap = if ($major -eq 8) { '512m' } else { '384m' }
$env:ES_JAVA_OPTS = "-Xms$heap -Xmx$heap -XX:ActiveProcessorCount=2 -XX:HeapDumpPath=$dir/logs -XX:ErrorFile=$dir/logs/hs_err_pid%p.log"
$process = $null
try {
  $headers = @{}
  if ($Mode -eq 'auth') {
    # Only the newly created file realm gets a user. One index is readable,
    # the other can be created for this test but cannot be searched.
    $userTool = Join-Path $homeDir 'bin\elasticsearch-users.bat'
    if (!(Test-Path -LiteralPath $userTool) -or $env:ES_PATH_CONF -ne (Join-Path $run 'config')) {
      throw 'Expected a dedicated Elasticsearch file realm'
    }
    @(
      'workbench_fixture:', '  cluster: [ "monitor" ]', '  indices:',
      '    - names: [ "sdbp-orders-a" ]', '      privileges: [ "create_index", "index", "read", "view_index_metadata", "monitor" ]',
      '    - names: [ "sdbp-orders-b" ]', '      privileges: [ "create_index", "view_index_metadata", "monitor" ]'
    ) | Set-Content -LiteralPath (Join-Path $conf 'roles.yml') -Encoding utf8NoBOM
    foreach ($name in @('users', 'users_roles')) {
      New-Item -Path (Join-Path $conf $name) -ItemType File | Out-Null
    }
    $password = [Convert]::ToHexString([Security.Cryptography.RandomNumberGenerator]::GetBytes(24))
    @($password, $password) | & $userTool useradd sdbp_local -r workbench_fixture | Out-Null
    if ($LASTEXITCODE -or !(Test-Path -LiteralPath (Join-Path $conf 'users'))) { throw 'Failed to provision the disposable test user' }
    $headers.Authorization = 'Basic ' + [Convert]::ToBase64String([Text.Encoding]::UTF8.GetBytes("sdbp_local:$password"))
  }
  Write-Host "START $expected $base run=$id"
  $process = Start-Process -FilePath $launcher -ArgumentList @('-s') -WorkingDirectory $run -WindowStyle Hidden -PassThru -RedirectStandardOutput (Join-Path $run 'stdout.txt') -RedirectStandardError (Join-Path $run 'stderr.txt')
  $limit = [DateTime]::UtcNow.AddSeconds(150)
  $identity = $null
  while ([DateTime]::UtcNow -lt $limit -and !$process.HasExited) {
    try { $identity = Invoke-RestMethod -Uri "$base/" -Headers $headers -NoProxy -TimeoutSec 2 } catch { $identity = $null }
    if ($identity) { break }
    Start-Sleep -Milliseconds 400
  }
  if (!$identity) {
    Get-Content -LiteralPath (Join-Path $run 'stderr.txt'),(Join-Path $run 'stdout.txt') -Tail 13
    $log = Join-Path $run "logs\$id.log"
    if (Test-Path -LiteralPath $log) { Get-Content -LiteralPath $log -Tail 15 }
    throw 'Isolated Elasticsearch did not start'
  }
  if ($identity.cluster_name -ne $id -or $identity.version.number -ne $expected) { throw 'Unexpected server, refusing fixture writes' }
  Write-Host "READY $expected $base"
  if ($Mode -ne 'probe') {
    $env:SDBP_LIVE_URL = $base
    $env:SDBP_LIVE_ID = $id
    $env:SDBP_LIVE_DIR = $run
    $env:SDBP_LIVE_PASSWORD = if ($Mode -eq 'auth') { $password } else { $null }
    $env:SDBP_NATIVE_PROBE = if ($NativeProbe) { '1' } else { $null }
    $env:SDBP_LIVE_MODE = $Mode
    $env:NODE_ENV = 'production'
    $env:ELECTRON_RUN_AS_NODE = $null
    if ($Mode -eq 'nativeui') {
      & node (Join-Path $project $appEntry)
      if ($LASTEXITCODE) { throw "Native window check failed for $expected" }
      return
    }
    $passes = if ($Mode -eq 'ui') { @('ui', 'restart', 'unreadable') } else { @($Mode) }
    foreach ($pass in $passes) {
      $env:SDBP_LIVE_MODE = $pass
      $report = if ($pass -in @('restart','unreadable')) { "$pass.json" } else { 'passed.json' }
      $profile = Join-Path $run 'profile'
      if ($pass -eq 'unreadable') {
        $profile = Join-Path $run 'profile-unreadable'
        New-Item -ItemType Directory -Path $profile | Out-Null
      }
      $argsForApp = @(('--user-data-dir="' + $profile + '"'), '--disable-gpu', ('"' + $test + '"'))
      if ($PreviewAsar) { $argsForApp += '--preview-asar' }
      $app = Start-Process -FilePath $electron -ArgumentList $argsForApp -WorkingDirectory $project -WindowStyle Hidden -PassThru -RedirectStandardOutput (Join-Path $run "$pass.log") -RedirectStandardError (Join-Path $run "$pass.err")
      if (!$app.WaitForExit(180000)) { $app.Kill($true); throw 'Desktop test timed out' }
      Get-Content -LiteralPath (Join-Path $run "$pass.log") -Tail 30
      if ($app.ExitCode -ne 0 -or !(Test-Path -LiteralPath (Join-Path $run $report))) {
        Get-Content -LiteralPath (Join-Path $run "$pass.err") -Tail 25
        throw "Desktop check failed for $expected"
      }
    }
    if ($Benchmark) {
      $benchScript = Join-Path $PSScriptRoot 'benchmark.cjs'
      $indices = if ($LatencyOnly) { 5 } else { 1..5 }
      foreach ($index in $indices) {
        $order = if ($index % 2) { @('v041','current') } else { @('current','v041') }
        foreach ($build in $order) {
          $label = "$build-$index"
          $profile = Join-Path $run $label
          New-Item -ItemType Directory -Path $profile | Out-Null
          $params = @(('--user-data-dir="' + $profile + '"'), '--disable-gpu', ('"' + $benchScript + '"'))
          if ($LatencyOnly) { $params += '--latency-only' }
          $env:SDBP_BENCH = $label
          $env:SDBP_START = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
          $app = Start-Process -FilePath $electron -ArgumentList $params -WorkingDirectory $project -WindowStyle Hidden -PassThru -RedirectStandardOutput (Join-Path $run "$label.log") -RedirectStandardError (Join-Path $run "$label.err")
          if (!$app.WaitForExit(150000)) { $app.Kill($true); throw "Benchmark timed out for $label" }
          Get-Content -LiteralPath (Join-Path $run "$label.log") -Tail 8
          if ($app.ExitCode -ne 0 -or !(Test-Path -LiteralPath (Join-Path $run "$label.json"))) {
            Get-Content -LiteralPath (Join-Path $run "$label.err") -Tail 14
            throw "Benchmark failed for $label"
          }
        }
      }
    }
  }
} finally {
  foreach ($key in $previous.Keys) { [Environment]::SetEnvironmentVariable($key, $previous[$key]) }
  if ($process -and !$process.HasExited) {
    # This handle belongs to the isolated launcher created above. Never stop
    # by process name, port or PID supplied by the server.
    $process.Kill($true)
    [void]$process.WaitForExit(10000)
  }
  Write-Host "STOP $expected run=$id"
}
