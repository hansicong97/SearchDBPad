'use strict'

// Run after startup.ps1. Optional historical diagnostics use the explicitly
// supplied run IDs, never the newest matching directory or arbitrary files.
const assert = require('node:assert/strict')
const fs = require('node:fs')
const path = require('node:path')
const { createHash } = require('node:crypto')
const root = path.resolve(__dirname, '../..')
const cache = path.join(root, '.orca/gpui-startup')
const dist = path.join(root, 'release/gpui-startup')
const out = path.join(dist, 'evidence')
const text = f => fs.readFileSync(f, 'utf8')
const read = f => JSON.parse(text(f))
const hash = f => createHash('sha256').update(fs.readFileSync(f)).digest('hex')
const bytes = f => fs.statSync(f).size
const files = new Map()
const ids = Array.from({ length: 10 }, (_, i) => 'ORD-' + (20716 - i))
const live = id => {
  assert.match(id, /^sdbp-[\da-f]{32}$/)
  return path.join(root, '.orca/live', id)
}
function stats(values) {
  const list = [...values].sort((a, b) => a - b)
  const n = list.length
  assert.ok(n && list.every(Number.isFinite))
  return { n, median: (list[Math.floor((n - 1) / 2)] + list[Math.floor(n / 2)]) / 2,
    p95: list[Math.ceil(n * .95) - 1], max: list.at(-1) }
}
function capture(name, file) {
  assert.ok(fs.statSync(file).isFile())
  files.set(name, file)
  return file
}
function checkLaunch(item) {
  assert.ok(item.editor.focused && item.ready.schema)
  assert.ok(item.frame.gpu.software === false && item.frame.gpu.device)
  assert.ok(item.frameMs > 0 && item.editorMs >= item.frameMs && item.readyMs >= item.editorMs)
}
function archive(name, prefix, subdir, uiOnly = false) {
  const bin = path.join(dist, subdir)
  const probePath = path.join(cache, subdir, 'searchdbpad-gpui-probe.exe')
  const probe = hash(probePath)
  const packages = text(path.join(bin, 'SHA256SUMS.txt')).trim().split(/\r?\n/).map(row => {
    const [, sha256, name] = row.match(/^([a-f0-9]{64})  ([\w.-]+)$/)
    const file = path.join(bin, name)
    assert.equal(hash(file), sha256)
    return { name, sha256, bytes: bytes(file) }
  })
  const exe = packages.find(p => p.name === 'searchdbpad-gpui.exe')
  assert.ok(exe && packages.length === 2)
  function run(tag, variant = tag.toLowerCase()) {
    const log = text(capture(name + '/checks/' + tag + '.log', path.join(cache, prefix + tag + '.log')))
    const id = log.match(/^START .*run=(sdbp-[\da-f]{32})\r?$/m)[1]
    assert.ok(log.includes('PASS ' + variant + ' ') && log.includes('STOP 8.6.1 run=' + id), tag)
    const source = path.join(live(id), 'gp-' + variant + '.json')
    const data = read(capture(name + '/raw/' + tag.toLowerCase() + '.json', source))
    assert.ok(data.id === id && data.complete && data.variant === variant)
    assert.equal(data.sha256, probe)
    assert.equal(data.launches.length, variant === 'benchmark' ? 5 : 1)
    data.launches.forEach(checkLaunch)
    if (variant === 'desktop' || variant === 'inputcheck') return data
    assert.deepEqual(data.samples.orders.hits.map(h => h.id), ids)
    assert.equal(data.samples.orders.total, 12)
    assert.equal(data.serverTaskTermination, 'unmeasured')
    assert.equal(data.warmup.queries.length, 3)
    assert.equal(data.warmup.cancellations.length, 3)
    assert.equal(data.queries.length, 30)
    assert.equal(data.cancellations.length, variant === 'stress' ? 90 : 30)
    assert.deepEqual(data.queries.map(row => row.ms), data.query)
    assert.deepEqual(data.cancellations.map(row => row.ms), data.cancel)
    for (const row of data.cancellations) {
      assert.equal(row.ms, Math.max(row.http, row.ui))
      assert.ok(row.sent >= row.upstreamAt && row.closed >= row.sent && row.ui > 0)
      assert.equal(typeof row.timeline.loadingRendered, 'boolean')
      if (row.group === 'loaded') assert.ok(row.loading.readonly && row.timeline.loadingRendered)
    }
    if (variant === 'benchmark') {
      assert.ok(data.memory.processes.length && data.memory.totals.workingSetBytes > 0)
      assert.ok(data.idleMs >= 60000)
    }
    return data
  }
  const { desktop, launches, id: desktopId } = run('Desktop')
  assert.deepEqual(desktop.attention, [])
  assert.deepEqual(desktop.order.ids, ids)
  assert.equal(desktop.reuse.after - desktop.reuse.before, 1)
  assert.equal(desktop.virtual.end[1], 10000)
  assert.ok(desktop.loading.readonly && desktop.composition.steps.length >= 9)
  assert.equal(desktop.composition.after - desktop.composition.before, 1)
  assert.equal(desktop.wmChar, '北京订单')
  assert.ok(desktop.undo.success.passed && desktop.undo.cancelled.passed)
  for (const { file, pixels } of desktop.captures) {
    assert.match(file, /^gp-[\w-]+\.png$/)
    const from = capture(name + '/desktop/' + file, path.join(live(desktopId), file))
    const img = fs.readFileSync(from)
    assert.deepEqual([img.readUInt32BE(16), img.readUInt32BE(20)], pixels)
  }
  const simulated = run('InputCheck')
  assert.equal(simulated.input.status, 'passed')
  assert.equal(simulated.searchCount, 1)
  assert.ok(simulated.input.samples.at(-1).matches)
  const engines = []
  for (const [tag, file] of [['MockES', 'package-smoke.json'], ['MockEngines', 'package-engines.json']]) {
    const log = text(capture(name + '/checks/' + tag + '.log', path.join(cache, prefix + tag + '.log')))
    const folder = log.match(/\\(package-[\w-]+)\r?$/m)[1]
    const dir = path.join(root, '.orca/gpui', folder)
    const source = capture(name + '/package/' + file, path.join(dir, file))
    for (const check of [read(source)].flat()) {
      assert.equal(check.sha256, exe.sha256)
      assert.equal(check.exitCode, 0)
      assert.ok(['elasticsearch', 'opensearch', 'solr'].includes(check.engine))
      engines.push(check.engine)
      const image = (check.engine === 'elasticsearch' ? 'package' : check.engine) + '-results.png'
      capture(name + '/package/' + image, path.join(dir, image))
    }
  }
  assert.deepEqual(engines, ['elasticsearch', 'opensearch', 'solr'])
  if (uiOnly) return { first: launches[0].editorMs, captures: desktop.captures.length, engines }
  const rounds = [run('Benchmark'), run('Benchmark2', 'benchmark')]
  const stress = run('Stress')
  const pooled = {}
  for (const key of ['frameMs', 'editorMs', 'readyMs', 'driverMs']) {
    pooled[key] = stats(rounds.flatMap(r => r.launches.map(l => l[key])))
  }
  for (const key of ['query', 'cancel', 'cancelHttp', 'cancelUi', 'queryDriver', 'cancelDriver']) {
    pooled[key] = stats(rounds.flatMap(r => r[key]))
  }
  const memory = rounds.map(r => Object.fromEntries(Object.entries(r.memory.totals)
    .map(([key, v]) => [key.replace(/Bytes$/, ''), v === null ? null : v / 1048576])))
  const memoryStats = Object.fromEntries(Object.keys(memory[0]).map(key => {
    const samples = memory.map(m => m[key]).filter(Number.isFinite)
    return [key, samples.length ? stats(samples) : null]
  }))
  const cancelTail = rounds.flatMap(r => r.cancellations).filter(r => r.ms > 20)
  const evidence = { probe, packages, first: launches[0], pooled, memory, memoryStats,
    cancelTail, rounds, stress, desktop, simulated: simulated.input }
  console.log(name, { pooled, memory, tail: cancelTail.length, stress: stress.groups })
  return evidence
}
function trace(id, name) {
  const dir = live(id)
  const raw = read(capture('trace/' + name + '.json', path.join(dir, 'gp-trace.json')))
  assert.ok(raw.id === id && raw.complete && raw.launches.length === 5)
  const stages = raw.launches.map((launch, i) => {
    checkLaunch(launch)
    const lines = text(path.join(dir, 'gp-' + (i + 1), 'app.log')).split(/\r?\n/)
      .filter(l => /^(TRACE [a-zA-Z]+ \d+|WINDOW \d+ \d+ \d+)$/.test(l))
    const marks = {}
    let activation = 0
    for (const l of lines) {
      const [type, key, at, duration] = l.split(' ')
      if (type === 'TRACE') marks[key] ??= Number(at)
      if (type === 'WINDOW' && key === '6' && Number(at) >= marks.placement && !marks.placed) {
        activation = Math.max(activation, Number(duration) / 1000)
      }
    }
    assert.ok(activation > 0)
    return { lines, editor: launch.editorMs, device: (marks.configured - marks.device) / 1000,
      placement: (marks.placed - marks.placement) / 1000, activation,
      ...(name === 'stock' ? {} : { tsf: (marks.tsfEnd - marks.tsfStart) / 1000 }) }
  })
  const result = { id, stages }
  for (const key of Object.keys(stages[0]).filter(k => k !== 'lines')) result[key] = stats(stages.map(r => r[key]))
  console.log(name, Object.fromEntries(Object.entries(result).filter(([,v]) => v.median).map(([k,v]) => [k,v.median])))
  return result
}

