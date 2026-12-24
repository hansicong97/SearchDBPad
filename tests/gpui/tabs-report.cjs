'use strict'

// Run with --connections after startup.ps1 -Set Connections, or without
// flags for historical -Set Tabs. Pin each observation to a completed run
// ID and the current binary before copying anything into release/.
const assert = require('node:assert/strict')
const fs = require('node:fs')
const path = require('node:path')
const { files, hash, probe, load, summarize, cancellations, screenshots, localId, packageChecks,
  chart, render, save, stats } = require('./cancel-report.cjs')
const root = path.resolve(__dirname, '../..')
const connections = process.argv.includes('--connections')
const suite = connections ? 'gpui-connections' : 'gpui-tabs'
const cache = path.join(root, '.orca', suite)
const dist = path.join(root, 'release', suite)
const version = connections ? '0.5.0-preview.8' : '0.5.0-preview.7'
const zip = 'SearchDBPad-GPUI-' + version + '-x64.zip'
const read = file => fs.readFileSync(file, 'utf8')

function packages(folder) {
  const dir = path.join(dist, folder)
  const manifest = read(path.join(dir, 'SHA256SUMS.txt')).trim().split(/\r?\n/)
  assert.equal(manifest.length, 2)
  return ['searchdbpad-gpui.exe', zip].map((name, i) => {
    const data = fs.readFileSync(path.join(dir, name))
    const sha256 = hash(data)
    assert.equal(manifest[i], sha256 + '  ' + name)
    return { name, sha256, bytes: data.length }
  })
}

function checkTabs({ checks, tabs, captures }) {
  assert.ok(checks.some(label => /\btab\b/i.test(label)))
  assert.equal(tabs.serverTaskTermination, 'unmeasured')
  assert.ok(tabs.disconnect.closed >= tabs.disconnect.sent)
  const byLabel = name => tabs.steps.find(step => step.label === name)
  const held = byLabel('background query')
  assert.ok(!held.canRun && held.tabs.find(t => t.id === 2).state === 'running')
  assert.deepEqual(byLabel('three results').tabs.map(t => t.total), [12, 5, 1])
  assert.deepEqual(byLabel('closed running tab').tabs.map(t => t.id), [1, 3])
  assert.equal(byLabel('new empty tab').tabs.length, 1)
  assert.deepEqual(tabs.mapping.map(m => m.label), ['switched', 'changed target', 'closed and replaced'])
  for (const { upstream, flushed, disconnected, frames, label } of tabs.mapping) {
    assert.equal(upstream.status, 200)
    assert.ok((flushed ?? disconnected) >= upstream.at && frames.length === 5)
    if (label === 'switched') assert.ok(flushed)
  }
  assert.equal(tabs.after - tabs.before, 4)
  assert.equal(new Set(captures.map(c => c.file)).size, captures.length)
  for (const name of ['orders', 'narrow', 'background', 'confirm']) {
    assert.ok(captures.some(c => c.file === 'gp-tabs-' + name + '.png'))
  }
}

function checkConnections({ connections: c, captures }) {
  assert.ok(c.nodes === 1 && c.origins === 2 && c.serverTaskTermination === 'unmeasured')
  const step = name => c.steps.find(s => s.label === name)
  assert.equal(step('connected').catalog, 1)
  assert.equal(step('two running').connections.filter(s => s.running).length, 2)
  assert.ok(step('stopped second').connections[0].running && step('stopped second').canRun)
  assert.equal(step('second result').total, 5)
  assert.equal(step('first result').total, 12)
  assert.equal(step('auth failed').catalog, 0)
  assert.notEqual(step('connected').connections[1].session, step('new session').connections[1].session)
  assert.equal(step('last replaced').connections.length, 1)
  assert.equal(c.after - c.before, 1)
  assert.ok(c.secondary.searches === 3 && c.secondary.rejected === 1 && !c.secondary.unexpected)
  assert.deepEqual(c.disconnects.map(d => d.label), ['cancel second', 'close running workspace', 'close handshake', 'close mapping'])
  assert.ok(c.disconnects.every(d => d.closed >= d.sent))
  for (const name of ['running', 'orders', 'beijing', 'denied', 'confirm', 'narrow']) {
    assert.ok(captures.some(c => c.file === 'gp-connections-' + name + '.png'))
  }
}

function variant(name, prefix, folder) {
  const sha256 = probe(path.join(suite, folder))
  const input = packageChecks(prefix, name, sha256, { cache, dist, smoke: cache, tabs: true, connections })
  const run = tag => load(name + '-' + tag.toLowerCase(), tag.toLowerCase().replace(/\d+$/, ''),
    sha256, localId(prefix + tag, cache))
  const ui = run('Desktop')
  const desktop = screenshots(ui, 'desktop/' + name)
  checkTabs(desktop)
  if (connections) checkConnections(desktop)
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
    sha256, packages: packages(folder), first, desktop, benchmark: summarize(timing),
    inputCheck: { id: input.id, raw: 'raw/' + name + '-inputcheck.json', ...input.input },
    runs: runs.map(summarize), pooled: cancellations(runs)
  }
}

