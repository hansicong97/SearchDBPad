'use strict'
// Direct release EXE -> disposable ES. The observer can read tasks but
// cannot issue an explicit cancellation. Nothing changes in the client.
const assert=require('node:assert/strict')
const fs=require('node:fs')
const path=require('node:path')
const {createHash}=require('node:crypto')
const {once}=require('node:events')
const {execFile,spawn}=require('node:child_process')
const {promisify,isDeepStrictEqual}=require('node:util')
const {createInterface}=require('node:readline')
const {setTimeout:sleep}=require('node:timers/promises')
const root=path.resolve(__dirname,'../..')
const baseDir=path.join(root,'release/gpui-rc2')
const hash=data=>createHash('sha256').update(data).digest('hex')
const digest=file=>hash(fs.readFileSync(file))
const scripts=()=>Object.fromEntries(['search-task.cjs','search-task.ps1','package-window.ps1',
  'editor-window.ps1','../live/run-local-es.ps1'].map(file=>[path.basename(file),digest(path.join(__dirname,file))]))
const documents=24000
const sequence=['complete','stop','stop','complete','stop','complete']
const one=['paid',...Array(5).fill('none')]
const empty=Array(6).fill('none')
const action='indices:data/read/search'
const pattern=/^sdbp-[0-9a-f]{32}$/
const variants=['stock','parallel']
function target(variant,id){
  assert.ok(variants.includes(variant))
  assert.match(id,pattern)
  const distribution=path.join(baseDir,variant==='stock'?'':'parallel')
  const executable=path.join(distribution,'searchdbpad-gpui.exe')
  const sha256=digest(executable)
  assert.equal(fs.readFileSync(path.join(distribution,'SHA256SUMS.txt'),'utf8').split(/\r?\n/)[0],sha256+'  searchdbpad-gpui.exe')
  return {executable,sha256,dir:path.join(root,'.orca/live',id),output:'search-task/'+variant}
}

