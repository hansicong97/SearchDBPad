'use strict'

// A fresh release profile, limited Windows messages, one selected target.
// No real credentials, global keys, clipboard, test feature or text recording.
// Checks exact upstream rows plus the row markers actually visible in the EXE.
const assert=require('node:assert/strict')
const fs=require('node:fs')
const path=require('node:path')
const http=require('node:http')
const {once}=require('node:events')
const {execFile,spawn}=require('node:child_process')
const {promisify,isDeepStrictEqual}=require('node:util')
const {createInterface}=require('node:readline')
const {setTimeout:sleep}=require('node:timers/promises')
const {seedOrders}=require('../live/phase-two-ui.cjs')
const {root,ev,digest,json}=require('./replacement-checks.cjs')
const {checkScreens}=require('./verify-matrix.cjs')
const labels=[
  'verified fresh ES 8.6.1 identity and created synthetic orders',
  'only the verified, uninstrumented package opened a new profile',
  'invalid JSON produced no search request',
  'Unicode window messages in the editor submitted exactly the Beijing filter',
  'live ES returned the expected five ids in order and five corresponding row markers appeared',
  'separate tab held a completed upstream response and Escape closed the client request',
  'retry sent the same second query once and rendered only the paid order',
  'tab switches restored independent results without another query',
  'cancelled guarded exit and kept the selected tab and results',
  'confirmed fixture exit, normal process termination and package hash preserved'
]
const filter={query:{term:{'user.profile.delivery.region':'北京'}},sort:[{created_at:'desc'}]}
const paid={query:{term:{status:'paid'}}}
const beijing=['ORD-20716','ORD-20713','ORD-20710','ORD-20707','ORD-20704']
const entries={
  empty:Array(6).fill('none'),
  beijing:['failed','failed','failed','failed','paid','none'],
  paid:['paid','none','none','none','none','none']
}
const shots={'invalid-query':'empty','five-orders':'beijing',waiting:'empty',stopped:'empty',
  'one-order':'paid',restored:'beijing','exit-guard':'empty',back:'beijing'}
const scripts=()=>Object.fromEntries(['release-editor.cjs','release-editor.ps1','editor-window.ps1','package-window.ps1',
  '../live/run-local-es.ps1','../live/phase-two-ui.cjs'].map(file=>[path.basename(file),digest(path.join(__dirname,file))]))
function paths(variant,id){
  assert.ok(['stock','parallel'].includes(variant))
  assert.match(id,/^sdbp-[a-f0-9]{32}$/)
  const release=path.join(ev,'..',variant==='stock'?'':'parallel')
  const executable=path.join(release,'searchdbpad-gpui.exe')
  const sha256=digest(executable)
  const exe=fs.readFileSync(executable)
  for(const key of ['SDBP_GP_DIR','SDBP_GP_TEST_AUTH','SDBP_TEST_LAYOUT_DPI'])assert.ok(!exe.includes(key))
  assert.equal(fs.readFileSync(path.join(release,'SHA256SUMS.txt'),'utf8').split(/\r?\n/)[0],sha256+'  searchdbpad-gpui.exe')
  return {dir:path.join(root,'.orca/live',id),folder:'editor/'+variant,executable,sha256}
}

const types=['version','catalog','mapping','beijing','hold','paid']
function verify(variant,publishId){
  assert.ok(['stock','parallel'].includes(variant))
  const folder='editor/'+variant
  const reportName=folder+'/release-editor.json'
  const primary=path.join(ev,reportName)
  const data=json(publishId?path.join(paths(variant,publishId).dir,'release-editor.json'):primary)
  const {id}=data
  const {dir,sha256}=paths(variant,id)
  assert.ok(data.ok && data.exitCode===0 && data.sha256===sha256 && data.variant===variant)
  assert.deepEqual(data.scripts,scripts())
  assert.deepEqual(data.checks,labels)
  assert.deepEqual(data.requests,types)
  assert.deepEqual(data.results,[beijing,[beijing[4]],[beijing[4]]])
  assert.equal(data.cancelled,1)
  assert.equal(data.guarded,true)
  assert.equal(data.version,'8.6.1')
  assert.deepEqual(data.screens.map(s=>s.name),Object.keys(shots))
  const source=path.join(dir,'release-editor.json')
  if(publishId){
    assert.equal(id,publishId)
    fs.mkdirSync(path.join(ev,folder),{recursive:true})
  }else assert.equal(digest(primary),digest(source))
  for(const pic of data.screens) {
    assert.deepEqual(pic.rows,entries[shots[pic.name]])
    const input=path.join(dir,pic.name+'.png')
    assert.equal(digest(input),pic.sha256)
    if(publishId)fs.copyFileSync(input,path.join(ev,folder,pic.name+'.png'))
  }
  const names=checkScreens(folder,data.screens)
  if(publishId)fs.copyFileSync(source,primary)
  return {reportName,id,variant,sha256,checks:data.checks.length,screenshots:[...names].map(n=>folder+'/'+n+'.png')}
}
module.exports={verify}