function metrics(title, { first, benchmark, pooled }) {
  return {
    title, desktopEditorMs: first.editorMs, editorMs: benchmark.launch.editorMs.median,
    workingSetMiB: benchmark.memoryMiB.workingSet, queryP95: benchmark.query.p95,
    cancelP95: benchmark.total.p95, stressP95: pooled.total.p95, over20: pooled.total.over20, n: pooled.total.n
  }
}

// The first desktop pass is a separate launch. Split its wall clock at
// measured markers without attributing pauses to the OS or to a driver.
function desktopPhases({ first }) {
  const { main, app, platform, window, view } = Object.fromEntries(first.frame.phases)
  const elapsed = {
    toMain: main - first.start, platformSetup: app - main, toPlatformReady: platform - app,
    toWindow: window - platform, workbench: view - window, toEditor: first.editor.at - view
  }
  assert.ok(Object.values(elapsed).every(value => Number.isFinite(value) && value >= 0))
  assert.ok(Math.abs(Object.values(elapsed).reduce((a, b) => a + b) - first.editorMs) < 0.01)
  return elapsed
}

function paired(stock, parallel) {
  const id = localId('Paired', cache)
  const old = JSON.parse(read(path.join(root, 'release/gpui-tabs/evidence/summary.json'))).variants
  const builds = { stock7: old.stock, stock8: stock, parallel7: old.parallel, parallel8: parallel }
  const order = require('./paired.cjs')
  const rows = order.map((label, i) => {
    const name = 'paired-' + (i + 1)
    const run = load(name, name, builds[label].sha256, id)
    assert.equal(run.mode, 'paired')
    assert.equal(run.label, label)
    assert.equal(run.searchCount, 70)
    assert.equal(run.launches[0].pass, i + 1)
    assert.equal(run.launches[0].frame.gpu.device, stock.first.frame.gpu.device)
    assert.equal(run.launches[0].frame.scale, stock.first.frame.scale)
    return run
  })
  const metrics = Object.keys(builds).map(label => {
    const samples = rows.filter(r => r.label === label)
    assert.equal(samples.length, 4)
    assert.equal(new Set(samples.map(r => r.launches[0].pass % 4)).size, 4)
    const cancellations = samples.flatMap(r => r.cancellations)
    return {
      label, raw: samples.map(r => r.raw), editor: stats(samples.map(r => r.launches[0].editorMs)),
      query: stats(samples.flatMap(r => r.query)), cancel: stats(cancellations.map(r => r.ms)),
      http: stats(cancellations.map(r => r.http)), over20: cancellations.filter(r => r.ms > 20).length,
      passes: samples.map(r => ({ pass: r.launches[0].pass, queryP95: stats(r.query).p95, cancelP95: stats(r.cancel).p95 }))
    }
  })
  console.table(metrics.map(m => ({ build: m.label, median: m.editor.median, query: m.query.p95,
    cancel: m.cancel.p95, http: m.http.p95, over20: m.over20 })))
  return { id, order, metrics }
}

// Keep the historical preview.6 baseline usable for the preview.7 report.
function previous() {
  if (connections) {
    const folder = path.join(root, 'release/gpui-tabs/evidence')
    const raw = read(path.join(folder, 'summary.json'))
    const { files, variants, version } = JSON.parse(raw)
    assert.equal(version, '0.5.0-preview.7')
    const prior = (name, title) => {
      const v = variants[name]
      const source = run => {
        const data = read(path.join(folder, run.raw))
        assert.equal(hash(data), files[run.raw])
        const result = JSON.parse(data)
        assert.equal(result.sha256, v.sha256)
        return result
      }
      const row = metrics(title + ' · preview.7', {
        first: source(v.desktop).launches[0], benchmark: summarize(source(v.benchmark)),
        pooled: cancellations(v.runs.map(source))
      })
      assert.deepEqual(row, metrics(row.title, v))
      return row
    }
    return { summarySha256: hash(raw), stock: prior('stock', '常规'), parallel: prior('parallel', '并行') }
  }
  const dir = path.join(root, 'release/gpui-cancel/evidence')
  const file = path.join(dir, 'summary.json')
  if (!fs.existsSync(file)) return null
  const raw = read(file)
  const old = JSON.parse(raw)
  const source = name => {
    const data = read(path.join(dir, 'raw', name))
    assert.equal(hash(data), old.files['raw/' + name])
    const result = JSON.parse(data)
    assert.equal(result.sha256, old.benchmark.sha256)
    return result
  }
  const first = source('desktop.json').launches[0]
  const benchmark = summarize(source('benchmark.json'))
  const pooled = cancellations([1, 2, 3].map(n => source('stress-' + n + '.json')))
  const row = metrics('并行 · preview.6', { first, benchmark, pooled })
  assert.deepEqual(row, metrics(row.title, { first, ...old }))
  return { summarySha256: hash(raw), ...row }
}

