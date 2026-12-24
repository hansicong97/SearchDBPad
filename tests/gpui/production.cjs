'use strict'

// Tests the exact release executable. The relay checks four read-only
// requests and copies only the live upstream JSON response, byte for byte.
// Use servers.ps1 -Mode Production, or --verify for offline revalidation.
const assert = require('node:assert/strict')
const http = require('node:http')
const { once } = require('node:events')
const crypto = require('node:crypto')
const fs = require('node:fs')
const path = require('node:path')
const { drive, checkRows } = require('./package-driver.cjs')
const pair = require('./same-node.cjs')
const { planned, checkScreens } = require('./verify-matrix.cjs')
const root = path.resolve(__dirname, '../..')
const dist = path.join(root, 'release/gpui-rc2')
const executable = path.join(dist, 'searchdbpad-gpui.exe')
const hash = bytes => crypto.createHash('sha256').update(bytes).digest('hex')
const digest = file => hash(fs.readFileSync(file))
const drivers = () => Object.fromEntries(['production.cjs', 'package-driver.cjs', 'package-window.ps1', 'same-node.cjs']
  .map(name => [name, digest(path.join(__dirname, name))]))
const rows = ['000777','0022','000000011','003'].map((id,i)=>({ id, status:i%2?'paid':'failed' }))
const expected = ['verified disposable identity and version', 'four synthetic orders committed',
  'four verified read requests and upstream responses', 'primary key widths and status markers in server order',
  'new tab, switch and close with no other requests', 'new connection and switch back with no other requests',
  'normal exit and same uninstrumented executable']
const matchAll = { query: { match_all: {} }, size: 20 }
const select = { q:'*:*', rows:'20', start:'0', wt:'json' }

function spec(engine, topology, id) {
  const solr = engine === 'solr'
  const cloud = topology === 'collection'
  assert.equal(topology, solr ? cloud?'collection':'core' : 'node')
  assert.match(id, /^sdbp-[0-9a-f]{32}$/)
  const index = solr ? id : 'orders'
  const primary = solr ? cloud?'sku':'id' : '_id'
  const routes = solr ? ['GET /solr/admin/info/system?wt=json',
    cloud ? 'GET /solr/admin/collections?action=LIST&wt=json' : 'GET /solr/admin/cores?action=STATUS&indexInfo=false&wt=json',
    'GET /solr/'+id+'/schema?wt=json', 'GET /solr/'+id+'/select']
    : ['GET /', 'GET /_cat/indices?format=json&h=index', 'GET /orders/_mapping', 'POST /orders/_search']
  return { index, primary, routes, solr, cloud }
}

function validateRoutes(report) {
  const { solr, routes, primary } = spec(report.engine,report.topology,report.id)
  assert.equal(report.primary, primary)
  assert.equal(report.requests.length,4)
  for (const [i,route] of report.requests.entries()) {
    assert.equal(solr && i===3 ? route.split('?')[0] : route, routes[i])
    if(solr && i===3) {
      const params = new URL(route.slice(4),'http://127.0.0.1').searchParams
      assert.deepEqual([...params].sort(),Object.entries(select).sort())
    }
  }
  assert.deepEqual(report.query,solr?select:matchAll)
  assert.equal(report.upstream.length,4)
  for(const item of report.upstream) {
    assert.equal(item.status,200)
    assert.ok(Number.isSafeInteger(item.bytes) && item.bytes>0)
    assert.match(item.sha256,/^[0-9a-f]{64}$/)
  }
  assert.deepEqual([...report.rows].sort((a,b)=>a.id.localeCompare(b.id)),
    [...rows].sort((a,b)=>a.id.localeCompare(b.id)))
}

function releaseHash() {
  const binary = fs.readFileSync(executable)
  assert.equal(binary.includes('SDBP_GP_DIR'),false)
  assert.equal(binary.includes('SDBP_GP_TEST_AUTH'),false)
  const sha = hash(binary)
  assert.equal(fs.readFileSync(path.join(dist,'SHA256SUMS.txt'),'utf8').split(/\r?\n/)[0],sha+'  '+path.basename(executable))
  return sha
}

