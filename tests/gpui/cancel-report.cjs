'use strict'

// Node 22+. Supply run IDs, not paths. Regenerate with the exact IDs in summary.args.
// Only the explicitly selected synthetic runs and their checked screenshots are copied.
const assert = require('node:assert/strict')
const fs = require('node:fs')
const path = require('node:path')
const { createHash } = require('node:crypto')
const root = path.resolve(__dirname, '../..')
const output = path.join(root, 'release/gpui-cancel/evidence')
const groups = ['immediate', 'threshold', 'loaded']
const orderIds = Array.from({ length: 10 }, (_, i) => 'ORD-' + (20716 - i))
const files = new Map()
const hash = bytes => createHash('sha256').update(bytes).digest('hex')
const probe = dir => hash(fs.readFileSync(path.join(root, '.orca', dir, 'searchdbpad-gpui-probe.exe')))
const live = id => path.join(root, '.orca/live', id)

function stats(values) {
  assert.ok(values.length && values.every(Number.isFinite))
  const sorted = [...values].sort((a, b) => a - b)
  const n = sorted.length
  return {
    n, median: (sorted[Math.floor((n - 1) / 2)] + sorted[Math.floor(n / 2)]) / 2,
    p95: sorted[Math.ceil(.95 * n) - 1], max: sorted.at(-1)
  }
}

function load(name, mode, expectedHash, id) {
  const source = id ? path.join(live(id), 'gp-' + mode + '.json')
    : path.join(root, 'release/gpui-startup/evidence/parallel/raw/stress.json')
  const raw = 'raw/' + name + '.json'
  const buffer = fs.readFileSync(source)
  const data = JSON.parse(buffer.toString('utf8'))
  if (id) assert.equal(data.id, id)
  assert.ok(data.complete && data.variant === mode, source)
  assert.equal(data.sha256, expectedHash, source)
  assert.equal(data.launches.length, mode === 'benchmark' ? 5 : 1)
  for (const { frame, editor, ready, frameMs, editorMs, readyMs } of data.launches) {
    assert.ok(editor.focused && ready.schema && frame.gpu.software === false)
    assert.ok(frameMs > 0 && editorMs >= frameMs && readyMs >= editorMs)
  }
  files.set(raw, buffer)
  if (mode !== 'desktop') {
    assert.deepEqual(data.samples.orders.hits.map(h => h.id), orderIds)
    assert.equal(data.samples.orders.total, 12)
    assert.equal(data.serverTaskTermination, 'unmeasured')
    assert.equal(data.warmup.queries.length, 3)
    assert.equal(data.warmup.cancellations.length, 3)
    assert.equal(data.queries.length, 30)
    assert.equal(data.cancellations.length, mode === 'stress' ? 90 : 30)
    assert.deepEqual(data.queries.map(row => row.ms), data.query)
    assert.deepEqual(data.cancellations.map(row => row.ms), data.cancel)
    for (const row of data.cancellations) {
      assert.equal(row.ms, Math.max(row.ui, row.http))
      assert.ok(row.sent >= row.upstreamAt && row.closed >= row.sent && row.ui > 0)
      if (row.group === 'loaded') assert.ok(row.loading.readonly && row.timeline.loadingRendered)
      if (name !== 'historical-stress' && name !== 'baseline-stress') {
        const t = row.timeline
        assert.ok(['frame', 'join'].includes(t.via))
        assert.equal(typeof t.snapshotAtStop, 'boolean')
        assert.equal(t.snapshotAtStop, t.loadingRendered)
        assert.ok(Number.isFinite(t.worker) && t.worker <= t.settled && t.settled <= t.render && t.render <= row.ui)
      }
    }
    if (mode === 'stress') {
      for (const group of groups) assert.equal(data.cancellations.filter(r => r.group === group).length, 30)
    }
  }
  return { ...data, raw }
}

function distribution(rows) {
  const timings = key => stats(rows.map(r => r[key]))
  const snapshots = rows.filter(r => typeof r.timeline.snapshotAtStop === 'boolean')
  const paths = rows.map(r => r.timeline.via).filter(v => typeof v === 'string')
  return {
    ...timings('ms'), over20: rows.filter(r => r.ms > 20).length,
    driver: timings('driver'), http: timings('http'), ui: timings('ui'), elapsed: timings('elapsed'),
    loadingRendered: rows.filter(r => r.timeline.loadingRendered).length,
    // The old probe cannot distinguish an existing snapshot from one created after Stop.
    snapshotAtStop: snapshots.length === rows.length ? snapshots.filter(r => r.timeline.snapshotAtStop).length : null,
    via: paths.length === rows.length ? Object.fromEntries(
      Object.entries(Object.groupBy(paths, v => v)).map(([key, values]) => [key, values.length])
    ) : null
  }
}