// Optional attended runs keep their own identity and verdict, even on a
// different probe build. Never include arbitrary text or input commands.
function attended(id, stock, parallel) {
  assert.match(id, /^sdbp-[a-f0-9]{32}$/)
  const run = JSON.parse(read(path.join(root, '.orca/live', id, 'gp-input.json')))
  assert.ok(run.id === id && run.mode === 'input' && run.complete)
  const build = run.sha256 === stock.sha256 ? 'stock' : run.sha256 === parallel.sha256 ? 'parallel' : 'earlier'
  const { status, reason, attempts, searches, firstMarked, firstCommit, returnedToEmpty,
    secondMarked, secondCommit, fiveExpectedHits, extraUndos } = run.input
  const record = { id, build, sha256: run.sha256, status, reason, attempts, searches, firstMarked, firstCommit,
    returnedToEmpty, secondMarked, secondCommit, fiveExpectedHits, extraUndos }
  files.set('raw/' + id + '.json', JSON.stringify(record, null, 2) + '\n')
  return record
}

function shotTitle(file) {
  const stem = file.slice(3, -4)
  const labels = {
    empty: '空结果', 'field-search': '字段搜索', document: '文档详情', json: 'JSON 视图',
    'fields-drawer': '字段抽屉', loading: '运行中', cancelled: '已停止', denied: '权限拒绝',
    '10000-middle': '模拟万行中段', '10000-end': '模拟万行末尾', 'chinese-text': '中文录入',
    preedit: '模拟组词', composed: '模拟上屏', split: '调整分隔线',
    'tabs-background': '标签后台运行', 'tabs-orders': '标签结果', 'tabs-narrow': '窄屏标签',
    'tabs-confirm': '关闭查询确认', 'connections-running': '双连接同时执行',
    'connections-beijing': '重跑北京订单', 'connections-orders': '切回连接 1',
    'connections-denied': '重连失败', 'connections-confirm': '关闭连接确认', 'connections-narrow': '窄屏连接切换'
  }
  return labels[stem] || stem.replace('orders-light-', '浅色订单 ').replace('orders-dark-', '深色订单 ')
}

function main() {
  const stock = variant('stock', '', '')
  const parallel = variant('parallel', 'Alt', 'parallel')
  assert.notEqual(stock.sha256, parallel.sha256)
  assert.equal(stock.first.frame.gpu.device, parallel.first.frame.gpu.device)
  assert.equal(stock.first.frame.scale, parallel.first.frame.scale)
  const ids = [stock, parallel].flatMap(v => [v.desktop, v.inputCheck, v.benchmark, ...v.runs].map(r => r.id))
  assert.equal(new Set(ids).size, ids.length, 'Duplicate run ID')
  const baseline = previous()
  const phases = connections ? { stock: desktopPhases(stock), parallel: desktopPhases(parallel) } : undefined
  const pair = connections && process.argv.includes('--paired') ? paired(stock, parallel) : undefined
  if (pair) assert.ok(!ids.includes(pair.id))
  const manualIme = process.argv.slice(2).filter(id => !['--connections', '--paired'].includes(id)).map(id => attended(id, stock, parallel))
  const label = version.slice(6)
  const previousRows = connections ? [baseline.stock, baseline.parallel] : [baseline]
  const rows = [metrics('常规 · ' + label, stock), metrics('并行 · ' + label, parallel), ...previousRows].filter(Boolean)
  const list = [chart('常规', stock.runs[0]), ...parallel.runs.map((r, i) => chart('并行 ' + (i + 1), r))]
  const shots = [stock, parallel].flatMap((variant, i) => {
    const mode = i ? 'parallel' : 'stock'
    const label = i ? '并行' : '常规'
    const images = variant.desktop.captures.map(c => ['desktop/' + mode + '/' + c.file, label + ' · ' + shotTitle(c.file)])
    for (const engine of ['package', 'opensearch', 'solr']) {
      const title = label + '实包模拟 · ' + (engine === 'package' ? 'elasticsearch' : engine)
      images.push(['package/' + mode + '/' + engine + '-results.png', title + ' · 查询'])
      images.push(['package/' + mode + '/' + engine + '-tabs.png', title + ' · 切回'])
      if (connections) images.push(['package/' + mode + '/' + engine + '-connections.png', title + ' · 连接切换'])
    }
    return images
  })
  files.set('index.html', render({ list, pooled: parallel.pooled, shots,
    tabs: { rows, version, zip, manualIme, connections, phases, pair, checks: [stock.desktop.checks.length, parallel.desktop.checks.length] } }))
  save({ version, units: 'ms', manualIme, serverTaskTermination: 'unmeasured', desktopPhases: phases, paired: pair,
    variants: { stock, parallel }, previous: baseline }, path.join(dist, 'evidence'))
  console.table(rows)
}

module.exports = { checkTabs, checkConnections, desktopPhases, shotTitle }
if (require.main === module) main()