async function live(){
  const {SDBP_LIVE_URL:base,SDBP_LIVE_ID:id,SDBP_LIVE_DIR:dir,SDBP_SEARCH_TASK:variant}=process.env
  const program=target(variant,id)
  assert.match(base,/^http:\/\/127\.0\.0\.1:\d{5}$/)
  assert.ok(Number(new URL(base).port)>=11000&&Number(new URL(base).port)<=62000)
  assert.equal(process.env.SDBP_LIVE_MODE,'nativeui')
  assert.equal(dir.toLowerCase(),program.dir.toLowerCase())
  assert.equal(fs.realpathSync.native(dir).toLowerCase(),program.dir.toLowerCase())
  const data={id,variant,sha256:program.sha256,scripts:scripts(),version:'8.6.1',documents,trials:[],screens:[]}
  async function get(uri,request,expected=200){
    const response=await fetch(base+uri,{...request,redirect:'error',signal:AbortSignal.timeout(16000)})
    assert.equal(response.status,expected,uri)
    return response.json()
  }
  const identity=await get('/')
  assert.equal(identity.cluster_name,id)
  assert.equal(identity.version.number,data.version)
  assert.deepEqual(await get('/_cat/indices?format=json&h=index'),[])
  // Deterministic, bounded per-document computation on one local shard makes
  // the ordinary term request visible long enough to attach an observer.
  // No system scripts, cluster settings, blocking calls or query replay.
  const mapping={
    settings:{number_of_shards:1,number_of_replicas:0,'index.queries.cache.enabled':false},
    mappings:{dynamic:false,properties:{serial:{type:'long'}},runtime:{
      status:{type:'keyword',script:{source:"long n=doc['serial'].value; double v=n; for (int i=0;i<800;i++){v=Math.sin(v+i);} emit((n==0 && v<=1.0)?'paid':'failed');"}}
    }}
  }
  const created=await get('/orders',{method:'PUT',headers:{'content-type':'application/json'},body:JSON.stringify(mapping)})
  assert.equal(created.acknowledged,true)
  for(let start=0;start<documents;start+=1000){
    const lines=[]
    for(let i=start;i<start+1000;i++){
      lines.push(JSON.stringify({create:{_id:'ORD-'+(40001+i)}}),JSON.stringify({status:i?'failed':'paid',serial:i}))
    }
    const added=await get('/orders/_bulk',{method:'POST',headers:{'content-type':'application/x-ndjson'},body:lines.join('\n')+'\n'})
    assert.ok(!added.errors && added.items.length===1000)
  }
  await get('/orders/_refresh',{method:'POST'})
  assert.equal((await get('/orders/_count')).count,documents)
  assert.deepEqual(await get('/_cat/indices?format=json&h=index'),[{index:'orders'}])
  console.log('PASS direct ES 8.6.1 identity, one disposable test index and synthetic rows')
  const list=async()=>{
    const result=await get('/_tasks?detailed=true&group_by=none&actions=indices:data/read/search*')
    assert.ok(!result.node_failures?.length&&!result.task_failures?.length)
    assert.ok(Array.isArray(result.tasks))
    return result.tasks
  }
  async function observe(){
    const end=Date.now()+5000
    do{
      const visible=await list()
      const parents=visible.filter(t=>t.action===action)
      if(parents.length){
        assert.equal(parents.length,1)
        const task=parents[0]
        assert.match(task.node,/^[\w-]{10,64}$/)
        assert.ok(Number.isSafeInteger(task.id)&&task.id>=0&&task.cancellable===true&&task.cancelled===false)
        assert.ok(!task.parent_task_id && task.description.includes('indices[orders]') && task.description.includes('paid'))
        return task
      }
      await sleep(8)
    }while(Date.now()<end)
    throw Error('No running search task observed')
  }
  let app,driver,stream
  async function read(step){
    const response=await Promise.race([stream.next(),sleep(16000,null,{ref:false})])
    assert.ok(response?.value,'No window reply for '+step)
    const result=JSON.parse(response.value)
    assert.equal(result.step,step)
    return result
  }
  async function send(step){
    driver.stdin.write(step+'\n')
    return read(step)
  }
  try{
    const profile=path.join(dir,'search-task-profile')
    fs.mkdirSync(profile)
    const env={...process.env,APPDATA:profile,LOCALAPPDATA:profile,USERPROFILE:profile}
    for(const name of Object.keys(env))if(/^SDBP_/i.test(name))delete env[name]
    app=spawn(program.executable,[],{env,cwd:profile,stdio:'ignore'})
    await once(app,'spawn')
    const done=once(app,'exit')
    const pwsh=['-NoProfile','-NonInteractive','-File']
    const args=['-AppPid',String(app.pid),'-Executable',program.executable,'-OutputDir',dir]
    const {stdout}=await promisify(execFile)('pwsh.exe',[...pwsh,path.join(__dirname,'package-window.ps1'),...args,
      '-Endpoint',base,'-Step','Connect'],{windowsHide:true,timeout:30000})
    assert.equal(JSON.parse(stdout).step,'Connect')
    await sleep(750)
    driver=spawn('pwsh.exe',[...pwsh,path.join(__dirname,'editor-window.ps1'),...args],{windowsHide:true,stdio:['pipe','pipe','inherit']})
    await once(driver,'spawn')
    const driverDone=once(driver,'exit')
    stream=createInterface({input:driver.stdout})[Symbol.asyncIterator]()
    const win=await read('Select')
    await sleep(480)
    await send('Paid')
    for(const kind of sequence){
      // Return the pointer to the active tab to sample the non-hovered button.
      await send('FirstTab')
      assert.deepEqual(await list(),[])
      const [,task]=await Promise.all([send('Run'),observe()])
      const ident=task.node+':'+task.id
      const url='/_tasks/'+ident
      const initial=await get(url)
      assert.equal(initial.completed,false)
      assert.equal(initial.task.id,task.id)
      assert.equal(initial.task.node,task.node)
      assert.equal(initial.task.cancelled,false)
      const stop=kind==='stop'
      // Register before sending Escape. wait_for_completion captures the task
      // info at termination, even though a later lookup returns HTTP 404.
      const [terminal]=await Promise.all([get(url+'?wait_for_completion=true&timeout=10s'),
        stop?sleep(45).then(()=>send('Stop')):Promise.resolve()])
      assert.equal(terminal.task.id,task.id)
      assert.equal(terminal.task.node,task.node)
      assert.equal(terminal.task.action,action)
      const next=await get(url,undefined,404)
      assert.equal(next.status,404)
      const end=Date.now()+4000
      let remaining
      do{
        remaining=await list()
        if(!remaining.length)break
        await sleep(20)
      }while(Date.now()<end)
      const observation={kind,task:task.id,initialCancelled:initial.task.cancelled,completed:terminal.completed,
        cancelled:terminal.task.cancelled,runningNs:terminal.task.running_time_in_nanos,lookup:next.status,remaining:remaining.length}
      console.log('Observed',JSON.stringify(observation))
      assert.ok(terminal.completed&&terminal.task.cancelled===stop&&!remaining.length)
      await sleep(340)
      const expected=stop?empty:one
      const limit=Date.now()+4500
      while(!isDeepStrictEqual((await send('sample')).rows,expected)&&Date.now()<limit)await sleep(120)
      const name=stop?'stopped':'one-order'
      const take=!data.screens.some(s=>s.name===name)
      const reply=await send(take?name:'sample')
      assert.deepEqual(reply.rows,expected)
      if(take)data.screens.push({name,sha256:digest(path.join(dir,name+'.png')),width:win.width,height:win.height})
      data.trials.push({...observation,markers:reply.rows})
    }
    await send('AskExit')
    await sleep(470)
    await send('Exit')
    const closed=await Promise.race([Promise.all([done,driverDone]),sleep(8000,null,{ref:false})])
    assert.ok(closed&&closed.every(([code])=>code===0),'Expected normal exits')
    assert.equal(digest(program.executable),data.sha256)
    assert.equal((await get('/')).cluster_name,id)
    data.exitCode=closed[0][0]
    data.ok=true
    fs.writeFileSync(path.join(dir,'search-task.json'),JSON.stringify(data,null,2)+'\n',{flag:'wx'})
  }finally{
    for(const child of [driver,app])if(child&&child.exitCode===null)child.kill()
  }
}

