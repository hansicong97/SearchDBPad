'use strict'
// After production.cjs has validated the random identity and seeded four
// documents, run the native transport reader. No write routes, saved accounts,
// document bodies or renderer hooks are needed for the comparison.
const assert=require('node:assert/strict')
const fs=require('node:fs')
const http=require('node:http')
const path=require('node:path')
const {createHash}=require('node:crypto')
const {createInterface}=require('node:readline')
const {spawn}=require('node:child_process')
const {once}=require('node:events')
const {isDeepStrictEqual}=require('node:util')
const root=path.resolve(__dirname,'../..')
const cli=path.join(root,'native/transport/target/debug/transport-cli.exe')
const hash=bytes=>createHash('sha256').update(bytes).digest('hex')
const digest=file=>hash(fs.readFileSync(file))
const read=file=>JSON.parse(fs.readFileSync(file,'utf8'))
const variants=['n2']
const checks=[
  'same engine, server version, single resource and resource kind',
  'matching schema names and types and Solr unique key',
  'matching wire queries for two pages and an empty filter',
  'exact totals, document keys, fields, sort values and ordering on all pages',
  'four distinct document keys and zero rows for the empty filter'
]
function versions(){
  return {n2:digest(cli),driver:digest(__filename)}
}
function setup(data){
  const {id,topology,engine,version}=data
  assert.match(id,/^sdbp-[a-f0-9]{32}$/)
  assert.ok(['elasticsearch','opensearch','solr'].includes(engine))
  assert.match(version,/^\d+\.\d+\.\d+$/)
  const solr=engine==='solr'
  assert.ok(solr?['collection','core'].includes(topology):topology==='node')
  const primary=solr?topology==='collection'?'sku':'id':'_id'
  const resourceName=solr?id:'orders'
  const queryLanguage=solr?'solr':'elasticsearch-dsl'
  const pages=[0,2,0].map((from,i)=>solr?
    {q:'*:*',fq:['status:*',i===2?'status:missing':'status:(paid OR failed)'],sort:primary+' asc',fl:primary+',status',start:from,rows:2}:
    {query:i===2?{term:{status:'missing'}}:{match_all:{}},sort:[{status:'asc'}],from,size:2})
  return {id,engine,version,solr,resourceName,queryLanguage,primary,pages,kind:solr?topology:'index'}
}

function config(){
  const e=process.env
  const data={id:e.SDBP_FIXTURE_ID,engine:e.SDBP_FIXTURE_ENGINE,version:e.SDBP_FIXTURE_VERSION,topology:e.SDBP_FIXTURE_TOPOLOGY}
  const options=setup(data)
  assert.equal(e.SDBP_FIXTURE_MODE,'Production')
  assert.ok(!e.SDBP_FIXTURE_SECRET)
  const run=path.join(root,'.orca/gpui-rc2/runs',data.id)
  assert.equal(e.SDBP_FIXTURE_DIR,run)
  assert.equal(fs.realpathSync.native(run).toLowerCase(),run.toLowerCase())
  return {...options,run}
}
function fields(schema){
  return schema.fields.map(({name,type})=>({name,type})).sort((a,b)=>a.name<b.name?-1:a.name>b.name?1:0)
}
function result(value,request){
  for(const name of ['connectionId','resourceName','requestSeq'])assert.equal(value[name],request[name],name)
  assert.ok(Number.isFinite(value.took)&&value.took>=0)
  return JSON.parse(JSON.stringify({total:value.total,relation:value.totalRelation,
    hits:value.hits.map(({id,fields,sortValues})=>({id,fields,sortValues}))}))
}
async function pages(opts,connectionId,call){
  const output=[]
  for(const [i,query] of opts.pages.entries()){
    const request={connectionId,resourceName:opts.resourceName,requestSeq:910+i,queryLanguage:opts.queryLanguage,query}
    output.push(result(await call(request),request))
  }
  return output
}
async function native(opts,url){
  const child=spawn(cli,[],{windowsHide:true,stdio:['pipe','pipe','ignore']})
  const response=createInterface({input:child.stdout})[Symbol.asyncIterator]()
  async function call(kind,payload,expected=kind){
    child.stdin.write(JSON.stringify({version:1,kind,payload})+'\n')
    let timer
    try{
      const line=await Promise.race([response.next(),new Promise((_,reject)=>{
        timer=setTimeout(()=>reject(Error('No N2 reply to '+kind)),18000)
      })])
      assert.ok(!line.done)
      const msg=JSON.parse(line.value)
      assert.equal(msg.version,1)
      assert.equal(msg.kind,expected,'N2 '+kind+' '+(msg.payload?.code||''))
      return msg.payload
    }finally{clearTimeout(timer)}
  }
  try{
    const connectionId='n2-fixture'
    const info=await call('connect',{connectionId,url,engineType:opts.engine},'connected')
    for(const key of ['documentWrite','queryMutation','importExport','indexManagement'])assert.equal(info.capabilities[key],false)
    const list=await call('resources',{connectionId})
    const schema=await call('schema',{connectionId,resourceName:opts.resourceName})
    return {engine:info.engineType,version:info.version,resources:list.resources,kind:info.resourceKind,
      keys:fields(schema),primary:schema.uniqueKey??null,
      pages:await pages(opts,connectionId,req=>call('query',req,'queryResult'))}
  }finally{
    child.stdin.end()
    if(child.exitCode===null)child.kill()
  }
}

