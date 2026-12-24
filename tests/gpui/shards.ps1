# Sourced only by servers.ps1 for the two-node acceptance case.
# Both paths and every seed belong to this fixture. No default port discovery.
function Get-SearchDiscovery([bool]$Primary){
  if($Engine.StartsWith('es6')){
    return @("discovery.zen.ping.unicast.hosts: ['127.0.0.1:$transport']",
      "node.master: $($Primary.ToString().ToLowerInvariant())")
  }
  "discovery.seed_hosts: ['127.0.0.1:$transport']"
  if($Primary){
    if($Engine -eq 'os2'){"cluster.initial_cluster_manager_nodes: ['fixture-one']"}
    else{"cluster.initial_master_nodes: ['fixture-one']"}
  }
}
function Start-SearchPeer {
  $peerPath="$run\peer"
  $peerBase=$peerPath.Replace('\','/')
  foreach($item in 'config','config\jvm.options.d','tmp','logs','data'){
    New-Item -ItemType Directory -Path "$peerPath\$item"|Out-Null
  }
  $other=$Port+1
  $wire=$transport+1
  $options=@("cluster.name: $id",'node.name: fixture-two','network.host: 127.0.0.1',
    'http.host: 127.0.0.1',"http.port: $other","path.data: '$peerBase/data'",
    "path.logs: '$peerBase/logs'")
  $options+=@(Get-SearchDiscovery $false)
  $options+=@($config | Where-Object {$_ -match '^(ingest\.|xpack\.)'})
  $options+=if($Engine.StartsWith('es6')){"transport.tcp.port: $wire"}else{"transport.port: $wire"}
  Copy-Item -LiteralPath "$conf\log4j2.properties" -Destination "$peerPath\config"
  $startArgs=$quoted
  if($open){
    Write-TestText "$peerPath\config\opensearch.yml" $options
    $env:OPENSEARCH_PATH_CONF="$peerPath\config"
    $env:OPENSEARCH_TMPDIR="$peerPath\tmp"
    $startArgs=$quoted | ForEach-Object {
      if($_ -match '^-Dopensearch\.path\.home='){$_}
      elseif($_ -match '^-D(java\.io|opensearch\.path\.conf=)|^-XX:(HeapDumpPath|ErrorFile)='){$_.Replace($dir,$peerBase)}
      else{$_}
    }
  }else{
    Write-TestText "$peerPath\config\elasticsearch.yml" $options
    Copy-Item -LiteralPath "$conf\jvm.options" -Destination "$peerPath\config"
    $env:ES_PATH_CONF="$peerPath\config"
    $env:ES_TMPDIR="$peerPath\tmp"
    $env:ES_JAVA_OPTS=$env:ES_JAVA_OPTS.Replace($dir,$peerBase)
  }
  $env:TEMP=$env:TMP="$peerPath\tmp"
  try{
    Start-Process -FilePath $launcher -ArgumentList $startArgs -WorkingDirectory $peerPath -WindowStyle Hidden -PassThru -RedirectStandardOutput "$peerPath\out.log" -RedirectStandardError "$peerPath\err.log"
  }finally{$env:TEMP=$env:TMP="$run\tmp"}
}
function Confirm-SearchPeers {
  $other=$Port+1
  $deadline=[datetime]::UtcNow.AddSeconds(150)
  while([datetime]::UtcNow -lt $deadline -and !$server.HasExited -and !$peer.HasExited){
    try {
      $one=Get-SearchFixture '/'
      $two=$client.GetStringAsync("http://127.0.0.1:$other/").GetAwaiter().GetResult()|ConvertFrom-Json
      if ($one.cluster_name -ne $id -or $two.cluster_name -ne $id -or
        $two.version.number -ne $version -or $one.name -ne 'fixture-one' -or $two.name -ne 'fixture-two') {
        throw 'Unexpected peer'
      }
      if ($one.cluster_uuid -and $one.cluster_uuid -ne '_na_' -and
          $one.cluster_uuid -eq $two.cluster_uuid -and (Get-SearchFixture '/_cluster/health').number_of_nodes -eq 2) {
        Write-Host 'Confirmed peer names, cluster UUID and version on the two fresh nodes'
        return
      }
    }catch{
      if ($_.Exception.Message -eq 'Unexpected peer'){throw}
    }
    Start-Sleep -Milliseconds 300
  }
  throw "Could not validate disposable peer. Inspect private logs under $id"
}
