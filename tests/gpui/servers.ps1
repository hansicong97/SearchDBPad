# PowerShell 7 / Windows. Only the fixture process created here is terminated.
# Use existing binaries or verified distributions under .orca, never app profiles.
[CmdletBinding()]
param(
  [ValidateSet('es62','es63','es66','es68','es7','es8','es9','os1','os2','solr8','solr9')]
  [Parameter(Mandatory)][string]$Engine,
  [switch]$Cloud,
  [ValidateSet('Probe','Verify','Transfer','Workbench','Auth','Shards','Credentials','Operations','Picker','Tls','Production')][string]$Mode = 'Probe',
  [ValidateRange(11000,63000)][int]$Port = 29561,
  [string]$ElasticRoot = 'D:\softwarePV\elasticsearch',
  [string]$Java8 = 'C:\DevelopmentKit\java\jdk8u345-b01',
  [string]$Java17 = 'C:\DevelopmentKit\java\jdk-17.0.2'
)
$ErrorActionPreference='Stop'
$project=(Resolve-Path -LiteralPath "$PSScriptRoot\..\..").Path
$work="$project\.orca\gpui-rc2"
$version=@{es62='6.2.4';es63='6.3.2';es66='6.6.1';es68='6.8.23';es7='7.17.29';es8='8.6.1';es9='9.2.0';os1='1.3.20';os2='2.19.3';solr8='8.11.4';solr9='9.9.0'}[$Engine]
$open=$Engine.StartsWith('os')
$solr=$Engine.StartsWith('solr')
$kind=if($open){'opensearch'}elseif($solr){'solr'}else{'elasticsearch'}
$dual=$Mode -in 'Shards','Operations'
if ($Cloud) {
  if (!$solr -or $Mode -notin 'Probe','Verify','Transfer','Workbench','Production'){throw 'Cloud mode requires an anonymous Solr test'}
  . "$PSScriptRoot\solr-cloud.ps1"
  $coordinatorPort=$Port+1
}
if($dual){
  if($solr){throw 'Shard allocation is unavailable for this engine'}
  . "$PSScriptRoot\shards.ps1"
}
$auth=$Mode -in 'Auth','Credentials'
if ($auth -and $Engine -notin 'es68','es7','es8','es9','solr8','solr9','os1','os2'){throw 'No disposable authentication realm configured for this distribution'}
$homeDir=if ($Engine -in 'es62','es63','es66','es8'){
  $suffix=if($Engine -eq 'es66'){'-tianditu'}else{''}
  (Resolve-Path -LiteralPath "$ElasticRoot\elasticsearch-$version$suffix").Path
}else{(Resolve-Path -LiteralPath "$project\.orca\gpui-replacement\engines\$Engine").Path}
$id='sdbp-'+[guid]::NewGuid().ToString('N')
$run="$work\runs\$id"
$dir=$run.Replace('\','/')
$conf="$run\config"
$base="http://127.0.0.1:$Port"
$transport=$Port+100
$java=if($Engine.StartsWith('es6')){$Java8}elseif($solr -or $Engine -eq 'os1'){$Java17}else{"$homeDir\jdk"}
$production=$Mode -eq 'Production'
$uiMode=$Mode -in 'Workbench','Credentials','Operations','Picker','Tls','Production'
$executable=if($production){"$project\release\gpui-rc2\searchdbpad-gpui.exe"}elseif($uiMode){"$work\searchdbpad-gpui-probe.exe"}else{"$work\out\release\examples\accept.exe"}
if ($Mode -ne 'Probe'){
  if (!(Test-Path -LiteralPath $executable)){throw 'Build the acceptance example and GPUI probe first'}
  $executableHash=(Get-FileHash -LiteralPath $executable).Hash.ToLowerInvariant()
}
$started=[datetime]::UtcNow
if (!(Test-Path -LiteralPath "$java\bin\java.exe")){throw 'Test JDK unavailable'}
$ports=@($Port)
if($Cloud){$ports+=$coordinatorPort}
if(!$solr){$ports+=$transport}
if($dual){$ports+=@(($Port+1),($transport+1))}
foreach ($p in $ports){
  $l=[Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback,$p)
  try{$l.Start()}finally{$l.Stop()}
}
New-Item -ItemType Directory -Path $run |Out-Null
foreach($leaf in 'config','logs','data','tmp','profile','config\jvm.options.d'){
  New-Item -ItemType Directory -Path "$run\$leaf"|Out-Null
}
function Write-TestText([string]$name,[string[]]$lines){
  $lines | Set-Content -LiteralPath $name -Encoding utf8NoBOM
}
function Get-SearchFixture([string]$path) {
  $client.GetStringAsync("$base$path").GetAwaiter().GetResult() | ConvertFrom-Json -Depth 40
}
$handler=[Net.Http.SocketsHttpHandler]::new()
$handler.UseProxy=$false
$handler.AllowAutoRedirect=$false
$handler.ConnectTimeout=[TimeSpan]::FromSeconds(2)
$client=[Net.Http.HttpClient]::new($handler)
$client.Timeout=[TimeSpan]::FromSeconds(3)
$server=$null
$peer=$null
$coordinator=$null
$previous=@{}
foreach($key in @('JAVA_HOME','ES_PATH_CONF','ES_TMPDIR','ES_JAVA_HOME','ES_JAVA_OPTS','OPENSEARCH_PATH_CONF','OPENSEARCH_TMPDIR','TEMP','TMP','SDBP_FIXTURE_URL','SDBP_FIXTURE_ID','SDBP_FIXTURE_ENGINE','SDBP_FIXTURE_VERSION','SDBP_FIXTURE_MODE','SDBP_FIXTURE_DIR','SDBP_FIXTURE_TLS','SDBP_FIXTURE_SECRET','SDBP_FIXTURE_TOPOLOGY')){
  $previous[$key]=[Environment]::GetEnvironmentVariable($key)
}
try {
  $headers=@{}
  $password=$null
  if($auth){
    $password=[Convert]::ToHexString([Security.Cryptography.RandomNumberGenerator]::GetBytes(24))
    $headers.Authorization='Basic '+[Convert]::ToBase64String([Text.Encoding]::UTF8.GetBytes("sdbp_local:$password"))
  }
  if($auth){$client.DefaultRequestHeaders.Add('Authorization',$headers.Authorization)}
  $env:JAVA_HOME=$java
  $env:TEMP=$env:TMP="$run\tmp"
  $launcher="$java\bin\java.exe"
  $jvm=@('-Xms384m','-Xmx512m','-XX:ActiveProcessorCount=2',"-Djava.io.tmpdir=$dir/tmp","-XX:HeapDumpPath=$dir/logs","-XX:ErrorFile=$dir/logs/hs_err_pid%p.log",'-Dfile.encoding=UTF-8')
  $cwd=$run
  if ($solr) {
    $cwd="$homeDir\server"
    $base+='/solr'
    $solrHome="$run\data"
    Copy-Item -LiteralPath "$cwd\solr\solr.xml" -Destination $solrHome
    if($Cloud){
      Copy-Item -LiteralPath "$cwd\solr\configsets" -Destination "$solrHome\configsets" -Recurse
      # Deliberately use a non-id key on collections. Change only the schema
      # copy belonging to this fixture, before Solr uploads its default set.
      $schemaPath=Get-Item -Path "$solrHome\configsets\_default\conf\managed-schema*"
      $xml=Get-Content -LiteralPath $schemaPath.FullName -Raw
      if($schemaPath.Count -gt 1 -or $xml -notmatch '<uniqueKey>id</uniqueKey>' -or $xml -notmatch '<field name="id"'){throw 'Unexpected Solr config set'}
      $xml=$xml.Replace('<uniqueKey>id</uniqueKey>','<uniqueKey>sku</uniqueKey>').Replace('<field name="id"','<field name="sku"')
      Set-Content -LiteralPath $schemaPath.FullName -Value $xml -Encoding utf8NoBOM
      $coordinator=Start-SearchCoordinator
      Confirm-SearchCoordinator
      $jvm+=@("-DzkHost=127.0.0.1:$coordinatorPort","-Dbootstrap_confdir=$dir/data/configsets/_default/conf","-Dcollection.configName=$id-cfg",'-Dhost=127.0.0.1','-Djava.net.preferIPv4Stack=true')
    }else{
      New-Item -ItemType Directory -Path "$solrHome\$id"|Out-Null
      Copy-Item -LiteralPath "$cwd\solr\configsets\_default\conf" -Destination "$solrHome\$id\conf" -Recurse
      Write-TestText "$solrHome\$id\core.properties" @("name=$id")
    }
    if ($auth) {
      $salt=[Security.Cryptography.RandomNumberGenerator]::GetBytes(32)
      $hash=[Security.Cryptography.SHA256]::HashData([Security.Cryptography.SHA256]::HashData([byte[]]($salt+[Text.Encoding]::UTF8.GetBytes($password))))
      $credential=[Convert]::ToBase64String($hash)+' '+[Convert]::ToBase64String($salt)
      $security=@{authentication=@{class='solr.BasicAuthPlugin';blockUnknown=$true;credentials=@{sdbp_local=$credential}};authorization=@{class='solr.RuleBasedAuthorizationPlugin';'user-role'=@{sdbp_local='reader'};permissions=@(@{name='update';role='writer'},@{name='all';role='reader'})}}
      Write-TestText "$solrHome\security.json" @($security|ConvertTo-Json -Depth 8)
    }
    $arguments=$jvm+@('-Djetty.host=127.0.0.1',"-Djetty.port=$Port","-Dsolr.port.advertise=$Port","-Dsolr.solr.home=$dir/data","-Dsolr.install.dir=$homeDir","-Dsolr.log.dir=$dir/logs","-Dlog4j.configurationFile=$homeDir\server\resources\log4j2.xml",'-Dsolr.jetty.host=127.0.0.1','-Dsolr.modules=','-jar','start.jar','--module=http')
  } else {
    $config=@("cluster.name: $id",'node.name: fixture-one','network.host: 127.0.0.1','http.host: 127.0.0.1',"http.port: $Port","path.data: '$dir/data'","path.logs: '$dir/logs'")
    if($dual){$config+=@(Get-SearchDiscovery $true)}else{$config+='discovery.type: single-node'}
    Copy-Item -LiteralPath "$homeDir\config\log4j2.properties" -Destination $conf
    if($open) {
      # Add the Security plugin only to explicit Auth fixtures. No demo users. OS 1 uses the JVM libraries.
      foreach($name in 'lib','modules'){Copy-Item -LiteralPath "$homeDir\$name" -Destination "$run\$name" -Recurse}
      New-Item -ItemType Directory -Path "$run\plugins" |Out-Null
      $env:OPENSEARCH_PATH_CONF=$conf
      $env:OPENSEARCH_TMPDIR="$run\tmp"
      $config+=@("transport.port: $transport")
      if ($auth) {
        . "$PSScriptRoot\opensearch-auth.ps1"
        $config+=@(New-SearchFixtureRealm -RunPath $run -Distribution $homeDir -Version $version -FixtureName $id -JavaHome $Java17 -Secret $password)
      }
      Write-TestText "$conf\opensearch.yml" $config
      if($Engine -eq 'os2'){$jvm+=@('-Djava.security.manager=allow','-Djava.util.concurrent.ForkJoinPool.common.threadFactory=org.opensearch.secure_sm.SecuredForkJoinWorkerThreadFactory')}
      $arguments=$jvm+@('-Dopensearch',"-Dopensearch.path.home=$dir","-Dopensearch.path.conf=$dir/config",'-Dopensearch.distribution.type=zip','-Dopensearch.bundled_jdk=false','-cp',"$dir/lib/*",'org.opensearch.bootstrap.OpenSearch','-s')
    } else {
      $launcher="$homeDir\bin\elasticsearch.bat"
      $arguments=@('-s')
      $opts=Get-Content -LiteralPath "$homeDir\config\jvm.options" | Where-Object {$_ -notmatch '^-Xm[sx]|HeapDumpPath|ErrorFile|Xloggc:|Xlog:gc|^.*\+AlwaysPreTouch|^.*UseGCLogFileRotation|^.*NumberOfGCLogFiles|^.*GCLogFileSize'}
      Write-TestText "$conf\jvm.options" $opts
      if ($Engine.StartsWith('es6')){
        $config+="transport.tcp.port: $transport"
      } else {
        $config+=@("transport.port: $transport",'ingest.geoip.downloader.enabled: false')
      }
      if ($Engine -ne 'es62'){
        $config+=@("xpack.security.enabled: $($auth.ToString().ToLowerInvariant())",'xpack.ml.enabled: false','xpack.watcher.enabled: false')
      }
      if ($Engine -in 'es8','es9'){$config+='xpack.security.autoconfiguration.enabled: false'}
      Write-TestText "$conf\elasticsearch.yml" $config
      $env:ES_TMPDIR="$run\tmp"
      $env:ES_PATH_CONF=$conf
      $env:ES_JAVA_HOME=$java
      $env:ES_JAVA_OPTS=($jvm |Where-Object {$_ -notlike '-Djava.io*' -and $_ -notlike '-Xms*'}) -join ' '
      $env:ES_JAVA_OPTS+=' -Xms512m'
      if($auth){
        $userTool="$homeDir\bin\elasticsearch-users.bat"
        if(!(Test-Path -LiteralPath $userTool) -or $env:ES_PATH_CONF -ne "$run\config"){throw 'Missing test-only realm'}
        Write-TestText "$conf\roles.yml" @('fixture_role:','  cluster: [ "monitor" ]','  indices:',"    - names: [ ""$id"" ]",'      privileges: [ "create_index", "index", "read", "view_index_metadata", "monitor" ]')
        if ($Engine -eq 'es68') {
          # Older user tools require an interactive console. Supply the
          # supported bcrypt file-realm form without a password argument.
          . "$PSScriptRoot\opensearch-auth.ps1"
          $digest=Get-SearchFixtureHash -RunPath $run -JavaHome $Java17 -Secret $password
          Write-TestText "$conf\users" @("sdbp_local:$digest")
          Write-TestText "$conf\users_roles" @('fixture_role:sdbp_local')
        } else {
          foreach($name in 'users','users_roles'){New-Item -Path "$conf\$name" -ItemType File|Out-Null}
          @($password,$password)| & $userTool useradd sdbp_local -r fixture_role *> $null
          if ($LASTEXITCODE){throw 'File realm provisioning failed'}
        }
      }
    }
  }
  $quoted=$arguments|ForEach-Object {if ($_ -match '\s'){'"'+$_+'"'}else{$_}}
  Write-Host "Launching $Engine $Mode at $base for $id"
  $server=Start-Process -FilePath $launcher -ArgumentList $quoted -WorkingDirectory $cwd -WindowStyle Hidden -PassThru -RedirectStandardOutput "$run\out.log" -RedirectStandardError "$run\err.log"
  if ($auth -and $open) { $env:SDBP_FIXTURE_TLS=$null }
  $limit=[datetime]::UtcNow.AddSeconds(150)
  $identity=$null
  while([datetime]::UtcNow -lt $limit -and !$server.HasExited){
    try{
      if($solr){
        $info=Get-SearchFixture '/admin/info/system?wt=json'
        if($Cloud -and $info.mode -eq 'solrcloud') {break}
        $cores=Get-SearchFixture '/admin/cores?action=STATUS&indexInfo=false&wt=json'
        if($cores.status.$id.name -eq $id){$identity=@{name=$id;version=$info.lucene.'solr-spec-version'}}
      }else{
        $response=Get-SearchFixture '/'
        $identity=@{name=$response.cluster_name;version=$response.version.number}
      }
    }catch{$identity=$null}
    if ($identity){break}
    Start-Sleep -Milliseconds 350
  }
  if ($Cloud -and $info.mode -eq 'solrcloud') {
    New-SearchFixtureCollection $info
    $identity=@{name=$id;version=$info.lucene.'solr-spec-version'}
  }
  if(!$identity){throw "No identity from the disposable node. Inspect its private logs under $id"}
  if ($identity.name -ne $id -or $identity.version -ne $version -or $server.HasExited){throw 'Unexpected cluster or version. Refusing fixture access.'}
  if($dual){
    $peer=Start-SearchPeer
    Confirm-SearchPeers
  }
  Write-Host 'Confirmed random identity and version. Checking local listeners.'
  $listeners=@([Net.NetworkInformation.IPGlobalProperties]::GetIPGlobalProperties().GetActiveTcpListeners() |Where-Object {$_.Port -in $ports})
  if (@($listeners.Port|Sort-Object -Unique).Count -ne $ports.Count -or ($listeners|Where-Object {!$_.Address.Equals([Net.IPAddress]::Loopback)})){throw 'Expected loopback-only fixture listeners'}
  Write-Host "Verified $kind $version ($Mode)"
  if($Mode -ne 'Probe'){
    $env:SDBP_FIXTURE_ID=$id
    $env:SDBP_FIXTURE_URL=$base
    $env:SDBP_FIXTURE_ENGINE=$kind
    $env:SDBP_FIXTURE_VERSION=$version
    $env:SDBP_FIXTURE_DIR=$run
    $env:SDBP_FIXTURE_SECRET=$password
    $env:SDBP_FIXTURE_MODE=$Mode
    $env:SDBP_FIXTURE_TOPOLOGY=if($Cloud){'collection'}elseif($solr){'core'}elseif($dual){'pair'}else{'node'}
    if($uiMode){
      $scriptName=if($production){'production'}elseif($Mode -eq 'Credentials'){'credentials'}else{'workbench'}
      & node "$PSScriptRoot\$scriptName.cjs"
      if($LASTEXITCODE){throw "$Engine $Mode acceptance failed"}
    }else{
      $driver=Start-Process -FilePath $executable -WorkingDirectory $run -WindowStyle Hidden -RedirectStandardOutput "$run\driver.log" -RedirectStandardError "$run\driver.err" -PassThru
      $peak=0L
      try{
        $expires=[datetime]::UtcNow.AddMinutes(20)
        while(!$driver.WaitForExit(75)){
          if([datetime]::UtcNow -gt $expires){$driver.Kill($true);throw 'Test driver timeout'}
          $driver.Refresh()
          if(!$driver.HasExited){$peak=[math]::Max($peak,$driver.PeakWorkingSet64)}
        }
        Get-Content -LiteralPath "$run\driver.log" -Tail 12
        if ($driver.ExitCode -ne 0){
          Get-Content -LiteralPath "$run\driver.err" -Tail 5
          throw "$Engine $Mode acceptance failed"
        }
      }finally{if(!$driver.HasExited){$driver.Kill($true)};$driver.Dispose()}
    }
    $summary=Get-Content "$run\report.json" -Raw|ConvertFrom-Json -AsHashtable
    $reportedId=if($uiMode){$summary.id}else{$summary.identity}
    if(!$summary.ok -or $reportedId -cne $id -or $summary.engine -cne $kind -or $summary.version -cne $version -or $summary.mode -cne $Mode){
      throw 'Test evidence does not match the active fixture'
    }
    if ((Get-FileHash -LiteralPath $executable).Hash -ne $executableHash) {throw 'Driver changed during acceptance'}
    if ($production) {
      if ($summary.executableSha256 -ne $executableHash) {throw 'A different production build was exercised'}
    } elseif ($uiMode) {
      if ($summary.probeSha256 -ne $executableHash) {throw 'A different GUI was exercised'}
    } else {
      $summary.measures.driverPeakWorkingSetBytes=$peak
      $summary.driverSha256=$executableHash
    }
    $summary.startedAt=$started.ToString('o')
    $summary.verifiedAt=[datetime]::UtcNow.ToString('o')
    $summary.harnessSha256=(Get-FileHash -LiteralPath $PSCommandPath).Hash.ToLowerInvariant()
    $summary.loopbackVerified=$true
    $summary.topology=$env:SDBP_FIXTURE_TOPOLOGY
    if($Cloud){$summary.logicalShards=2;$summary.uniqueKey='sku'}elseif($solr){$summary.uniqueKey='id'}
    Write-TestText "$run\report.json" @($summary|ConvertTo-Json -Depth 12)
    $folder=if($Cloud){"$Engine-cloud"}else{$Engine}
    $evidence="$project\release\gpui-rc2\evidence\live\$folder"
    New-Item -ItemType Directory -Force -Path $evidence|Out-Null
    # Publish the evidence only after the owned processes exit.
  }
} finally {
  $client.Dispose()
  foreach($key in $previous.Keys){[Environment]::SetEnvironmentVariable($key,$previous[$key])}
  $shutdownFailed=$false
  foreach($owned in @($peer,$server,$coordinator)){
    if(!$owned){continue}
    try{
      if(!$owned.HasExited){$owned.Kill($true);if(!$owned.WaitForExit(20000)){$shutdownFailed=$true}}
    }catch{if(!$owned.HasExited){$shutdownFailed=$true}}
    finally{$owned.Dispose()}
  }
  if($shutdownFailed){throw 'Fixture shutdown failed'}
  Write-Host "Closed fixture $id"
}
if($Mode -ne 'Probe') {
  $summary.terminatedOwnedProcesses=$true
  Write-TestText "$run\report.json" @($summary|ConvertTo-Json -Depth 12)
  if ($production) {
    $images="$project\release\gpui-rc2\evidence\production\$folder"
    New-Item -ItemType Directory -Force -Path $images|Out-Null
    foreach ($shot in $summary.screens) {
      if ($shot.name -cnotin 'results','tabs','connections'){throw 'Unknown screenshot'}
      $file="$run\$($shot.name).png"
      if ((Get-FileHash -LiteralPath $file).Hash -ne $shot.sha256) {throw 'Capture changed'}
      Copy-Item -LiteralPath $file -Destination $images
    }
  }
  Copy-Item -LiteralPath "$run\report.json" -Destination "$evidence\$Mode.json"
}
