'use strict'

const assert = require('node:assert/strict')
const fs = require('node:fs')
const path = require('node:path')
const { files, probe, load, summarize, cancellations, screenshots, localId, packageChecks, stats } = require('./cancel-report.cjs')
const { checkTabs, checkConnections, desktopPhases } = require('./tabs-report.cjs')
const { work, root, ev, json, digest, read } = require('./replacement-checks.cjs')
const cross = require('./cross.cjs')
const dist = path.dirname(ev)
const prior = name => json(path.join(root, 'release', name, 'evidence/summary.json'))
const readLog = file => read(path.join(work, 'log', file + '.log'))

function variant(name, prefix, folder) {
  const sha256 = probe(path.join('gpui-rc2', folder))
  const input = packageChecks(prefix, name, sha256, {cache:work, dist, smoke:work, tabs:true, connections:true})
  const run = tag => load(name + '-' + tag.toLowerCase(), tag.toLowerCase().replace(/\d+$/, ''),
    sha256, localId(prefix + tag, work))
  const ui = run('Desktop')
  const desktop = screenshots(ui, 'desktop/' + name)
  checkTabs(desktop)
  checkConnections(desktop)
  const timing = run('Benchmark')
  const runs = (prefix ? ['Stress', 'Stress2', 'Stress3'] : ['Stress']).map(run)
  const first = ui.launches[0]
  for (const data of [ui, timing, input, ...runs]) {
    for (const launch of data.launches) {
      assert.equal(launch.frame.gpu.device, first.frame.gpu.device)
      assert.equal(launch.frame.scale, first.frame.scale)
    }
  }
  return {
    sha256, first, desktopPhases: desktopPhases({first}), desktop, benchmark: summarize(timing),
    inputCheck: { id:input.id, raw:'raw/' + name + '-inputcheck.json', ...input.input },
    runs:runs.map(summarize), pooled:cancellations(runs)
  }
}

function packed(raw) {
  const t = raw.benchmark
  return { firstMs:raw.first?.editorMs, editorMs:t.launch.editorMs.median, readyMs:t.launch.readyMs.median,
    workingSetMiB:t.memoryMiB.workingSet, query:t.query, cancel:t.total, stress:raw.pooled.total }
}
function desktop() {
  const stock = variant('stock', '', '')
  const parallel = variant('parallel', 'Alt', 'parallel')
  assert.notEqual(stock.sha256, parallel.sha256)
  assert.equal(stock.first.frame.gpu.device, parallel.first.frame.gpu.device)
  assert.equal(stock.first.frame.scale, parallel.first.frame.scale)
  const ids = [stock, parallel].flatMap(v => [v.desktop, v.inputCheck, v.benchmark, ...v.runs].map(r => r.id))
  assert.equal(new Set(ids).size, ids.length)
  const preview = prior('gpui-connections').variants
  const reference = prior('gpui-cancel')
  const six = packed(reference)
  assert.equal(six.editorMs.toFixed(2), '767.70')
  assert.equal(six.stress.n, 270)
  six.firstMs = json(path.join(root, 'release/gpui-cancel/evidence', reference.desktop.raw)).launches[0].editorMs
  // Preserve the failed and partial physical trials along with the observed
  // query result. Do not count an older build's IME as RC acceptance.
  const previous = prior('gpui-tabs').manualIme
  assert.deepEqual(previous.map(d=>d.status),['incomplete','failed','incomplete'])
  for(const trial of previous){
    assert.match(trial.id,/^sdbp-[a-f0-9]{32}$/)
    assert.deepEqual(trial,json(path.join(root,'release/gpui-tabs/evidence/raw',trial.id+'.json')))
  }
  const ime = previous.find(i => i.fiveExpectedHits && i.returnedToEmpty && i.secondCommit)
  assert.ok(ime && ime.searches === 1 && !ime.firstMarked && !ime.secondMarked)
  files.set('checks/input-preview7.json',JSON.stringify(previous,null,2)+'\n')
  return { variants:{stock,parallel}, preview7Ime:ime, earlier:{
    parallel6:six, stock8:packed(preview.stock), parallel8:packed(preview.parallel) },
    metrics:{stock:packed(stock),parallel:packed(parallel)} }
}