async function live() {
  const { SDBP_FIXTURE_URL: base, SDBP_FIXTURE_ID: id, SDBP_FIXTURE_DIR: run,
    SDBP_FIXTURE_VERSION: version, SDBP_FIXTURE_ENGINE: engine,
    SDBP_FIXTURE_MODE: mode, SDBP_FIXTURE_TOPOLOGY: topology } = process.env
  assert.equal(mode,'Production')
  const { index, primary, routes, solr, cloud } = spec(engine,topology,id)
  assert.ok(planned().some(p=>p.engine===engine && p.version===version && p.cloud===cloud))
  assert.equal(run,path.join(root,'.orca/gpui-rc2/runs',id))
  assert.equal(fs.realpathSync.native(run).toLowerCase(),run.toLowerCase())
  const { origin, port } = new URL(base)
  assert.equal(base,'http://127.0.0.1:'+port+(solr?'/solr':''))
  assert.ok(Number(port)>=11000 && Number(port)<=63000)
  const report = { mode,id,version,engine,topology,primary,
    executableSha256:releaseHash(), drivers:drivers(), checks:[], native:[], requests:[], upstream:[], screens:[] }
  function done() { report.checks.push(expected[report.checks.length]) }
  let verified = false
  async function request(method, uri, body, bulk = false) {
    assert.ok(verified || method==='GET')
    const response=await fetch(base+uri, {method,body:bulk?body:JSON.stringify(body),redirect:'error',
      headers:{'content-type':bulk?'application/x-ndjson':'application/json'},signal:AbortSignal.timeout(20000)})
    assert.ok(response.ok,'Fixture HTTP '+response.status)
    return response.json()
  }
  if (solr) {
    const info = await request('GET','/admin/info/system?wt=json')
    assert.equal(info.lucene['solr-spec-version'],version)
    assert.equal(info.mode==='solrcloud',cloud)
    const listing = await request('GET',routes[1].slice('GET /solr'.length))
    assert.deepEqual(cloud?listing.collections:Object.keys(listing.status),[id])
    const before = await request('GET','/'+id+'/schema?wt=json')
    assert.equal(before.schema.uniqueKey,primary)
  } else {
    const info = await request('GET','/')
    assert.equal(info.cluster_name,id)
    assert.equal(info.version.number,version)
    assert.equal(info.version.distribution==='opensearch', engine==='opensearch')
  }
  verified = true
  done()
  if (solr) {
    await request('POST','/'+index+'/schema?wt=json',
      { 'add-field':{name:'status',type:'string',stored:true,indexed:true,multiValued:false} })
    await request('POST','/'+index+'/update?commit=true&wt=json',
      rows.map(row=>({[primary]:row.id,status:row.status})))
  } else {
    const old = version.startsWith('6.')
    const fields = {properties:{status:{type:'keyword'}}}
    await request('PUT','/'+index,{settings:{number_of_shards:1,number_of_replicas:0},mappings:old?{order:fields}:fields})
    const bulk = rows.flatMap(({id:_id,status})=>[JSON.stringify({index:{_id}}),JSON.stringify({status})])
    const result = await request('POST','/'+index+'/'+(old?'order/':'')+'_bulk?refresh=true',bulk.join('\n')+'\n',true)
    assert.equal(result.errors,false)
    assert.equal(result.items.length,4)
  }
  done()

  // The clients below use the exact same isolated node and four documents.
  // Their independent read proxies never see the release program's requests.
  report.comparison = await pair.compare(report)
  // Never accept a user-supplied upstream, a redirect, credentials, or any
  // route outside the four exact requests. No canned successful response.
  let failure, count = 0
  const proxy = http.createServer(async (req,res) => {
    try {
      const i = count++
      const route = req.method+' '+req.url
      const search = i===3
      assert.ok(!req.headers.authorization && !req.headers.cookie)
      assert.equal(solr && search ? route.split('?')[0] : route, routes[i])
      const data = []
      let bytes = 0
      for await (const part of req) {
        bytes += part.length
        assert.ok(bytes<4096)
        data.push(part)
      }
      const body = bytes ? Buffer.concat(data) : undefined
      if (solr && search) {
        const qs = new URL(req.url,origin).searchParams
        assert.deepEqual([...qs].sort(),Object.entries(select).sort())
        report.query = Object.fromEntries(qs)
      }
      if (req.method==='POST') {
        report.query = JSON.parse(body.toString())
        assert.deepEqual(report.query,matchAll)
      } else assert.equal(bytes,0)
      const server = await fetch(origin+req.url, {
        method:req.method,headers:{'content-type':'application/json','accept-encoding':'identity'},
        body,redirect:'error',signal:AbortSignal.timeout(18000)
      })
      assert.equal(server.status,200)
      assert.ok(!server.headers.get('content-encoding'))
      const reply = Buffer.from(await server.arrayBuffer())
      const raw = JSON.parse(reply.toString('utf8'))
      if (i===0) {
        if(solr) {
          assert.equal(raw.lucene['solr-spec-version'],version)
          assert.equal(raw.mode==='solrcloud',cloud)
        } else {
          assert.equal(raw.cluster_name,id)
          assert.equal(raw.version.number,version)
        }
      } else if (i===1) {
        const names = solr ? cloud?raw.collections:Object.keys(raw.status) : raw.map(r=>r.index)
        assert.deepEqual(names,[index])
      } else if (i===2) {
        if(solr) assert.equal(raw.schema.uniqueKey,primary)
        else assert.ok(raw[index].mappings)
      } else if (search) {
        const total = solr ? raw.response.numFound : raw.hits.total?.value??raw.hits.total
        assert.equal(total,rows.length)
        report.rows = solr
          ? raw.response.docs.map(doc=>({ id:doc[primary], status:doc.status }))
          : raw.hits.hits.map(doc=>({ id:doc._id, status:doc._source.status }))
      }
      report.upstream.push({ status:server.status,bytes:reply.length,sha256:hash(reply) })
      report.requests.push(route)
      res.writeHead(server.status,{'content-type':server.headers.get('content-type') || 'application/json'})
      res.end(reply)
    } catch (e) {
      failure ||= e
      res.writeHead(400).end()
    }
  })
  proxy.listen(0,'127.0.0.1')
  await once(proxy,'listening')
  const endpoint='http://127.0.0.1:'+proxy.address().port+(solr?'/solr':'')
  let screen
  try {
    screen = await drive({ executable,dir:run,engine,endpoint,report,error:()=>failure,live:true })
    if(failure) throw failure
    assert.equal(count,4)
    validateRoutes(report)
    done()
    checkRows(screen,report.rows)
    done()
    done()
    done()
  } finally {
    proxy.close()
    proxy.closeAllConnections()
  }
  assert.equal(report.exitCode,0)
  assert.equal(report.executableSha256,releaseHash())
  assert.deepEqual(report.drivers,drivers())
  done()
  const prefix = engine==='elasticsearch'?'package':engine
  for (const name of ['results','tabs','connections']) {
    const output = path.join(run,name+'.png')
    fs.copyFileSync(path.join(run,prefix+'-'+name+'.png'),output,fs.constants.COPYFILE_EXCL)
    report.screens.push({ name,scale:screen.scale,width:screen.width,height:screen.height,sha256:digest(output) })
  }
  report.ok = true
  fs.writeFileSync(path.join(run,'report.json'), JSON.stringify(report,null,2)+'\n',{flag:'wx'})
  console.log('PASS real node, uninstrumented release, rendered rows, tabs, connections and WM_CLOSE')
}