function verify(variant,publishId){
  assert.ok(variants.includes(variant))
  const ev=path.join(baseDir,'evidence')
  const folder='search-task/'+variant
  const file=folder+'/search-task.json'
  const from=publishId?target(variant,publishId).dir:path.join(ev,folder)
  const bytes=fs.readFileSync(path.join(from,'search-task.json'))
  const data=JSON.parse(bytes)
  assert.ok(data.ok&&data.version==='8.6.1'&&data.variant===variant&&data.documents===documents&&data.exitCode===0)
  assert.equal(data.sha256,target(variant,data.id).sha256)
  assert.deepEqual(data.scripts,scripts())
  if(publishId)assert.equal(data.id,publishId)
  assert.deepEqual(data.trials.map(r=>r.kind),sequence)
  assert.equal(new Set(data.trials.map(r=>r.task)).size,sequence.length)
  for(const row of data.trials){
    assert.ok(Number.isSafeInteger(row.task)&&row.task>=0&&Number.isSafeInteger(row.runningNs)&&row.runningNs>0)
    assert.ok(row.completed===true&&row.initialCancelled===false&&row.cancelled===(row.kind==='stop'))
    assert.ok(row.lookup===404&&row.remaining===0)
    assert.deepEqual(row.markers,row.cancelled?empty:one)
  }
  assert.deepEqual(data.screens.map(s=>s.name),['one-order','stopped'])
  const screenshots=data.screens.map(screen=>{
    const png=fs.readFileSync(path.join(from,screen.name+'.png'))
    assert.equal(hash(png),screen.sha256)
    assert.equal(png.subarray(0,8).toString('hex'),'89504e470d0a1a0a')
    assert.equal(png.readUInt32BE(16),screen.width)
    assert.equal(png.readUInt32BE(20),screen.height)
    return folder+'/'+screen.name+'.png'
  })
  if(publishId){
    fs.mkdirSync(path.join(ev,folder),{recursive:true})
    for(const png of screenshots)fs.copyFileSync(path.join(from,path.basename(png)),path.join(ev,png))
    fs.writeFileSync(path.join(ev,file),bytes)
  }
  return {variant,id:data.id,file,sha256:hash(bytes),screenshots,stopped:data.trials.filter(t=>t.cancelled).length,
    completed:data.trials.filter(t=>!t.cancelled).length,documents,version:data.version}
}
module.exports={verify}
if(require.main===module){
  if(process.argv[2]==='--publish'){
    const out=verify(process.argv[4],process.argv[3])
    assert.deepEqual(verify(out.variant),out)
    console.log('PASS server-side search task check',out.variant,out.id)
  }else if(process.argv[2]==='--verify'){
    for(const v of variants)console.log('PASS server-side search task check',v,verify(v).id)
  }else live().catch(e=>{console.error(e);process.exitCode=1})
}
