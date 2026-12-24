# PowerShell 7, Windows. Run after npm run build. No user profile or existing
# Elasticsearch data/configuration is reused. All writes stay in a fresh folder.
[CmdletBinding()]
param(
  [Parameter(Mandatory)][string]$Distribution,
  [string]$Java8Home = $env:JAVA_HOME,
  [ValidateRange(1024,64000)][int]$Port = 19281,
  [ValidateSet('probe','nativeui')][string]$Mode='nativeui'
)
$ErrorActionPreference = 'Stop'
$project = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..\..')).Path
$homeDir = (Resolve-Path -LiteralPath $Distribution).Path
if ($homeDir -notmatch '\\elasticsearch-(6|8)\.(\d+)\.(\d+)(?:-.*)?$') { throw 'Expected an Elasticsearch 6.x or 8.x Windows distribution' }
$major = [int]$Matches[1]
$expected = "$major.$($Matches[2]).$($Matches[3])"
$launcher = Join-Path $homeDir 'bin\elasticsearch.bat'
if (!(Test-Path -LiteralPath $launcher -PathType Leaf)) { throw 'Elasticsearch launcher is missing' }
if ($major -eq 6 -and (!$Java8Home -or !(Test-Path -LiteralPath (Join-Path $Java8Home 'bin\java.exe')))) { throw 'Set -Java8Home for Elasticsearch 6' }
$appEntry = if ($Mode -eq 'nativeui') { 'tests\native-ui\run.cjs' }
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
foreach ($key in @('ES_PATH_CONF','ES_TMPDIR','ES_JAVA_HOME','JAVA_HOME','ES_JAVA_OPTS','SDBP_LIVE_URL','SDBP_LIVE_ID','SDBP_LIVE_DIR','SDBP_LIVE_PASSWORD','SDBP_NATIVE_PROBE','SDBP_LIVE_MODE','NODE_ENV','SDBP_BENCH','SDBP_START')) {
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
    $env:SDBP_LIVE_MODE = $Mode
    $env:NODE_ENV = 'production'
    if ($Mode -eq 'nativeui') {
      & node (Join-Path $project $appEntry)
      if ($LASTEXITCODE) { throw "Native window check failed for $expected" }
      return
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
