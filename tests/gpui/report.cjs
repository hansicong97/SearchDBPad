'use strict'
// Validate synthetic data, package hashes and screenshot names before copying.
// Never gather an entire ES, browser or automation directory.
const fs = require('node:fs')
const path = require('node:path')
const assert = require('node:assert/strict')
const { createHash } = require('node:crypto')
const root = path.resolve(__dirname, '../..')
const out = path.join(root, 'release/gpui-preview/evidence')
const [web, benchmark, desktop] = process.argv.slice(2,5).map(id => {
  assert.match(id, /^sdbp-[a-f0-9]{32}$/)
  return path.join(root, '.orca/live', id)
})
const read = (dir, file) => JSON.parse(fs.readFileSync(path.join(dir, file)))
const gp = read(benchmark, 'gp-benchmark.json')
const desk = read(desktop, 'gp-desktop.json')
assert.ok(gp.complete && desk.complete && gp.id === path.basename(benchmark) && desk.id === path.basename(desktop))
assert.equal(gp.sha256, desk.sha256)
assert.equal(gp.launches.length, 5)
assert.equal(gp.warmup.queries.length, 3)
assert.equal(gp.warmup.cancellations.length, 3)
assert.ok(gp.idleMs >= 60000)
assert.ok(gp.launches.every(l => l.editor.focused && l.ready.schema && l.frame.gpu.software === false))
assert.deepEqual(desk.desktop.attention, [])
assert.equal(desk.desktop.reuse.after - desk.desktop.reuse.before, 1)
assert.equal(desk.desktop.virtual.end[1], 10000)
const clients = [read(web, 'electron.json'), read(web, 'tauri.json'), gp]
const totals = data => Object.fromEntries(Object.entries(data.totals)
  .map(([k, v]) => [k.replace(/Bytes$/, ''), v === null ? null : v / 1048576]))