function paired(variants) {
  const id = localId('Paired',work)
  const old = prior('gpui-connections').variants
  const builds = {stock8:old.stock,stockRc:variants.stock,parallel8:old.parallel,parallelRc:variants.parallel}
  const order = require('./paired.cjs').map(label => label.replace(/[78]$/, v => v === '7' ? '8' : 'Rc'))
  const rows = order.map((label,i) => {
    const name = 'paired-' + (i + 1)
    const run = load(name, name, builds[label].sha256, id)
    assert.equal(run.mode, 'paired')
    assert.equal(run.label,label)
    assert.equal(run.searchCount,70)
    assert.equal(run.launches[0].pass,i + 1)
    assert.equal(run.launches[0].frame.gpu.device,variants.stock.first.frame.gpu.device)
    assert.equal(run.launches[0].frame.scale,variants.stock.first.frame.scale)
    return run
  })
  const metrics = Object.keys(builds).map(label => {
    const samples = rows.filter(r => r.label === label)
    assert.equal(samples.length,4)
    assert.equal(new Set(samples.map(r => r.launches[0].pass % 4)).size,4)
    return { label, raw:samples.map(r => r.raw), editor:stats(samples.map(r => r.launches[0].editorMs)),
      query:stats(samples.flatMap(r => r.query)),cancel:cancellations(samples).total,
      passes:samples.map(r => ({ pass:r.launches[0].pass,queryP95:stats(r.query).p95,cancelP95:stats(r.cancel).p95 })) }
  })
  return { id,order,metrics }
}

// Keep the earlier offscreen --disable-gpu baseline separate from the
// visible crossover, which uses the same Windows tree sampler on both sides.
const intervals = ['queryVisible','stopDelivery','stopVisible','stopAck','queryAck']
function probeIntervals(data) {
  const q = data.queries, c = data.cancellations
  assert.equal(q.length,30)
  assert.equal(c.length,30)
  assert.deepEqual(q.map(x=>x.driver),data.queryDriver)
  assert.deepEqual(c.map(x=>x.driver),data.cancelDriver)
  assert.deepEqual(q.map(x=>x.ms),data.query)
  assert.deepEqual(c.map(x=>x.ms),data.cancel)
  const queryVisible=q.map(x=>x.frameAt-x.sent)
  const stopVisible=c.map(x=>Math.max(x.frameAt,x.closed)-x.sent)
  const parts={
    queryVisible,stopVisible,
    stopDelivery:c.map(x=>x.frameAt-x.ui-x.sent),
    stopAck:c.map((x,i)=>x.driver-stopVisible[i]),
    queryAck:q.map((x,i)=>x.driver-queryVisible[i])
  }
  for(const key of intervals) {
    // Clocks are calibrated separately at process launch. Do not silently
    // clamp negative samples or fold drift into the measured frame duration.
    assert.ok(parts[key].every(n=>Number.isFinite(n)&&n>=-1),'Check probe clock for '+key)
  }
  return parts
}

function crossover(pilot = false, trial = 1, observer = false) {
  assert.ok([1,2,3].includes(trial))
  const prefix=observer?(pilot?'observer-pilot/':'observer/'):'cross-'+trial+'/'
  const tag = observer ? (pilot?'ObservePilot':'Observe') : (pilot?'CrossCheck':trial===1?'Cross':'Cross'+trial)
  const id = localId(tag,work)
  const base = path.join(root,'.orca/live',id)
  const source = path.join(base,'crossover.json')
  const record = json(source)
  files.set('raw/'+prefix+'crossover.json',fs.readFileSync(source))
  assert.equal(record.id,id)
  assert.equal(record.pilot,pilot)
  assert.deepEqual(record.versions,cross.versions())
  assert.deepEqual(record.plan,cross.order(pilot))
  const measurements = []
  for (const [idx,item] of record.plan.entries()) {
    const {variant,round,idle,native,name} = item
    let data
    if (native) {
      data = load(prefix+name,name,record.versions[variant],id)
      assert.equal(data.mode,pilot ? 'crosscheck':'cross')
      assert.equal(data.label,variant)
      assert.equal(data.round,round)
      assert.equal(data.searchCount,70)
      assert.equal(data.measureIdle,idle)
      assert.equal(data.launches[0].pass,idx+1)
    }
    const {width,height,scale} = native ? data.launches[0].frame : data.renderer
    assert.ok(Math.abs(width-1366)<=2 && Math.abs(height-768)<=2 && scale>0,'Window size drift')
    const tree = native ? data.memory : data.tree
    assert.equal(Boolean(tree),idle)
    if (idle) {
      assert.ok(data.idleMs >= 60000 && tree.processes.length > 0 && tree.totals.workingSetBytes > 0)
      assert.equal(tree.totals.workingSetBytes,tree.processes.reduce((sum,p)=>sum+p.workingSetBytes,0))
    }
    measurements.push({ ...item, trial, position:idx%2,
      editorMs:native?data.launches[0].editorMs:data.launch,
      readyMs:native?data.launches[0].readyMs:data.launch,
      viewport:{width,height,scale},content:native?[width,height]:data.viewport,
      renderer:native?data.launches[0].frame.gpu.device:data.compositing,
      query:data.query, cancel:data.cancel, http:data.cancelHttp, driver:native?data.queryDriver:data.query,
      externalStop:native?data.cancellations.map(c=>Math.max(c.driver,c.closed-c.sent)):data.cancel,
      intervals:native?probeIntervals(data):undefined,
      privateMiB:idle?tree.totals.privateBytes/1048576:null,
      processCount:tree?.processes.length,workingSetMiB:idle?tree.totals.workingSetBytes/1048576:null })
  }
  return {...record, measurements, ...summaryOf(measurements,pilot,1)}
}