function verify(existing = []) {
  const ids = new Set(existing)
  const sha = releaseHash()
  const harness = digest(path.join(__dirname,'servers.ps1'))
  const scripts = drivers()
  const versions = pair.versions()
  return planned().map(({key,version,engine,cloud})=>{
    const file = 'live/'+key+'/Production.json'
    const output = path.join(dist,'evidence',file)
    const data = JSON.parse(fs.readFileSync(output,'utf8'))
    assert.ok(data.ok && data.loopbackVerified && data.terminatedOwnedProcesses)
    assert.equal(data.mode,'Production')
    assert.equal(data.engine,engine)
    assert.equal(data.version,version)
    assert.equal(data.topology,engine==='solr'?cloud?'collection':'core':'node')
    assert.equal(data.harnessSha256,harness)
    assert.equal(data.executableSha256,sha)
    assert.deepEqual(data.drivers,scripts)
    assert.ok(!ids.has(data.id))
    ids.add(data.id)
    assert.deepEqual(data.checks,expected)
    assert.deepEqual(data.native.map(d=>d.step),['Connect','Select','Run','Results'])
    assert.equal(data.exitCode,0)
    validateRoutes(data)
    pair.validate(data.comparison,data,versions)
    const projected = data.comparison.result.pages.flatMap(p=>p.hits.map(h=>({id:h.id,status:h.fields.status})))
    const byId = (a,b)=>a.id.localeCompare(b.id)
    assert.deepEqual(projected.sort(byId),data.rows.slice().sort(byId))
    checkRows(data.native[3],data.rows)
    const folder = 'production/'+key
    const names = checkScreens(folder,data.screens)
    assert.deepEqual([...names],['results','tabs','connections'])
    return { key, version, engine, cloud, file, id:data.id, sha256:digest(output),
      checks:data.checks.length, sameNodeChecks:data.comparison.checks.length, screenshots:[...names].map(n=>folder+'/'+n+'.png') }
  })
}
module.exports={verify,validateRoutes}
if(require.main===module) {
  if(process.argv.includes('--verify')) console.log('PASS',verify().length,'live release windows')
  else live().catch(error=>{ console.error(error);process.exitCode=1 })
}
