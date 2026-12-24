'use strict'
// Supplement only. Watch the exact event files created by the existing
// benchmark, without changing its poll interval, commands, workload or P95.
// The same Node process supplies the monotonic time base for both readers.
const assert=require('node:assert/strict')
const fs=require('node:fs')
const path=require('node:path')
const {createHash}=require('node:crypto')
const {order}=require('./cross.cjs')
const root=path.resolve(__dirname,'../..')
const sha=bytes=>createHash('sha256').update(bytes).digest('hex')
const scripts=()=>Object.fromEntries(['observe-probe.cjs','observe-probe.ps1','gp.cjs','cross.cjs',
  '../live/benchmark.cjs','../live/run-local-es.ps1'].map(n=>[path.basename(n),sha(fs.readFileSync(path.join(__dirname,n)))]))

function attach(){
  const {SDBP_LIVE_DIR:dir,SDBP_LIVE_ID:id,SDBP_GP_MODE:mode}=process.env
  assert.match(id,/^sdbp-[a-f0-9]{32}$/)
  assert.ok(['cross','crosscheck'].includes(mode))
  assert.equal(process.env.SDBP_LIVE_MODE,'nativeui')
  assert.equal(path.join(root,'.orca/live',id).toLowerCase(),dir.toLowerCase())
  assert.equal(fs.realpathSync.native(dir).toLowerCase(),dir.toLowerCase())
  const pilot=mode==='crosscheck'
  const folders=new Set(order(pilot).flatMap((item,i)=>item.native?['gp-'+(i+1)]:[]))
  const data={id,pilot,scripts:scripts(),readings:{},errors:0}
  const watchers=[]
  // Non-recursive. Ignore the profiles and unrelated files.
  const owner=fs.watch(dir,{persistent:false},(_,name)=>{
    if(!folders.has(name)||Object.hasOwn(data.readings,name))return
    const directory=path.join(dir,name)
    const source=path.join(directory,'events.jsonl')
    const readings=data.readings[name]=[]
    let offset=0
    const watcher=fs.watch(directory,{persistent:false},(_,leaf)=>{
      if(leaf!=='events.jsonl')return
      try{
        const remaining=fs.readFileSync(source).subarray(offset)
        const length=remaining.lastIndexOf(10)+1
        if(!length)return
        for(const line of remaining.subarray(0,length).toString('utf8').split('\n')){
          if(!line)continue
          const {event,at}=JSON.parse(line)
          const ticks=Number(process.hrtime.bigint())/1e6
          if(event==='success'||event==='cancelled')readings.push({event,at,ticks})
        }
        offset+=length
      }catch{
        // No fallback to a poll sample. An incomplete observation fails.
        data.errors++
      }
    })
    watcher.on('error',()=>data.errors++)
    watchers.push(watcher)
  })
  owner.on('error',()=>data.errors++)
  process.on('exit',()=>{
    owner.close()
    for(const w of watchers)w.close()
    fs.writeFileSync(path.join(dir,'observations.json'),JSON.stringify(data)+'\n',{flag:'wx'})
  })
  require('./gp.cjs')
}

function match(readings,sample){
  const found=new Map()
  for(const row of readings){
    assert.ok(row.event==='success'||row.event==='cancelled')
    assert.ok(Number.isFinite(row.at)&&Number.isFinite(row.ticks))
    assert.ok(!found.has(row.at),'Ambiguous event timestamp')
    found.set(row.at,row)
  }
  const {utcMs,qpcMs}=sample.clock
  function delays(event,rows){
    return rows.map(r=>{
      const reading=found.get(r.frameAt)
      assert.ok(reading && reading.event===event,'Missing corresponding probe event')
      found.delete(r.frameAt)
      const read=utcMs+(reading.ticks-qpcMs)
      const closed=event==='cancelled'?r.closed:r.frameAt
      assert.ok(read>=r.frameAt-1 && read>=r.sent && closed>=r.sent,'Observer clock drift')
      const notified=Math.max(read,closed)-r.sent
      const polled=Math.max(r.driver,closed-r.sent)
      assert.ok(Number.isFinite(notified)&&Number.isFinite(polled))
      return {notified,polled,difference:polled-notified,readAfterFrame:read-r.frameAt}
    })
  }
  return {query:delays('success',sample.queries),cancel:delays('cancelled',sample.cancellations)}
}
function verify(run,folder,prefix){
  const {files,stats}=require('./cancel-report.cjs')
  const content=fs.readFileSync(path.join(folder,'observations.json'))
  const observations=JSON.parse(content)
  assert.equal(observations.id,run.id)
  assert.equal(observations.pilot,run.pilot)
  assert.deepEqual(observations.scripts,scripts())
  assert.equal(observations.errors,0)
  const count=run.pilot?1:8
  assert.equal(Object.keys(observations.readings).length,2*count)
  const raw='raw/'+prefix
  files.set(raw+'observations.json',content)
  const metrics=['stock','parallel'].map(key=>{
    const measurements={query:[],cancel:[]}
    for(const [i,item] of run.plan.entries()){
      if(item.variant!==key)continue
      const sample=JSON.parse(files.get(raw+item.name+'.json'))
      const watched=observations.readings['gp-'+(i+1)]
      assert.ok(watched,'Missing probe folder')
      const rows=match(watched,sample)
      for(const op of ['query','cancel'])measurements[op].push(...rows[op])
    }
    function summarize(op){
      const values=measurements[op]
      assert.equal(values.length,30*count)
      const stat=k=>stats(values.map(v=>v[k]))
      const polled=stat('polled')
      const baseline=run.metrics[key]
      assert.deepEqual(polled,op==='query'?baseline.driver:baseline.externalStop)
      return {polled,notified:stat('notified'),readAfterFrame:stat('readAfterFrame'),
        difference:stat('difference'),eventFirst:values.filter(v=>v.difference>0).length}
    }
    return {key,query:summarize('query'),cancel:summarize('cancel')}
  })
  const data={id:run.id,pilot:run.pilot,metrics,readings:raw+'observations.json',
    manifest:raw+'crossover.json',rounds:count,launches:run.plan.length,paired:120*count}
  files.set(raw+'comparison.json',JSON.stringify(data,null,2)+'\n')
  return data
}
module.exports={match,verify}
if(require.main===module){
  if(process.argv.includes('--verify')){
    const data=require('./replacement-performance.cjs').observed(process.argv.includes('--pilot'))
    console.log('PASS',data.id,data.launches,'launches',data.paired,'paired replies')
    for(const {key,query,cancel} of data.metrics)console.log(key,'query event / poll',query.notified.p95,query.polled.p95,'stop event / poll',cancel.notified.p95,cancel.polled.p95)
  }else attach()
}