function guardQuery(opts,request,parts,queryIndex) {
  const {solr,resourceName,pages}=opts
  const req=new URL(request.url,'http://127.0.0.1')
  const path=req.pathname
  const search=path===(solr?'/solr/'+resourceName+'/select':'/orders/_search')
  assert.ok(!request.headers.authorization&&!request.headers.cookie&&req.origin==='http://127.0.0.1')
  assert.ok(!req.username&&!req.password&&!req.hash)
  if(search){
    const expected=pages[queryIndex]
    assert.ok(expected)
    if(solr){
      assert.equal(request.method,'GET')
      const pairs=Object.entries({...expected,wt:'json'}).flatMap(([k,v])=>[v].flat().map(entry=>[k,String(entry)]))
      assert.deepEqual([...req.searchParams].sort(),pairs.sort())
      assert.deepEqual(req.searchParams.getAll('fq'),expected.fq)
    }else{
      assert.equal(request.method,'POST')
      assert.ok(isDeepStrictEqual(JSON.parse(Buffer.concat(parts).toString()),expected))
    }
  }else {
    assert.equal(request.method,'GET')
    if(solr){
      const commands={'/solr/admin/collections':'LIST','/solr/admin/cores':'STATUS'}
      if(Object.hasOwn(commands,path))assert.deepEqual(req.searchParams.getAll('action'),[commands[path]])
      else assert.ok(['/solr/admin/info/system','/solr/'+resourceName+'/schema'].includes(path))
      for(const name of req.searchParams.keys())assert.ok(['wt','action','indexInfo'].includes(name))
    }else{
      assert.ok(['/','/_cluster/health','/_cat/indices','/orders/_mapping'].includes(path))
    }
  }
  if(request.method==='GET')assert.equal(parts.length,0)
  return search
}