function main() {
  const args = process.argv.slice(2)
  const check = args[0] === '--check-ui'
  if (check) args.shift()
  assert.equal(args.length, 5, 'Supply old Desktop and four Trace run IDs in the order in the release note')
  const old = read(capture('trace/old-desktop.json', path.join(live(args[0]), 'gp-desktop.json')))
  assert.equal(old.sha256, 'd069fa49aa357d860a3498e185275bc1ae38f96b9b4b28290f0dc8b7dece9657')
  for (const test of ['success','cancelled']) {
    const row = old.desktop.undo[test]
    assert.ok(!row.passed && row.control[0].body !== row.restored[0].body)
  }
  const traces = Object.fromEntries(['stock','serial','tsfWorker','gpuWorker']
    .map((name, i) => [name, trace(args[i+1], name)]))
  const stock = archive('stock', '', '', check)
  const parallel = archive('parallel', 'Alt', 'parallel', check)
  if (check) return console.log({ stock, parallel })
  const variants = { stock, parallel }
  const runs = [stock, parallel].flatMap(v => [...v.rounds, v.stress])
  assert.equal(new Set(runs.map(r => r.id)).size, runs.length)
  for (const launch of runs.flatMap(r => r.launches)) {
    assert.equal(launch.frame.gpu.device, stock.first.frame.gpu.device)
    assert.equal(launch.frame.scale, stock.first.frame.scale)
  }
  const report = { variants, traces, oldUndo: old.desktop.undo, args,
    manualIme: 'unverified', serverTaskTermination: 'unmeasured' }
  for (const name of ['core','n2','windows','parallel','npm-typecheck','npm-test','npm-build','npm-pack','input-tests']) {
    capture('checks/' + name + '.log', path.join(cache, name + '.log'))
  }
  for (const name of ['wire','hashes','stock-imports','parallel-imports']) {
    const file = path.join(cache, name + '.log')
    if (fs.existsSync(file)) capture('checks/' + name + '.log', file)
  }
  capture('index.html', path.join(__dirname, 'startup.html'))
  for (const [name,file] of files) {
    const dest = path.join(out, name)
    fs.mkdirSync(path.dirname(dest), { recursive: true })
    fs.copyFileSync(file, dest)
  }
  fs.writeFileSync(path.join(out, 'summary.json'), JSON.stringify(report, null, 2) + '\n')
  fs.writeFileSync(path.join(out, 'data.js'), 'window.startup = ' + JSON.stringify(report) + '\n')
  const entries = [...files.keys(), 'summary.json', 'data.js'].sort()
  fs.writeFileSync(path.join(out, 'SHA256SUMS.txt'), entries.map(k => hash(path.join(out,k))+'  '+k+'\n').join(''))
  console.log('Verified', entries.length, 'evidence files', out)
}
main()