function summaryOf(measurements,pilot,trials) {
  assert.equal(new Set(measurements.map(m=>m.viewport.scale)).size,1,'Display scale drift')
  const samples = Object.groupBy(measurements,m=>m.variant)
  const metrics = Object.fromEntries(Object.entries(samples).map(([key,rows])=>{
    const positions = Object.groupBy(rows,r=>r.position)
    assert.equal(rows.length,pilot?1:8*trials)
    if(!pilot) assert.deepEqual(Object.values(positions).map(r=>r.length),Array(2).fill(4*trials))
    for(const r of rows) {
      assert.equal(r.renderer,rows[0].renderer)
      assert.deepEqual(r.viewport,rows[0].viewport)
      assert.deepEqual(r.content,rows[0].content)
    }
    const memory=rows.filter(r=>r.idle)
    assert.equal(memory.length,pilot?0:trials)
    const working=memory.map(r=>r.workingSetMiB)
    const committed=memory.map(r=>r.privateMiB)
    const counts=memory.map(r=>r.processCount)
    const agg = k => stats(rows.flatMap(r=>r[k]))
    const perLaunch = rows.map(r=>({trial:r.trial, round:r.round, position:r.position, queryP95:stats(r.query).p95, cancelP95:stats(r.cancel).p95}))
    return [key,{renderer:rows[0].renderer,viewport:rows[0].viewport,content:rows[0].content,editor:agg('editorMs'),ready:agg('readyMs'), query:agg('query'), cancel:agg('cancel'),
      http:agg('http'), driver:agg('driver'), externalStop:agg('externalStop'),
      intervals:rows[0].native ? Object.fromEntries(intervals.map(k=>[k,stats(rows.flatMap(r=>r.intervals[k]))])):undefined,
      workingSetMiB:pilot?null:stats(working).median,working,committed,processCount:pilot?null:stats(counts).median,counts,perLaunch}]
  }))
  const thresholds = []
  return {metrics,thresholds}
}

function observed(pilot=false) {
  const run=crossover(pilot,1,true)
  return require('./observe-probe.cjs').verify(run,path.join(root,'.orca/live',run.id),pilot?'observer-pilot/':'observer/')
}

function combined() {
  const runs=[1,2,3].map(i=>crossover(false,i))
  const ids=runs.map(r=>r.id)
  assert.equal(new Set(ids).size,3)
  const pooled=summaryOf(runs.flatMap(r=>r.measurements),false,3)
  return {ids,...pooled, runs:runs.map(({measurements,...r})=>r)}
}
function collect() {
  const s = desktop()
  const pair = paired(s.variants)
  const common = combined()
  const ids = [pair.id,...common.ids,...Object.values(s.variants).flatMap(v =>
    [v.desktop,v.inputCheck,v.benchmark,...v.runs].map(d=>d.id))]
  assert.equal(new Set(ids).size,ids.length)
  const observer=observed()
  observer.pilotRun=observed(true)
  assert.equal(new Set([...ids,observer.id,observer.pilotRun.id]).size,ids.length+2)
  return {...s,paired:pair,crossover:common,observer,serverTaskTermination:'unmeasured for the proxy latency runs. Direct ES search tasks have separate evidence.'}
}
if (require.main === module) {
  const args = new Set(process.argv.slice(2))
  if (args.has('--pilot') || args.has('--cross')) {
    const results = args.has('--pilot')?crossover(true):args.has('--single')?crossover():combined()
    console.table(Object.entries(results.metrics).map(([name,m])=>({name,start:m.ready.median,ws:m.workingSetMiB,
      query:m.query.p95,cancel:m.cancel.p95})))
    console.table(results.thresholds)
  } else {
    const s = args.has('--desktop') ? desktop() : collect()
    console.table(Object.entries(s.metrics).map(([name,m])=>({name,start:m.editorMs,ws:m.workingSetMiB,
      query:m.query.p95,cancel:m.cancel.p95,stress:m.stress.p95,over20:m.stress.over20})))
  }
}
module.exports = {desktop,paired,crossover,combined,observed,collect}