async function client(opts,variant){
  const calls=[]
  let failure
  const origin=new URL(process.env.SDBP_FIXTURE_URL).origin
  assert.match(origin,/^http:\/\/127\.0\.0\.1:\d{5}$/)
  const relay=http.createServer(async(req,res)=>{
    try{
      let bytes=0
      const parts=[]
      for await(const b of req){
        bytes+=b.length
        assert.ok(bytes<4096)
        parts.push(b)
      }
      const search=guardQuery(opts,req,parts,calls.length)
      const response=await fetch(origin+req.url,{method:req.method,redirect:'error',
        signal:AbortSignal.timeout(18000),headers:{'content-type':'application/json','accept-encoding':'identity'},
        body:parts.length?Buffer.concat(parts):undefined})
      const content=Buffer.from(await response.arrayBuffer())
      if(search){
        assert.equal(response.status,200)
        calls.push({bytes:content.length,sha256:hash(content)})
      }
      res.writeHead(response.status,{'content-type':'application/json',...(response.headers.has('x-elastic-product')?{'x-elastic-product':response.headers.get('x-elastic-product')}:{})})
      res.end(content)
    }catch(error){
      failure ||= Error('Unexpected '+variant+' read or shape at query '+calls.length+' ('+error.stack?.split('\n').find(s=>s.includes('at guardQuery'))+')')
      res.writeHead(400).end()
    }
  })
  relay.listen(0,'127.0.0.1')
  await once(relay,'listening')
  const url='http://127.0.0.1:'+relay.address().port+(opts.solr?'/solr':'')
  try{
    const received=await native(opts,url)
    if(failure)throw failure
    assert.equal(calls.length,opts.pages.length)
    return {received,calls}
  }catch(e){
    if(failure)throw failure
    if(e.stderr){
      const row=e.stderr.split(/\r?\n/).find(s=>s.includes('Comparison failed')||s.startsWith('AssertionError'))
      throw Error(row||('No response from '+variant+' process'))
    }
    throw e
  }finally{
    relay.closeAllConnections()
    relay.close()
  }
}

const orders={'000777':'failed','0022':'paid','000000011':'failed','003':'paid'}
function checkResult(opts,received){
  assert.equal(received.engine,opts.engine)
  assert.equal(received.version,opts.version)
  assert.deepEqual(received.resources,[opts.resourceName])
  assert.equal(received.kind,opts.kind)
  assert.ok(received.keys.some(f=>f.name==='status'&&f.type===(opts.solr?'string':'keyword')))
  assert.equal(received.primary,opts.solr?opts.primary:null)
  assert.deepEqual(received.pages.map(p=>[p.total,p.relation,p.hits.length]),[[4,'eq',2],[4,'eq',2],[0,'eq',0]])
  const rows=received.pages.flatMap(p=>p.hits)
  assert.deepEqual(rows.map(r=>r.id).sort(),Object.keys(orders).sort())
  for(const r of rows){
    assert.equal(r.fields.status,orders[r.id])
    if(opts.solr)assert.equal(r.fields[opts.primary],r.id)
    else assert.deepEqual(r.sortValues,[r.fields.status])
  }
  const values=rows.map(r=>opts.solr?r.id:r.fields.status)
  assert.deepEqual(values,values.slice().sort())
}
function validate(data,meta,builds=versions()){
  const opts=setup(meta)
  assert.deepEqual(data.builds,builds)
  assert.deepEqual(data.checks,checks)
  assert.deepEqual(data.pages,opts.pages)
  assert.deepEqual(Object.keys(data.reads),variants)
  checkResult(opts,data.result)
  for(const v of variants){
    const row=data.reads[v]
    assert.equal(row.digest,hash(JSON.stringify(data.result)))
    assert.equal(row.calls.length,3)
    for(const reply of row.calls){
      assert.ok(Number.isSafeInteger(reply.bytes)&&reply.bytes>0)
      assert.match(reply.sha256,/^[a-f0-9]{64}$/)
    }
  }
}
async function compare(meta){
  const opts=config()
  const {run,...facts}=opts
  assert.deepEqual(setup(meta),facts)
  const data={builds:versions(),pages:opts.pages,checks,reads:{}}
  for(const v of variants){
    const {received,calls}=await client(opts,v)
    checkResult(opts,received)
    if(data.result)assert.deepEqual(received,data.result)
    else data.result=received
    data.reads[v]={calls,digest:hash(JSON.stringify(received))}
    console.log('PASS same-node',v,opts.engine,opts.version,opts.kind)
  }
  validate(data,meta)
  return data
}
module.exports={compare,validate,versions}