async function run(){
  const {SDBP_LIVE_URL:base,SDBP_LIVE_ID:id,SDBP_LIVE_DIR:dir,SDBP_RELEASE_TEST:variant}=process.env
  const target=paths(variant,id)
  assert.match(base,/^http:\/\/127\.0\.0\.1:\d{5}$/)
  assert.ok(Number(new URL(base).port)>=11000&&Number(new URL(base).port)<=62000)
  assert.equal(process.env.SDBP_LIVE_MODE,'nativeui')
  assert.equal(dir.toLowerCase(),target.dir.toLowerCase())
  assert.equal(fs.realpathSync.native(dir).toLowerCase(),target.dir.toLowerCase())
  const data={id,variant,sha256:target.sha256,scripts:scripts(),version:'8.6.1',checks:[],requests:[],screens:[],results:[],cancelled:0}
  const done=()=>{const step=labels[data.checks.length];assert.ok(step);data.checks.push(step);console.log('PASS',step)}
  const get=async(uri,options={})=>{
    const response=await fetch(base+uri,{...options,redirect:'error',signal:AbortSignal.timeout(10000)})
    assert.equal(response.status,200)
    const output=await response.text()
    return {output,body:JSON.parse(output)}
  }
  const identity=await get('/')
  assert.equal(identity.body.cluster_name,id)
  assert.equal(identity.body.version.number,data.version)
  await seedOrders(base,id,data.version)
  done()

  let failed,held=false
  const routes=['GET /','GET /_cat/indices?format=json&h=index','GET /orders/_mapping','POST /orders/_search']
  const server=http.createServer(async(req,res)=>{
    try{
      assert.ok(!req.headers.authorization&&!req.headers.cookie)
      const seq=data.requests.length
      const test=types[seq]
      assert.ok(test&&req.method+' '+req.url===routes[Math.min(seq,3)],'Unexpected request route')
      const chunks=[]
      let size=0
      for await(const chunk of req){
        size+=chunk.length
        assert.ok(size<2048)
        chunks.push(chunk)
      }
      let request
      if(seq<3)assert.equal(size,0)
      else{
        const parsed=JSON.parse(Buffer.concat(chunks).toString())
        assert.ok(isDeepStrictEqual(parsed,test==='beijing'?filter:paid),'Query differs from fixed sample')
        request={method:'POST',body:JSON.stringify(parsed),headers:{'content-type':'application/json'}}
      }
      const {output,body}=await get(req.url,request)
      if(seq===0)assert.equal(body.cluster_name,id)
      if(seq===1)assert.deepEqual(body.map(o=>o.index),['orders'])
      if(seq===2)assert.ok(body.orders.mappings.properties.status)
      if(seq>=3){
        const ids=test==='beijing'?beijing:[beijing[4]]
        assert.deepEqual(body.hits.total,{value:ids.length,relation:'eq'})
        assert.deepEqual(body.hits.hits.map(x=>x._id),ids)
        assert.ok(body.hits.hits.every((v,i)=>v._source.status===entries[test==='beijing'?'beijing':'paid'][i]))
        data.results.push(ids)
      }
      assert.equal(data.requests.length,seq)
      data.requests.push(test)
      if(test==='hold'){
        assert.ok(!res.destroyed)
        held=true
        res.once('close',()=>{if(!res.writableEnded&&held){data.cancelled++;held=false}})
        return
      }
      res.writeHead(200,{'Content-Type':'application/json','x-elastic-product':'Elasticsearch'})
      res.end(output)
    }catch{
      failed=new Error('Disallowed request or fixture response mismatch at position '+data.requests.length)
      res.writeHead(403).end()
    }
  })

  let app,driver,stream
  const wait=async(condition,label,limit=10000)=>{
    const end=Date.now()+limit
    for(;;){
      if(failed)throw failed
      if(condition())return
      assert.equal(app?.exitCode,null,'Package closed early')
      if(Date.now()>end)throw Error('No '+label)
      await sleep(30)
    }
  }
  const read=async(step)=>{
    const response=await Promise.race([stream.next(),sleep(15000,null,{ref:false})])
    assert.ok(response?.value,'Window did not acknowledge '+step)
    const info=JSON.parse(response.value)
    assert.equal(info.step,step)
    return info
  }
  const action=async step=>{
    if(failed)throw failed
    driver.stdin.write(step+'\n')
    return read(step)
  }
  try{
    server.listen(0,'127.0.0.1')
    await once(server,'listening')
    const endpoint='http://127.0.0.1:'+server.address().port
    const profile=path.join(dir,'release-editor-profile')
    fs.mkdirSync(profile)
    const env={...process.env,LOCALAPPDATA:profile,USERPROFILE:profile,APPDATA:profile}
    for(const name of Object.keys(env))if(/^SDBP_/i.test(name))delete env[name]
    app=spawn(target.executable,[],{env,cwd:profile,stdio:'ignore'})
    await once(app,'spawn')
    const exited=once(app,'exit')
    const pwsh=['-NoProfile','-NonInteractive','-File']
    const args=['-AppPid',String(app.pid),'-Executable',target.executable,'-OutputDir',dir]
    const {stdout}=await promisify(execFile)('pwsh.exe',[...pwsh,path.join(__dirname,'package-window.ps1'),...args,
      '-Endpoint',endpoint,'-Step','Connect'],{windowsHide:true,timeout:30000})
    assert.equal(JSON.parse(stdout).step,'Connect')
    await wait(()=>data.requests.length===2,'connection')
    await sleep(380)
    driver=spawn('pwsh.exe',[...pwsh,path.join(__dirname,'editor-window.ps1'),...args],{windowsHide:true,stdio:['pipe','pipe','inherit']})
    await once(driver,'spawn')
    const driverDone=once(driver,'exit')
    stream=createInterface({input:driver.stdout})[Symbol.asyncIterator]()
    const win=await read('Select')
    await wait(()=>data.requests.length===3,'schema')
    await sleep(250)
    done()
    async function capture(name){
      const picture=await action(name)
      const file=path.join(dir,name+'.png')
      const rows=entries[shots[name]]
      assert.deepEqual(picture.rows,rows,name+' row sequence')
      if(name==='exit-guard'){
        data.guarded=picture.guarded
        assert.ok(data.guarded)
      }
      data.screens.push({name,rows:picture.rows,width:win.width,height:win.height,sha256:digest(file),scale:win.scale})
    }
    async function expect(name){
      const end=Date.now()+6000
      while(!isDeepStrictEqual((await action('sample')).rows,entries[shots[name]])&&Date.now()<end)await sleep(100)
      await capture(name)
    }
    await action('Invalid')
    await action('Run')
    await sleep(500)
    await capture('invalid-query')
    assert.equal(data.requests.length,3)
    done()
    await action('Beijing')
    await action('Run')
    await wait(()=>data.requests.length===4,'first query')
    done()
    await expect('five-orders')
    done()
    await action('NewTab')
    await action('Paid')
    await action('Run')
    await wait(()=>held,'held response')
    await sleep(450)
    await capture('waiting')
    await action('Stop')
    await wait(()=>data.cancelled===1,'client disconnect')
    await sleep(350)
    await capture('stopped')
    done()
    await action('Run')
    await wait(()=>data.requests.length===6,'second query retry')
    await expect('one-order')
    done()
    await action('FirstTab')
    await expect('restored')
    await action('SecondTab')
    assert.deepEqual((await action('sample')).rows,entries.paid)
    await action('FirstTab')
    assert.deepEqual((await action('sample')).rows,entries.beijing)
    done()
    await action('AskExit')
    await sleep(450)
    await capture('exit-guard')
    await action('KeepEditing')
    await expect('back')
    done()
    await action('AskExit')
    await sleep(450)
    await action('Exit')
    const closed=await Promise.race([Promise.all([exited,driverDone]),sleep(7500,null,{ref:false})])
    assert.ok(closed&&closed.every(([code])=>code===0),'Expected normal exits')
    data.exitCode=closed[0][0]
    if(failed)throw failed
    assert.equal(digest(target.executable),data.sha256)
    assert.deepEqual(data.requests,types)
    done()
    data.ok=true
    fs.writeFileSync(path.join(dir,'release-editor.json'),JSON.stringify(data,null,2)+'\n',{flag:'wx'})
  }finally{
    if(driver&&driver.exitCode===null)driver.kill()
    if(app&&app.exitCode===null)app.kill()
    server.closeAllConnections()
    server.close()
  }
}
if(require.main===module){
  if(process.argv[2]==='--publish'){
    const result=verify(process.argv[4],process.argv[3])
    assert.deepEqual(verify(result.variant),result)
    console.log('PASS release editor',result.variant,result.id,result.checks,result.screenshots.length)
  }else if(process.argv[2]==='--verify'){
    for(const variant of ['stock','parallel'])console.log('PASS release editor',variant,verify(variant).id)
  }else run().catch(error=>{console.error(error);process.exitCode=1})
}