function cancellations(runs) {
  // Pool the original samples from the requested runs, excluding warmups.
  const rows = runs.flatMap(run => run.cancellations.map((row, i) => ({ id: run.id, sample: i + 1, ...row })))
  const slow = rows.filter(row => row.ms > 20).map(row => {
    const { worker, settled, render } = row.timeline
    return {
      ...row, workerToSettled: worker == null ? null : settled - worker,
      settledToRender: render - settled, renderToNextFrame: row.ui - render
    }
  })
  return { total: distribution(rows), slow, groups: Object.fromEntries(
    groups.filter(g => rows.some(r => r.group === g)).map(g => [g, distribution(rows.filter(r => r.group === g))])
  ) }
}

function summarize(run) {
  const result = {
    id: run.id, raw: run.raw, sha256: run.sha256, query: stats(run.query),
    queryDriver: stats(run.queryDriver), ...cancellations([run])
  }
  if (run.variant === 'benchmark') {
    assert.ok(run.idleMs >= 60000 && run.memory.processes.length && run.memory.totals.workingSetBytes > 0)
    result.idleMs = run.idleMs
    result.processes = run.memory.processes.length
    result.memoryMiB = Object.fromEntries(Object.entries(run.memory.totals)
      .map(([k, v]) => [k.replace(/Bytes$/, ''), v == null ? null : v / 1048576]))
    result.launch = Object.fromEntries(['frameMs', 'editorMs', 'readyMs', 'driverMs']
      .map(k => [k, stats(run.launches.map(item => item[k]))]))
  }
  return result
}

function screenshots({ desktop, id, raw, sha256 }, folder = 'desktop') {
  assert.deepEqual(desktop.attention, [])
  assert.deepEqual(desktop.order.ids, orderIds)
  assert.equal(desktop.reuse.after - desktop.reuse.before, 1)
  assert.equal(desktop.virtual.end[1], 10000)
  assert.ok(desktop.loading.readonly && desktop.composition.steps.length >= 9)
  assert.equal(desktop.composition.after - desktop.composition.before, 1)
  assert.equal(desktop.wmChar, '北京订单')
  assert.ok(desktop.undo.success.passed && desktop.undo.cancelled.passed)
  assert.deepEqual(desktop.reruns.map(r => r.waitLoading), [false, true, false, true])
  for (const { file, pixels } of desktop.captures) {
    assert.match(file, /^gp-[\w-]+\.png$/)
    const image = fs.readFileSync(path.join(live(id), file))
    assert.deepEqual([image.readUInt32BE(16), image.readUInt32BE(20)], pixels)
    files.set(folder + '/' + file, image)
  }
  return { id, raw, sha256, ...desktop }
}

function localId(tag, cache = path.join(root, '.orca/gpui-cancel')) {
  const log = fs.readFileSync(path.join(cache, tag + '.log'), 'utf8')
  const id = log.match(/^START .*run=(sdbp-[\da-f]{32})\r?$/m)?.[1]
  assert.ok(id && log.includes('STOP 8.6.1 run=' + id) && /^PASS /m.test(log) && !/^CHECK /m.test(log), tag)
  return id
}

function chart(title, sample) {
  const { cancellations } = JSON.parse(files.get(sample.raw))
  const rows = cancellations.map(({ group, ui, http, ms, timeline }, i) =>
    ({ index: i + 1, group, ui, http, ms, timeline }))
  return { title, total: sample.total, groups: sample.groups, rows }
}

function viewer({ historical, baseline, runs, stock, pooled, benchmark, desktop }) {
  const list = [chart('旧版历史', historical), chart('旧版复测', baseline),
    ...runs.map((r, i) => chart('新版并行 ' + (i + 1), r))]
  if (stock) list.push(chart('新版常规', stock))
  return render({ list, pooled, editor: benchmark.launch.editorMs.median, shots: desktop.captures.map(c => c.file) })
}

function render(payload) {
  return fs.readFileSync(path.join(__dirname, 'cancel.html'), 'utf8')
    .replace('__SDBP_DATA__', () => JSON.stringify(payload).replaceAll('<', '\\u003c'))
}

