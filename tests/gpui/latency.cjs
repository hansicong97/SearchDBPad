'use strict'

// Only import explicitly named, synthetic checks. No profiles or ES data.
const assert = require('node:assert/strict')
const fs = require('node:fs')
const path = require('node:path')
const { createHash } = require('node:crypto')
const root = path.resolve(__dirname, '../..')
const dist = path.join(root, 'release/gpui-latency')
const out = path.join(dist, 'evidence')
const read = file => JSON.parse(fs.readFileSync(file, 'utf8'))
const hash = file => createHash('sha256').update(fs.readFileSync(file)).digest('hex')
const dir = (name, type = 'live') => {
  assert.match(name, type === 'live' ? /^sdbp-[a-f0-9]{32}$/ : /^package-[a-zA-Z0-9_-]+$/)
  return path.join(root, '.orca', type, name)
}
const [a,b,c,shown,ui,ab,mock,engines,repeat] = process.argv.slice(2)
const probe = hash(path.join(root, '.orca/gpui-next/searchdbpad-gpui-probe.exe'))
const baseline = read(path.join(root, 'release/gpui-preview/evidence/gpui/gp-benchmark.json'))
const ids = Array.from({length:10}, (_,i) => 'ORD-' + (20716-i))
const files = new Map()
function record(id, variant, alias, old = false) {
  const file = path.join(dir(id), 'gp-' + variant + '.json')
  const data = read(file)
  assert.ok(data.complete && data.id === id && data.variant === variant)
  assert.equal(data.sha256, old ? baseline.sha256 : probe)
  assert.equal(data.launches.length, ['loaded','desktop'].includes(variant) ? 1 : 5)
  for (const {frame,editor,ready} of data.launches) {
    assert.ok(editor.focused && ready.schema && frame.gpu.software === false)
    assert.equal(frame.gpu.device, baseline.launches[0].frame.gpu.device)
    assert.equal(frame.scale, baseline.launches[0].frame.scale)
  }
  if (variant === 'benchmark') {
    // A Node timer can return just before the deadline. Use the sampler's
    // timestamp, taken before reading memory, after the last observed action.
    const last = data.cancellations.at(-1)
    const elapsed = Date.parse(data.memory.time) - Math.max(last.frameAt, last.closed)
    assert.ok(elapsed >= 60000 && data.memory.processes.length > 0)
    assert.ok(data.memory.totals.workingSetBytes > 0)
  }
  if (variant !== 'desktop') {
    assert.deepEqual(data.samples.orders.hits.map(h=>h.id), ids)
    assert.equal(data.samples.orders.total, 12)
    assert.equal(data.serverTaskTermination, 'unmeasured')
    for (const key of ['queries','cancellations']) {
      const rows = data[key]
      assert.equal(data.warmup[key].length, 3)
      assert.equal(rows.length, 30)
      assert.deepEqual(rows.map(r=>r.ms), data[key === 'queries' ? 'query' : 'cancel'])
      for (const row of rows) {
        if (key === 'cancellations') {
          assert.equal(row.ms, Math.max(row.ui, row.http))
          assert.ok(row.closed >= row.sent)
          if (variant === 'loaded') assert.ok(row.loading.readonly && row.loading.at <= row.sent + 1)
        }
        if (old) continue
        const t = row.timeline
        assert.ok((t.worker === null || t.worker <= t.settled) &&
                  t.settled <= t.render && t.render <= (row.ui ?? row.ms))
      }
    }
  }
  files.set('raw/' + alias + '.json', file)
  return data
}
const rounds = [a,b,c].map((id,i)=>record(id, 'benchmark', 'benchmark-' + (i+1)))
assert.equal(new Set(rounds.map(d=>d.id)).size,3)
const loaded = record(shown,'loaded','loaded')
const desktop = record(ui,'desktop','desktop').desktop
const controls = ['control','eager','candidate'].map(key=>record(ab,key,key))
const retry = repeat ? record(repeat,'benchmark','previous-repeat',true) : null
assert.deepEqual(desktop.attention, [])
assert.deepEqual(desktop.order.ids, ids)
assert.equal(desktop.reuse.after - desktop.reuse.before, 1)
assert.equal(desktop.virtual.end[1],10000)
assert.ok(desktop.loading.readonly && desktop.composition.steps.length >= 9)
assert.equal(desktop.composition.after - desktop.composition.before, 1)
assert.equal(desktop.wmChar, '北京订单')
for (const {file,pixels} of desktop.captures) {
  assert.match(file,/^gp-[\w-]+\.png$/)
  const from = path.join(dir(ui),file)
  const image = fs.readFileSync(from)
  assert.deepEqual([image.readUInt32BE(16),image.readUInt32BE(20)], pixels)
  files.set('desktop/' + file, from)
}
const packages = fs.readFileSync(path.join(dist,'SHA256SUMS.txt'),'ascii').trim().split(/\r?\n/).map(row=>{
  const [,sha256,name] = row.match(/^([a-f0-9]{64})  ([\w.-]+)$/)
  const file = path.join(dist,name)
  assert.equal(hash(file),sha256)
  return {name,sha256,bytes:fs.statSync(file).size}
})
const exe = packages.find(p=>p.name==='searchdbpad-gpui.exe')
for (const [folder,name] of [[mock,'package-smoke.json'],[engines,'package-engines.json']]) {
  const source = path.join(dir(folder,'gpui'),name)
  files.set('package/' + name,source)
  for (const check of [read(source)].flat()) {
    assert.equal(check.sha256,exe.sha256)
    assert.equal(check.exitCode,0)
    assert.ok(['elasticsearch','opensearch','solr'].includes(check.engine))
    const image = (check.engine === 'elasticsearch' ? 'package' : check.engine) + '-results.png'
    files.set('package/' + image,path.join(dir(folder,'gpui'),image))
  }
}
function stats(values) {
  assert.ok(values.length && values.every(Number.isFinite))
  const list = [...values].sort((x,y)=>x-y)
  const n = list.length
  return {n,median:(list[Math.floor(n/2)]+list[Math.floor((n-1)/2)])/2,p95:list[Math.ceil(.95*n)-1]}
}
const launches = rounds.flatMap(d=>d.launches)
const pooled = {}
for (const key of ['frameMs','editorMs','readyMs','driverMs']) pooled[key]=stats(launches.map(l=>l[key]))
for (const key of ['query','cancel','cancelHttp','cancelUi','queryDriver','cancelDriver']) {
  pooled[key]=stats(rounds.flatMap(d=>d[key]))
}
const stages = {}
for (const [x,y] of [['start','main'],['main','windows'],['windows','app'],['app','platform'],
  ['fontsBegin','fontsEnd'],['platform','components'],['options','window'],['window','view'],['view','frame']]) {
  stages[x+'-'+y]=stats(launches.map(l=>{
    const marks={start:l.start,...Object.fromEntries(l.frame.phases),frame:l.frame.at}
    return marks[y]-marks[x]
  }))
}
const details={}
for (const key of ['queries','cancellations']) {
  const rows = rounds.flatMap(d=>d[key])
  details[key]={
    worker:stats(rows.map(r=>r.timeline.worker).filter(Number.isFinite)),
    settled:stats(rows.map(r=>r.timeline.settled)),
    waitRender:stats(rows.map(r=>r.timeline.render-r.timeline.settled)),
    nextFrame:stats(rows.map(r=>(r.ui??r.ms)-r.timeline.render)),
    active:rows.filter(r=>r.timeline.active).length,
    visible:rows.filter(r=>r.timeline.visible).length
  }
}
const memoryMiB = rounds.map(d=>Object.fromEntries(Object.entries(d.memory.totals)
  .map(([k,v])=>[k.replace(/Bytes$/,''),v===null ? null : v / 1048576])))
const sampledAfterMs = rounds.map(d=>{
  const last=d.cancellations.at(-1)
  return Date.parse(d.memory.time)-Math.max(last.frameAt,last.closed)
})
const summary={probe,packages,pooled,stages,details,memoryMiB,sampledAfterMs,loaded:loaded.ms,
  loadingFrame:stats(loaded.cancellations.map(r=>r.loading.ms)),runs:rounds.map(d=>d.id),
  previous:baseline.ms,previousRepeat:retry?.ms,serverTaskTermination:'unmeasured'}
for(const [rel,from] of files) {
  const to=path.join(out,rel)
  fs.mkdirSync(path.dirname(to),{recursive:true})
  fs.copyFileSync(from,to)
  assert.equal(hash(to),hash(from))
}
fs.writeFileSync(path.join(out,'summary.json'), JSON.stringify(summary,null,2)+'\n')
fs.writeFileSync(path.join(out,'data.js'),'window.LATENCY = '+JSON.stringify({baseline,rounds,loaded,desktop,controls,retry,summary})+';\n')
fs.copyFileSync(path.join(__dirname,'latency.html'),path.join(out,'index.html'))
console.log('Verified',files.size,'artifacts in',out)
console.log(pooled, memoryMiB)
