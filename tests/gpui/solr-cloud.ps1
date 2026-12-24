# One external ZooKeeper plus a single Solr node with two logical shards.
# Every path is allocated by servers.ps1. No access to an existing ensemble.
function Start-SearchCoordinator {
  $coordData=New-Item -ItemType Directory -Path "$run\coordinator"
  $configPath="$run\config\zoo.cfg"
  Write-TestText $configPath @(
    "dataDir=$dir/coordinator",
    'tickTime=2000','clientPortAddress=127.0.0.1',"clientPort=$coordinatorPort",
    'admin.enableServer=false','standaloneEnabled=true','4lw.commands.whitelist=ruok'
  )
  $classPath="$cwd\solr-webapp\webapp\WEB-INF\lib\*;$cwd\lib\ext\*;$cwd\lib\*"
  $zkArgs=@(
    '-Xms48m','-Xmx192m','-XX:ActiveProcessorCount=2',"-Djava.io.tmpdir=$dir/tmp",
    "-XX:ErrorFile=$dir/logs/zk_err_pid%p.log",'-Dfile.encoding=UTF-8',
    '-Dzookeeper.admin.enableServer=false','-Dzookeeper.jmx.log4j.disable=true',
    '-Dzookeeper.nio.numSelectorThreads=1','-Dzookeeper.nio.numWorkerThreads=3',
    '-Dzookeeper.preAllocSize=512',"-Dsolr.log.dir=$dir/logs","-Dlog4j.configurationFile=$cwd\resources\log4j2.xml",
    '-cp',$classPath,'org.apache.zookeeper.server.ZooKeeperServerMain',$configPath
  )|ForEach-Object {if($_ -match '\s'){'"'+$_+'"'}else{$_}}
  Start-Process -FilePath $launcher -WindowStyle Hidden -WorkingDirectory $coordData.FullName -ArgumentList $zkArgs -PassThru -RedirectStandardOutput "$run\zk.log" -RedirectStandardError "$run\zk.err"
}
function Confirm-SearchCoordinator {
  $readyBy=[datetime]::UtcNow.AddSeconds(35)
  while([datetime]::UtcNow -lt $readyBy -and !$coordinator.HasExited){
    $bound=@([Net.NetworkInformation.IPGlobalProperties]::GetIPGlobalProperties().GetActiveTcpListeners()|Where-Object Port -eq $coordinatorPort)
    if($bound.Count){
      if($bound.Count -ne 1 -or !$bound[0].Address.Equals([Net.IPAddress]::Loopback)){throw 'Expected one loopback-only ZooKeeper listener'}
      if(!(Test-Path -LiteralPath "$run\coordinator\version-2")){throw 'No data for this ZooKeeper instance'}
      return
    }
    Start-Sleep -Milliseconds 250
  }
  throw "No private ZooKeeper server, see $run\zk.err"
}

function New-SearchFixtureCollection($Info) {
  if($Info.lucene.'solr-spec-version' -ne $version -or $Info.mode -ne 'solrcloud' -or
     !$Info.solr_home -or [IO.Path]::GetFullPath($Info.solr_home).TrimEnd('\') -ne $solrHome -or
     $Info.zkHost -ne "127.0.0.1:$coordinatorPort" -or $coordinator.HasExited -or $server.HasExited){
     throw 'Unexpected SolrCloud server home, mode, version or coordinator'
  }
  $before=Get-SearchFixture '/admin/collections?action=LIST&wt=json'
  if($null -eq $before.collections -or $before.collections.Count -ne 0){throw 'Expected a fresh empty SolrCloud node'}
  $nodes=Get-SearchFixture '/admin/collections?action=CLUSTERSTATUS&wt=json'
  if($nodes.cluster.live_nodes.Count -ne 1 -or $nodes.cluster.live_nodes[0] -ne "127.0.0.1:$($Port)_solr"){
    throw 'Unexpected member in the private test cloud'
  }
  $action="/admin/collections?action=CREATE&name=$id&numShards=2&replicationFactor=1&collection.configName=$id-cfg&wt=json"
  if($Engine -eq 'solr8'){$action+='&maxShardsPerNode=2'}
  $provision=[Net.Http.HttpClient]::new($handler,$false)
  try {
    $provision.Timeout=[TimeSpan]::FromSeconds(75)
    $body=$provision.GetStringAsync("$base$action").GetAwaiter().GetResult()|ConvertFrom-Json
    if($body.error -or $body.responseHeader.status -ne 0){throw 'Disposable collection unavailable'}
  }finally{$provision.Dispose()}
  $readyBy=[datetime]::UtcNow.AddSeconds(60)
  while([datetime]::UtcNow -lt $readyBy -and !$coordinator.HasExited -and !$server.HasExited){
    $status=Get-SearchFixture "/admin/collections?action=CLUSTERSTATUS&collection=$id&wt=json"
    $shards=$status.cluster.collections.$id.shards
    if($shards.shard1.state -eq 'active' -and $shards.shard2.state -eq 'active'){
      $catalog=Get-SearchFixture '/admin/collections?action=LIST&wt=json'
      if($catalog.collections.Count -eq 1 -and $catalog.collections[0] -ceq $id){
        $schema=Get-SearchFixture "/$id/schema?wt=json"
        if($schema.schema.uniqueKey -cne 'sku'){throw 'Expected the private SKU schema before seeding'}
        return
      }
      throw 'Unexpected test collection catalog'
    }
    Start-Sleep -Milliseconds 300
  }
  throw 'Two active logical shards required'
}