const hash = file => createHash('sha256').update(fs.readFileSync(file)).digest('hex')
const packages = fs.readFileSync(path.join(out, '../SHA256SUMS.txt'), 'utf8').trim().split(/\r?\n/).map(s => {
  const [, sha256, file] = s.match(/^([0-9a-f]{64})  ([\w.-]+)$/)
  const p = path.join(out, '..', file)
  assert.equal(hash(p), sha256)
  return { file, sha256, bytes: fs.statSync(p).size }
})
const rows = clients.map((c, i) => {
  const native = i === 2
  const launch = native ? c.launches : c.launch
  const sample = native ? c : c.samples
  assert.equal(launch.length, 5)
  assert.deepEqual(native ? c.samples.orders.hits.map(hit => hit.id) : c.orders.ids, desk.desktop.order.ids)
  if (!native) {
    assert.equal(c.id, path.basename(web))
    assert.ok(!c.smoke && c.idleMs >= 60000)
    assert.equal(c.warm.query.length, 3)
    assert.equal(c.warm.cancel.length, 3)
    assert.ok(launch.every(l => l.gpu.featureStatus.gpu_compositing === 'enabled'))
  }
  const memory = native ? c.memory : c.usage
  const values = {
    frame: launch.map(l => native ? l.frameMs : l.firstPaintMs),
    editor: launch.map(l => l.editorMs),
    visible: launch.map(l => native ? l.editorMs : Math.max(l.firstContentfulPaintMs, l.editorMs)),
    ready: launch.map(l => native ? l.readyMs : l.queryableMs),
    ...Object.fromEntries(['query', 'cancel', 'cancelHttp', 'queryDriver', 'cancelDriver'].map(k => {
      assert.equal(sample[k].length, 30)
      return [k, sample[k]]
    })),
    ...Object.fromEntries(Object.entries(totals(memory)).map(([k, v]) => [k, [v]]))
  }
  const stats = Object.fromEntries(Object.entries(values).map(([key, arr]) => {
    if (arr[0] === null) return [key, null]
    assert.ok(arr.every(v => Number.isFinite(v)))
    const a = arr.slice().sort((x,y) => x-y)
    return [key, {median: (a[Math.floor(a.length/2)] + a[Math.floor((a.length-1)/2)]) / 2,
      p95: a.length > 1 ? a[Math.ceil(a.length*0.95)-1] : null}]
  }))
  return { name: ['Electron', 'Tauri + Vue', 'Rust + GPUI'][i], processes: memory.processes.length, values, stats }
})
const copy = (dir, file, sub) => {
  assert.match(file, /^[a-z0-9-]+\.(png|json)$/)
  const dest = path.join(out, sub)
  fs.mkdirSync(dest, {recursive: true})
  fs.copyFileSync(path.join(dir,file), path.join(dest,file))
  assert.equal(hash(path.join(dir,file)), hash(path.join(dest,file)))
}
for (const f of ['electron.json','tauri.json','web-summary.json','electron-5-orders.png','tauri-5-orders.png']) copy(web, f, 'web')
copy(benchmark, 'gp-benchmark.json', 'gpui')
copy(desktop, 'gp-desktop.json', 'gpui')
const names = {
  'gp-orders-light-1366x768': 'GPUI 订单', 'gp-orders-dark-1536x864':'深色 · 1920 × 1080',
  'gp-document':'展开文档', 'gp-json':'JSON 响应', 'gp-field-search':'字段搜索',
  'gp-orders-light-670x470':'窄窗', 'gp-fields-drawer':'字段抽屉',
  'gp-10000-middle':'模拟第 5,000 行', 'gp-10000-end':'模拟第 10,000 行',
  'gp-orders-dark-1093x614':'深色窄屏', 'gp-orders-light-911x512':'紧凑布局',
  'gp-empty':'空结果', 'gp-loading':'等待响应', 'gp-cancelled':'已停止', 'gp-denied':'模拟 403',
  'gp-chinese-text':'中文字符', 'gp-split':'分栏拖动'
}
const images = Object.entries(names).map(([id, title]) => {
  const file = id + '.png'
  const shot = desk.desktop.captures.find(row => row.file === file)
  assert.ok(shot)
  copy(desktop, file, 'gpui')
  return [title,'gpui/'+file]
})
images.splice(1,0,['Electron 订单','web/electron-5-orders.png'],['Tauri 订单','web/tauri-5-orders.png'])
for (const [i, name] of process.argv.slice(5,7).entries()) {
  assert.match(name, /^package-[a-zA-Z0-9]+$/)
  const dir = path.join(root, '.orca/gpui', name)
  const file = i ? 'package-engines.json' : 'package-smoke.json'
  const checks = [read(dir,file)].flat()
  for (const c of checks) {
    assert.equal(c.sha256, packages.find(p => p.file === 'searchdbpad-gpui.exe').sha256)
    assert.equal(c.exitCode, 0)
  }
  copy(dir, file, 'package')
  const shots = i ? {opensearch:'模拟 OpenSearch 2', solr:'模拟 SolrCloud 9'} : {package:'模拟 ES 8'}
  for (const [prefix,label] of Object.entries(shots)) {
    for (const step of ['initial','address','selected','results']) copy(dir, prefix+'-'+step+'.png', 'package')
    images.push([label+' · 试用包', 'package/'+prefix+'-results.png'])
  }
}
const manifest = { rows, images, packages, probe: gp.sha256, web: path.basename(web), benchmark: gp.id, desktop: desk.id }
fs.writeFileSync(path.join(out, 'summary.json'), JSON.stringify(manifest, null, 2)+'\n')
const template = fs.readFileSync(path.join(__dirname, 'report.html'), 'utf8')
fs.writeFileSync(path.join(out, 'index.html'), template.replace('/*evidence*/null', JSON.stringify(manifest)))
console.log('Verified', images.length, 'captures and three benchmarks in', out)
