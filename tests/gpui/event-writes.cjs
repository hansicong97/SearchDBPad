'use strict'

// Separate control for the cost of writing the test driver's event file.
// The same private upstream-GPUI binary switches between two writer modes.
// Both use the original two-position rotation, query inputs and 4 ms polling.
const fs=require('node:fs')
const path=require('node:path')
const assert=require('node:assert/strict')
const cross=require('./cross.cjs')
const {work,root,digest}=require('./replacement-checks.cjs')
const {files,stats,load,localId}=require('./cancel-report.cjs')
const program=()=>path.join(work,'gpui-write-control.exe')

function order(pilot) {
  return cross.order(pilot).filter(item=>item.round<=4).map(item=>{
    if(!item.native)return item
    const variant=item.variant==='stock'?'fragments':'line'
    return {...item,variant,name:variant+'-side-'+item.round}
  })
}
function versions() {
  const native=digest(program())
  return {...cross.versions(),fragments:native,line:native,writer:digest(__filename),
    launcher:digest(path.join(__dirname,'event-writes.ps1')),
    probe:digest(path.join(root,'native/gpui-preview/src/probe.rs')),
    live:digest(path.join(root,'tests/live/run-local-es.ps1'))}
}
function measure(sample,trace,bytes) {
  const [line,rows]=trace
  assert.equal(line,sample.label==='line')
  const events=bytes.toString('utf8').trimEnd().split('\n')
  assert.equal(events.length,rows.length)
  const index=new Map()
  for(const [i,[at,calls,size,nanos]] of rows.entries()){
    const data=JSON.parse(events[i])
    assert.equal(data.at,at)
    assert.equal(size,Buffer.byteLength(events[i])+1)
    assert.ok(Number.isSafeInteger(nanos)&&nanos>=0)
    assert.ok(Number.isInteger(calls)&&(line?calls===1:calls>1))
    if(data.event==='success'||data.event==='cancelled'){
      assert.ok(!index.has(at))
      index.set(at,{event:data.event,calls,size,write:nanos/1e6})
    }
  }
  function join(items,event) {
    const results=items.map(item=>{
      const at=item.frameAt
      const found=index.get(at)
      assert.ok(found&&found.event===event,'Missing writer sample')
      index.delete(at)
      const end=event==='cancelled'?Math.max(at,item.closed):at
      const driver=event==='cancelled'?Math.max(item.driver,item.closed-item.sent):item.driver
      assert.ok(end>=item.sent&&Number.isFinite(end)&&item.ms>0&&driver>=end-item.sent-1)
      return {...found,frame:at,client:item.ms,visible:end-item.sent,driver,wait:driver-(end-item.sent)}
    })
    assert.equal(results.length,30)
    return results
  }
  return {query:join(sample.queries,'success'),cancel:join(sample.cancellations,'cancelled')}
}

function verify(pilot=false){
  const id=localId(pilot?'EventPilot':'EventWrites',work)
  const base=path.join(root,'.orca/live',id)
  const prefix=pilot?'event-pilot/':'event-writes/'
  function take(file,label=file) {
    const data=fs.readFileSync(path.join(base,file))
    files.set('raw/'+prefix+label,data)
    return JSON.parse(data)
  }
  const manifest=take('crossover.json')
  assert.deepEqual(manifest,{id,versions:versions(),pilot,plan:order(pilot)})
  const rows=[]
  for(const [i,item] of manifest.plan.entries()){
    const {variant,name,native}=item
    if(native){
      const data=load(prefix+name,name,manifest.versions[variant],id)
      assert.equal(data.label,variant)
      assert.equal(data.mode,pilot?'crosscheck':'cross')
      assert.equal(data.launches[0].pass,i+1)
      assert.equal(data.searchCount,70)
      const trace=take('gp-'+(i+1)+'/writer.json',name+'-writer.json')
      const events=fs.readFileSync(path.join(base,'gp-'+(i+1),'events.jsonl'))
      const measures=measure(data,trace,events)
      rows.push({variant,...measures})
    }else{
      const data=take(name+'.json')
      assert.equal(data.label,name)
      assert.equal(data.id,id)
      assert.ok(data.visible&&data.compositing&&!data.tree)
      assert.equal(data.searches,66)
      for(const k of ['query','cancel'])assert.ok(data[k].length===30&&data[k].every(x=>Number.isFinite(x)&&x>0))
      rows.push({variant,query:data.query.map(driver=>({driver})),cancel:data.cancel.map(driver=>({driver}))})
    }
  }
  const metrics={}
  for(const variant of ['fragments','line']){
    const samples=rows.filter(r=>r.variant===variant)
    assert.equal(samples.length,pilot?1:4)
    metrics[variant]={}
    for(const key of ['query','cancel']){
      const all=samples.flatMap(r=>r[key])
      const keys=variant==='line'||variant==='fragments'?['client','visible','driver','calls','size','write','wait']:['driver']
      metrics[variant][key]=Object.fromEntries(keys.map(n=>[n,stats(all.map(row=>row[n]))]))
    }
  }
  const result={id,pilot,metrics,launches:rows.length,manifest:'raw/'+prefix+'crossover.json',
    samples:'raw/'+prefix+'measurements.json'}
  files.set(result.samples,JSON.stringify(rows)+'\n')
  files.set('raw/'+prefix+'comparison.json',JSON.stringify(result,null,2)+'\n')
  return result
}
module.exports={program,order,versions,writeManifest:cross.writeManifest,measure,verify}
if(require.main===module) {
  const {id,metrics,launches}=verify(process.argv.includes('--pilot'))
  console.log('PASS',id,launches,'launches')
  for(const [key,m] of Object.entries(metrics))for(const op of ['query','cancel']){
    console.log(key,op,'P95',Object.entries(m[op]).map(([k,x])=>k+'='+x.p95.toFixed(3)).join(' '))
  }
}