function packageChecks(prefix, folder, expected, {
  cache = path.join(root, '.orca/gpui-cancel'), dist = path.dirname(output),
  smoke = path.join(root, '.orca/gpui'), tabs = false, connections = false
} = {}) {
  const bin = path.join(dist, prefix ? 'parallel' : '')
  const exe = hash(fs.readFileSync(path.join(bin, 'searchdbpad-gpui.exe')))
  for (const [tag, name] of [['MockES','package-smoke.json'],['MockEngines','package-engines.json']]) {
    const log = fs.readFileSync(path.join(cache, prefix + tag + '.log'), 'utf8')
    const dir = log.match(/\\(package-[\w-]+)\r?$/m)[1]
    const copy = file => {
      const data = fs.readFileSync(path.join(smoke, dir, file))
      files.set('package/' + folder + '/' + file, data)
      return data
    }
    const cases = [JSON.parse(copy(name))].flat()
    assert.deepEqual(cases.map(c => c.engine), tag === 'MockES' ? ['elasticsearch'] : ['opensearch','solr'])
    for (const c of cases) {
      assert.equal(c.sha256, exe)
      assert.equal(c.exitCode, 0)
      const stem = c.engine === 'elasticsearch' ? 'package' : c.engine
      copy(stem + '-results.png')
      if (tabs) {
        const { markers, tabs: changes } = c.native.at(-1)
        assert.deepEqual(markers, ['failed', 'paid', 'failed', 'paid'])
        assert.deepEqual(changes.first, markers)
        assert.deepEqual(changes.closed, markers)
        assert.deepEqual(changes.created, Array(4).fill('unknown'))
        assert.deepEqual(changes.second, changes.created)
        assert.equal(c.requests.length, 4)
        copy(stem + '-tabs.png')
        if (connections) {
          const state = c.native.at(-1).connections
          assert.deepEqual(state, { created: changes.created, first: markers, second: changes.created, restored: markers })
          copy(stem + '-connections.png')
        }
      }
    }
  }
  const id = localId(prefix + 'InputCheck', cache)
  const input = fs.readFileSync(path.join(live(id), 'gp-inputcheck.json'))
  const parsed = JSON.parse(input)
  assert.ok(id === parsed.id && parsed.variant === 'inputcheck' && parsed.input.status === 'passed')
  assert.ok(parsed.complete && parsed.sha256 === expected && parsed.input.samples.at(-1).matches)
  assert.equal(parsed.searchCount, 1)
  files.set('raw/' + folder + '-inputcheck.json', input)
  return parsed
}

function main(args) {
  const local = args.length === 1 && args[0] === '--local'
  if (local) args = ['oldStress', 'AltBenchmark', 'AltDesktop', 'AltStress', 'AltStress2', 'AltStress3'].map(tag => localId(tag))
  assert.ok(args.length >= 4, 'Usage: node tests/gpui/cancel-report.cjs OLD_STRESS BENCHMARK DESKTOP STRESS [STRESS ...]')
  for (const id of args) assert.match(id, /^sdbp-[a-f0-9]{32}$/)
  assert.equal(new Set(args).size, args.length, 'Duplicate run ID')
  const [old, benchmark, desktop, ...stress] = args
  const previous = probe('gpui-startup/parallel/recorded')
  const current = probe('gpui-cancel/parallel')
  const runs = stress.map((id, i) => load('stress-' + (i + 1), 'stress', current, id))
  const report = {
    args, units: 'ms', serverTaskTermination: 'unmeasured',
    historical: summarize(load('historical-stress', 'stress', previous)),
    baseline: summarize(load('baseline-stress', 'stress', previous, old)),
    benchmark: summarize(load('benchmark', 'benchmark', current, benchmark)),
    desktop: screenshots(load('desktop', 'desktop', current, desktop)),
    runs: runs.map(summarize), pooled: cancellations(runs)
  }
  assert.notEqual(report.historical.id, old)
  if (local) {
    const stock = probe('gpui-cancel')
    report.stock = summarize(load('stock-stress', 'stress', stock, localId('Stress')))
    const regular = load('stock-desktop', 'desktop', stock, localId('Desktop'))
    assert.deepEqual(regular.desktop.attention, [])
    assert.equal(regular.desktop.reruns.length, 4)
    report.stockDesktop = { id: regular.id, checks: regular.desktop.checks, reruns: regular.desktop.reruns }
    packageChecks('', 'stock', stock)
    packageChecks('Alt', 'parallel', current)
  }
  files.set('index.html', viewer(report))
  save(report, output)
  for (const key of ['historical', 'baseline', 'benchmark', 'pooled']) {
    const { n, median, p95, max, over20 } = report[key].total
    console.log(key, { n, median, p95, max, over20 })
  }
}

function save(report, output) {
  report.files = Object.fromEntries(Array.from(files, ([name, bytes]) => [name, hash(bytes)]))
  // Do all validation before writing any evidence. Leave unrelated files in place.
  files.set('summary.json', JSON.stringify(report, null, 2) + '\n')
  for (const [name, bytes] of files) {
    const destination = path.join(output, name)
    if (fs.existsSync(destination) && hash(fs.readFileSync(destination)) === hash(bytes)) continue
    fs.mkdirSync(path.dirname(destination), { recursive: true })
    fs.writeFileSync(destination, bytes)
  }
  console.log('Verified', files.size, 'files in', output)
}

module.exports = { files, hash, probe, load, summarize, cancellations, screenshots, localId, packageChecks, stats,
  chart, render, save }
if (require.main === module) main(process.argv.slice(2))
