'use strict'

// Node 22+, launched from gp.ps1 only. Test automation uses new, per-launch
// JSONL files. No listening socket or DevTools endpoint is needed in the app.
const assert = require('node:assert/strict')
const { spawn, execFile } = require('node:child_process')
const { createHash, randomUUID } = require('node:crypto')
const { once } = require('node:events')
const fs = require('node:fs')
const http = require('node:http')
const path = require('node:path')
const { setTimeout: sleep } = require('node:timers/promises')
const { promisify, isDeepStrictEqual } = require('node:util')
const { payload: sample } = require('../../native/probes/es8-readonly/case.json')
const { seedOrders } = require('../live/phase-two-ui.cjs')
const {
  SDBP_LIVE_DIR: dir, SDBP_LIVE_URL: base, SDBP_LIVE_ID: id,
  SDBP_GP_EXE: executable, SDBP_GP_MODE: mode
} = process.env

assert.match(id, /^sdbp-[a-f0-9]{32}$/)
assert.match(base, /^http:\/\/127\.0\.0\.1:\d+$/)
assert.equal(dir.toLowerCase(), path.resolve(__dirname, '../../.orca/live', id).toLowerCase())
assert.match(mode, /^(smoke|benchmark|desktop|compare|loaded|trace|stress|input|inputcheck|paired|crosscheck|cross)$/)
const input = mode === 'input' || mode === 'inputcheck'
assert.ok(path.isAbsolute(executable) && fs.statSync(executable).isFile())
const benchmark = mode === 'benchmark'
const begin = variant => ({
  variant, file: 'gp-' + variant + '.json',
  id, mode, node: process.version, app: path.basename(executable),
  engine: 'Elasticsearch 8.6.1', checks: [], launches: [],
  warmup: { queries: [], cancellations: [] }, queries: [], cancellations: [],
  query: [], cancel: [], cancelUi: [], cancelHttp: [], queryDriver: [], cancelDriver: [],
  serverTaskTermination: 'unmeasured'
})
let report = begin(mode)
const save = () => fs.writeFileSync(path.join(dir, report.file), JSON.stringify(report, null, 2) + '\n')
// On this Windows host Node's performance.timeOrigin can differ by almost
// 1 ms from Rust's SystemTime. Pair the shared performance counter with a
// precise UTC reading immediately before the launch series, outside timing.
const ticks = () => Number(process.hrtime.bigint()) / 1e6
const now = () => report.clock.utcMs + (ticks() - report.clock.qpcMs)
async function calibrate() {
  const { stdout } = await promisify(execFile)('pwsh.exe', ['-NoProfile', '-NonInteractive', '-Command', `
    $freq = [Diagnostics.Stopwatch]::Frequency
    $best = [long]::MaxValue
    for ($i = 0; $i -lt 200; $i++) {
      $a = [Diagnostics.Stopwatch]::GetTimestamp()
      $stamp = [DateTimeOffset]::UtcNow
      $b = [Diagnostics.Stopwatch]::GetTimestamp()
      if (($b - $a) -lt $best) {
        $best = $b - $a
        $qpc = ($a + $b) * 500 / $freq
        $utc = ($stamp - [DateTimeOffset]::UnixEpoch).TotalMilliseconds
      }
    }
    @{ qpcMs = $qpc; utcMs = $utc; bracketMs = $best * 1000 / $freq } | ConvertTo-Json -Compress
  `], { windowsHide: true, timeout: 30000 })
  report.clock = JSON.parse(stdout)
  assert.ok(Math.abs(now() - Date.now()) < 30, 'Performance counter clock mismatch')
}
const matchAll = { query: { match_all: {} }, size: 20 }
const orderBody = JSON.stringify({
  query: { bool: { filter: [
    { term: { status: 'failed' } }, { range: { created_at: { gte: 'now-1d' } } }
  ] } }, sort: [{ created_at: 'desc' }]
}, null, 2)

async function seed() {
  const identity = await (await fetch(base, { redirect: 'error' })).json()
  assert.equal(identity.cluster_name, id)
  assert.equal(identity.version.number, '8.6.1')
  await seedOrders(base, id, '8.6.1')
  async function put(route, body) {
    const res = await fetch(base + '/' + route, {
      method: 'PUT', redirect: 'error', headers: { 'content-type': 'application/json' }, body: JSON.stringify(body)
    })
    assert.ok(res.ok, 'Seed fixture ' + res.status)
  }
  for (const [i, key] of ['a', 'b', 'c'].entries()) {
    const name = 'sdbp-orders-' + key
    const properties = { sku: { type: 'keyword' }, status: { type: 'keyword' }, count: { type: 'integer' } }
    if (key === 'c') properties.only_on_c = { type: 'keyword' }
    await put(name, { settings: { number_of_shards: 1, number_of_replicas: 0 }, mappings: { properties } })
    await put(name + '/_doc/1?refresh=true', { sku: '000777', status: 'failed', count: i + 1 })
  }
}

function deadline(promise, label, ms = 15000) {
  let timer
  const limit = new Promise((_, reject) => {
    timer = setTimeout(() => reject(Error('Timeout ' + label)), ms)
  })
  return Promise.race([promise, limit]).finally(() => clearTimeout(timer))
}

// Deliberately wait until ES has replied before cancelling. The disconnect
// only tests the app-to-proxy socket. It says nothing about the ES task.
let gate, mappingGate, denied = false, large = false
let secondary, unexpectedAuth = false
const requests = []
function hold() {
  assert.ok(!gate && !mappingGate && !denied && !large)
  const arrived = Promise.withResolvers()
  const closed = Promise.withResolvers()
  const state = gate = { arrived, closed }
  return {
    release() {
      assert.ok(state.release, 'Wait for ES before releasing its response')
      state.release()
      state.release = undefined
    },
    get arrived() { return deadline(arrived.promise, 'ES response') },
    get closed() { return deadline(closed.promise, 'client HTTP disconnect', 5000) }
  }
}

// Desktop only. Pause one real Mapping reply after ES has finished it,
// independently of the POST counter and query cancellation measurements.
function holdMapping() {
  assert.equal(mode, 'desktop')
  assert.ok(!gate && !mappingGate && !denied && !large)
  const arrived = Promise.withResolvers()
  const finished = Promise.withResolvers()
  const state = mappingGate = { arrived, finished }
  return {
    get arrived() { return deadline(arrived.promise, 'ES Mapping response') },
    get aborted() { return !!state.aborted },
    release() {
      assert.ok(state.release, 'Wait for ES before releasing its Mapping')
      if (!state.aborted) state.release()
      state.release = undefined
      return deadline(finished.promise, 'Mapping response flush', 5000)
    }
  }
}

function largeResult() {
  const hits = Array.from({ length: 10000 }, (_, i) => ({
    _index: 'orders', _id: 'ROW-' + (i + 1), _source: {
      status: 'failed', amount: i + 1, channel: 'web', reason: 'timeout',
      user: { id: 'U-' + (10000 + i) }, tags: ['retry']
    }
  }))
  return { took: 0, hits: { total: { value: hits.length, relation: 'eq' }, hits } }
}

// Accept just the fixed synthetic query in the attended probe. Do not retain
// arbitrary text or forward any user-supplied bytes to Elasticsearch.
const region = 'user.profile.delivery.region'
const expectedInput = { query: { term: { [region]: '北京' } }, sort: [{ created_at: 'desc' }] }
function inputQuery(req, res) {
  requests.push({ path: req.url })
  let length = 0
  const chunks = []
  req.on('data', chunk => {
    length += chunk.length
    if (length <= 8192) chunks.push(chunk)
  })
  req.on('end', () => {
    let body
    if (length <= 8192) {
      try { body = JSON.parse(Buffer.concat(chunks).toString()) } catch {}
    }
    if (req.url !== '/orders/_search' || !isDeepStrictEqual(body, expectedInput)) {
      return res.writeHead(403).end()
    }
    const upstream = http.request(base + '/orders/_search', {
      method: 'POST', headers: { 'content-type': 'application/json' }
    }, response => {
      res.writeHead(response.statusCode, response.headers)
      response.pipe(res)
    })
    upstream.on('error', () => res.destroy())
    upstream.end(JSON.stringify(expectedInput))
  })
}
const proxy = http.createServer((req, res) => {
  if (req.headers.authorization) {
    unexpectedAuth = true
    req.resume()
    return res.writeHead(403).end()
  }
  const search = req.method === 'POST' && /^\/(sdbp-orders-[abc]|orders)\/_search$/.test(req.url)
  if (!search && !(req.method === 'GET' && (req.url === '/' || req.url === '/_cat/indices?format=json&h=index'
    || /^\/(sdbp-orders-[abc]|orders)\/_mapping$/.test(req.url)))) {
    req.resume()
    return res.writeHead(405).end()
  }
  if (input && search) return inputQuery(req, res)
  const held = search ? gate : req.url === '/sdbp-orders-c/_mapping' && mappingGate
  if (held && !search) {
    mappingGate = undefined
    res.once('finish', () => held.finished.resolve(now()))
    res.once('close', () => {
      if (!res.writableFinished) {
        held.aborted = true
        held.finished.resolve(now())
      }
    })
  }
  if (search) {
    gate = undefined
    const record = { path: req.url }
    requests.push(record)
    const chunks = []
    req.on('data', chunk => chunks.push(chunk))
    req.on('end', () => { record.body = Buffer.concat(chunks).toString() })
    if (denied || large) {
      req.resume()
      res.writeHead(denied ? 403 : 200, { 'content-type': 'application/json' })
      if (large) report.simulatedTenThousand = true
      return res.end(JSON.stringify(denied ? { status: 403, error: 'private-fixture' } : largeResult()))
    }
    if (held) res.once('close', () => held.closed.resolve(now()))
  }
  const upstream = http.request(base + req.url, { method: req.method, headers: req.headers }, response => {
    if (held) {
      const chunks = []
      response.on('data', b => chunks.push(b))
      response.once('end', () => {
        held.release = () => {
          res.writeHead(response.statusCode, response.headers)
          res.end(Buffer.concat(chunks))
        }
        held.arrived.resolve({ status: response.statusCode, at: now() })
      })
      return
    }
    res.writeHead(response.statusCode, response.headers)
    response.pipe(res)
  })
  upstream.on('error', () => res.destroy())
  req.pipe(upstream)
})

// A second origin with its own Basic challenge. The random test credential
// stays in memory and is never forwarded to Elasticsearch. Narrow the catalog
// at the ES route so the two workspaces cannot share a cached resource list.
async function secondOrigin() {
  const secret = randomUUID()
  const expected = 'Basic ' + Buffer.from('fixture:' + secret).toString('base64')
  const counts = { searches: 0, authorized: 0, rejected: 0, unexpected: 0 }
  let pending, reject = false
  const server = http.createServer((req, res) => {
    if (req.headers.authorization !== expected || reject) {
      if (!reject || req.headers.authorization !== expected) counts.unexpected++
      counts.rejected++
      req.resume()
      return res.writeHead(401).end()
    }
    counts.authorized++
    const route = req.url
    const search = req.method === 'POST' && route === '/orders/_search'
    const catalog = '/_cat/indices?format=json&h=index'
    if (!search && !(req.method === 'GET' && ['/', catalog, '/orders/_mapping'].includes(route))) {
      counts.unexpected++
      req.resume()
      return res.writeHead(405).end()
    }
    if (search) counts.searches++
    const held = pending?.route === route ? pending : null
    if (held) {
      pending = null
      res.once('close', () => {
        if (!res.writableFinished) held.closed.resolve(now())
      })
    }
    const url = route === catalog ? catalog.replace('indices?', 'indices/orders?') : route
    const upstream = http.request(base + url, {
      method: req.method, headers: search ? { 'content-type': 'application/json' } : {}
    }, response => {
      const chunks = []
      response.on('data', b => chunks.push(b))
      response.on('end', () => {
        const send = () => res.writeHead(response.statusCode, response.headers).end(Buffer.concat(chunks))
        if (held) {
          held.send = send
          held.arrived.resolve({ status: response.statusCode, at: now() })
        } else send()
      })
    })
    upstream.on('error', () => res.destroy())
    req.pipe(upstream)
  })
  server.listen(0, '127.0.0.1')
  await once(server, 'listening')
  assert.notEqual(server.address().port, proxy.address().port)
  return {
    configure(env) {
      env.SDBP_GP_SECOND_PORT = String(server.address().port)
      env.SDBP_GP_TEST_AUTH = secret
    },
    verify(files) {
      for (const file of files) {
        const data = fs.readFileSync(file)
        assert.ok(!data.includes(secret) && !data.includes(expected), 'Test credential retained')
      }
      assert.ok(!unexpectedAuth && !counts.unexpected)
    },
    counts,
    deny(value) { reject = value },
    hold(route = '/orders/_search') {
      assert.ok(!pending)
      const held = pending = { route, arrived: Promise.withResolvers(), closed: Promise.withResolvers() }
      return {
        get arrived() { return deadline(held.arrived.promise, 'second endpoint ' + route) },
        get closed() { return deadline(held.closed.promise, 'second endpoint disconnect', 5000) },
        release() { held.send() }
      }
    },
    close() { server.close(); server.closeAllConnections() }
  }
}

function checkRequest(before, target, expected) {
  assert.equal(requests.length, before + 1)
  assert.equal(requests[before].path, '/' + target + '/_search')
  assert.deepEqual(JSON.parse(requests[before].body), expected)
}

async function memory(pid) {
  const { stdout } = await promisify(execFile)('pwsh.exe', [
    '-NoProfile', '-NonInteractive', '-File', path.join(__dirname, 'web-memory.ps1'), '-RootPid', String(pid)
  ], { windowsHide: true, timeout: 120000 })
  const tree = JSON.parse(stdout)
  assert.ok(tree.processes.some(p => p.pid === pid))
  return tree
}

async function withWindow(pass, last, program = executable) {
  const folder = path.join(dir, 'gp-' + (mode === 'compare' ? report.variant + '-' : '') + pass)
  fs.mkdirSync(folder)
  const cmd = path.join(folder, 'cmd.jsonl')
  const events = path.join(folder, 'events.jsonl')
  for (const name of [cmd, events]) fs.writeFileSync(name, '', { flag: 'wx' })
  const url = 'http://127.0.0.1:' + proxy.address().port
  const env = { ...process.env, SDBP_GP_DIR: folder, SDBP_GP_URL: url }
  secondary?.configure(env)
  delete env.SDBP_GP_SERIAL_FONTS
  delete env.SDBP_GP_EAGER
  if (report.variant === 'control') {
    env.SDBP_GP_SERIAL_FONTS = '1'
    env.SDBP_GP_EAGER = '1'
  }
  if (report.variant === 'eager') env.SDBP_GP_EAGER = '1'
  report.disableDirectComposition = env.GPUI_DISABLE_DIRECT_COMPOSITION ?? null
  const log = fs.openSync(path.join(folder, 'app.log'), 'wx')
  const start = now()
  const child = spawn(program, [], {
    cwd: path.dirname(program), env, stdio: ['ignore', log, log]
  })
  fs.closeSync(log)
  const exit = once(child, 'exit')
  await once(child, 'spawn')
  const pending = []
  let offset = 0
  function send(action) {
    assert.equal(child.exitCode, null)
    const sent = now()
    fs.appendFileSync(cmd, JSON.stringify(action) + '\n')
    return sent
  }
  async function wait(event, ms = 15000) {
    const until = performance.now() + ms
    do {
      assert.equal(child.exitCode, null, 'App exited ' + child.exitCode + ' waiting for ' + event)
      // Only consume fully flushed UTF-8 lines, even if the producer splits a write.
      const data = fs.readFileSync(events).subarray(offset)
      const length = data.lastIndexOf(10) + 1
      if (length) {
        offset += length
        for (const line of data.subarray(0, length).toString().split('\n')) {
          if (line.trim()) pending.push(JSON.parse(line))
        }
      }
      const index = pending.findIndex(item => item.event === event || item.event === 'error')
      if (index >= 0) {
        const [item] = pending.splice(index, 1)
        assert.equal(item.event, event, item.message)
        return item
      }
      await sleep(4)
    } while (performance.now() < until)
    throw Error('Timeout waiting for ' + event + ', other events: ' + pending.map(e => e.event))
  }

  try {
    const frame = await wait('frame')
    const editor = await wait('editor')
    const ready = await wait('ready')
    assert.equal(editor.focused, true)
    assert.equal(ready.target, input ? 'orders' : 'sdbp-orders-a')
    assert.equal(ready.schema, true)
    const launch = {
      pass, pid: child.pid, start, frame, editor, ready,
      frameMs: frame.at - start, editorMs: editor.at - start, readyMs: ready.at - start, driverMs: now() - start
    }
    for (const ms of [launch.frameMs, launch.editorMs, launch.readyMs]) assert.ok(ms > 0 && Number.isFinite(ms))
    report.launches.push(launch)
    console.log('Launch', pass, 'frame, editor, ready ms', launch.frameMs, launch.editorMs, launch.readyMs)
    if (!last) return
    if (mode === 'input') {
      report.input = await require('./input-session.cjs')({ send, wait, sleep, searches: () => requests.length })
    } else if (mode === 'inputcheck') {
      report.input = await checkInputProbe(send, wait)
    } else if (mode === 'desktop') {
      report.desktop = await require('./desktop.cjs')({
        pid: child.pid, send, wait, dir, url, sleep, orderBody, searches: () => requests.length, hold, holdMapping, secondary,
        deny: value => { denied = value }, simulateLarge: value => { large = value }
      })
      secondary.verify([cmd, events, path.join(folder, 'app.log')])
    } else {
      await measure({ send, wait })
      save()
      if (benchmark || report.measureIdle) {
        console.log('Idle 60 s before process tree measurement')
        const idle = performance.now()
        await sleep(60000)
        while (performance.now() - idle < 60000) await sleep(1)
        report.idleMs = performance.now() - idle
        report.memory = await memory(child.pid)
        save()
      }
      await verify({ send, wait, program })
    }
  } finally {
    if (child.exitCode === null) {
      send({ action: 'quit' })
      try {
        await deadline(exit, 'normal exit', 5000)
      } catch (e) {
        child.kill()
        throw e
      }
    }
    assert.equal(child.exitCode, 0)
  }
}

async function checkInputProbe(send, wait) {
  const samples = []
  async function ui(op, text = '', index = 0) {
    send({ action: 'ui', op, text, index })
    const state = await wait('ui')
    assert.deepEqual(Object.keys(state).sort(), ['at','composing','event','input','matches','sequence','state','target'])
    samples.push(state)
    return state
  }
  const head = '{\n  "query": {\n    "term": { "user.profile.delivery.region": "'
  const tail = '" }\n  },\n  "sort": [{ "created_at": "desc" }]\n}'
  assert.equal((await ui('edit', head + tail)).input, 'empty')
  await ui('caret', '', head.length)
  for (let i = 0; i < 2; ++i) {
    assert.ok((await ui('preedit', 'beijing', head.length)).composing)
    assert.equal((await ui('commit', '北京')).input, 'expected')
    if (!i) {
      await ui('key', 'ctrl-z')
      assert.equal((await ui('state')).input, 'empty')
    }
  }
  assert.equal(requests.length, 0)
  send({ action: 'ui', op: 'key', text: 'ctrl-enter' })
  for (let i = 0; i < 20; ++i) {
    await sleep(100)
    if ((await ui('state')).matches) break
  }
  assert.equal(samples.at(-1).matches, true)
  assert.equal(requests.length, 1)
  return { status: 'passed', simulation: 'EntityInputHandler and GPUI keys only', samples }
}

async function measure({ send, wait }) {
  const count = mode === 'smoke' || mode === 'trace' ? 1 : 30
  const warmup = count > 1 ? 3 : 0
  const stress = mode === 'stress'
  for (let i = -warmup; i < count; i++) {
    const before = requests.length
    const sent = send({ action: 'run' })
    const result = await wait('success')
    const driver = now() - sent
    checkRequest(before, 'sdbp-orders-a', matchAll)
    assert.deepEqual([result.total, result.relation, result.hits.length], [1, 'eq', 1])
    assert.deepEqual(result.hits[0].fields, { sku: '000777', status: 'failed', count: 1 })
    assert.equal(result.hits[0].id, '1')
    assert.ok(result.ms > 0 && Number.isFinite(result.at))
    const row = { sent, frameAt: result.at, ms: result.ms, driver, timeline: result.timeline }
    if (i < 0) report.warmup.queries.push(row)
    else {
      report.queries.push(row)
      report.query.push(result.ms)
      report.queryDriver.push(driver)
    }
  }
  for (let i = -warmup; i < (stress ? 90 : count); i++) {
    const before = requests.length
    const response = hold()
    const group = stress ? ['immediate', 'threshold', 'loaded'][(i + 3) % 3]
      : mode === 'loaded' ? 'loaded' : 'immediate'
    const loaded = group === 'loaded'
    const started = send({ action: 'run', waitLoading: loaded })
    const upstream = await response.arrived
    assert.equal(upstream.status, 200)
    checkRequest(before, 'sdbp-orders-a', matchAll)
    const loading = loaded ? await wait('loading') : undefined
    if (loaded) assert.equal(loading.readonly, true)
    // Interleave three cancellation points. The deterministic schedule
    // straddles the 32ms loading timer. Preserve the observed delay as well.
    const delay = group === 'threshold' ? 23 + ((i + 3) * 7 % 19) : 0
    if (delay) await sleep(Math.max(0, delay - (now() - started)))
    const sent = send(loaded ? { action: 'ui', op: 'key', text: 'escape' } : { action: 'cancel' })
    const [result, closed] = await Promise.all([wait('cancelled'), response.closed])
    const driver = now() - sent
    assert.ok(closed >= sent, 'HTTP socket closed before cancel was sent')
    const httpMs = closed - (result.at - result.ms)
    assert.ok(result.ms > 0 && Number.isFinite(httpMs))
    const ms = Math.max(result.ms, httpMs)
    const row = { group, started, delay, elapsed: sent - started, upstreamAt: upstream.at, loading, sent, frameAt: result.at, closed, ui: result.ms, http: httpMs, ms, driver, timeline: result.timeline }
    if (i < 0) report.warmup.cancellations.push(row)
    else {
      report.cancellations.push(row)
      report.cancel.push(ms)
      report.cancelUi.push(result.ms)
      report.cancelHttp.push(httpMs)
      report.cancelDriver.push(driver)
    }
  }
  report.checks.push('ES 8.6.1: match_all size 20, one hit, held response, cancelled UI and client HTTP disconnect')
  const summary = values => {
    const sorted = [...values].sort((a, b) => a - b)
    const n = sorted.length
    return {
      n, median: (sorted[Math.floor((n - 1) / 2)] + sorted[Math.floor(n / 2)]) / 2,
      p95: sorted[Math.ceil(0.95 * n) - 1], max: sorted.at(-1)
    }
  }
  report.ms = {}
  for (const key of ['frameMs', 'editorMs', 'readyMs', 'driverMs']) {
    report.ms[key] = summary(report.launches.map(item => item[key]))
  }
  for (const key of ['query', 'cancel', 'cancelHttp', 'cancelUi', 'queryDriver', 'cancelDriver']) {
    report.ms[key] = summary(report[key])
  }
  if (stress) {
    report.groups = {}
    for (const group of ['immediate', 'threshold', 'loaded']) {
      const rows = report.cancellations.filter(row => row.group === group)
      assert.equal(rows.length, 30)
      report.groups[group] = {
        ...summary(rows.map(row => row.ms)), over20: rows.filter(row => row.ms > 20).length,
        loadingRendered: rows.filter(row => row.timeline.loadingRendered).length,
        driver: summary(rows.map(row => row.driver))
      }
    }
  }
  console.log(report.ms)
}

async function verify({ send, wait, program }) {
  async function run(target, query, event = 'success') {
    const before = requests.length
    send({ action: 'run', target, body: JSON.stringify(query, null, 2) })
    const result = await wait(event)
    checkRequest(before, target, query)
    return result
  }
  const n1 = await run(sample.resourceName, sample.query)
  // Paired runs alternate two feature levels in this process.
  const extended = /gpui-(?:rc2|replacement)/i.test(program)
  if (extended) assert.equal(n1.hits[0].index, sample.resourceName)
  const hits = extended ? n1.hits.map(({ id, fields, sortValues }) => ({ id, fields, sortValues })) : n1.hits
  assert.deepEqual([n1.total, n1.relation, hits], [1, 'eq', [
    { id: '1', fields: { sku: '000777', status: 'failed', count: 3 }, sortValues: [3] }
  ]])
  report.checks.push('ES 8.6.1: N1 probe ID, fields, sort, total and relation')
  denied = true
  const error = await run(sample.resourceName, sample.query, 'error')
  assert.ok(error.message && !JSON.stringify(error).includes('private-fixture'))
  denied = false
  report.checks.push('Simulated proxy HTTP 403: UI error and omitted response body')
  const empty = await run(sample.resourceName, { query: { match_none: {} } })
  assert.deepEqual([empty.total, empty.relation, empty.hits], [0, 'eq', []])
  report.checks.push('ES 8.6.1: match_none and recovery after simulated denial')
  const orders = await run('orders', JSON.parse(orderBody))
  assert.deepEqual([orders.total, orders.relation, orders.hits.length], [12, 'eq', 10])
  for (const [i, hit] of orders.hits.entries()) {
    assert.equal(hit.id, 'ORD-' + (20716 - i))
    assert.equal(hit.fields.status, 'failed')
    assert.deepEqual(hit.sortValues, [Date.parse(hit.fields.created_at)])
    assert.equal(hit.fields.user.profile.delivery.region, ['北京', '广州', '成都'][i % 3])
  }
  assert.equal(orders.hits[2].fields.reason, null)
  assert.ok(!Object.hasOwn(orders.hits[3].fields, 'reason'))
  assert.deepEqual(orders.hits[1].fields.tags, ['priority', 'retry'])
  report.checks.push('ES 8.6.1: 14 orders, 12 matches, 10 rows, IDs, dates, Chinese fields, arrays, null and missing')
  report.samples = { n1, error, empty, orders }
}

// Four blocks on one node, each build appears once in every launch
// position. Preserve the regular benchmarks, stress batches and old files.
async function paired() {
  const baseDir = path.resolve(__dirname, '../..')
  assert.ok(!process.env.GPUI_DISABLE_DIRECT_COMPOSITION && !process.env.SDBP_GP_SERIAL_DEVICE)
  const replacement = path.basename(path.dirname(executable)).toLowerCase() === 'gpui-rc2'
  const previous = replacement ? '8' : '7'
  const current = replacement ? 'Rc' : '8'
  const dirs = { 7: 'gpui-tabs', 8: 'gpui-connections', Rc: 'gpui-rc2' }
  const old = JSON.parse(fs.readFileSync(path.join(baseDir, 'release', dirs[previous], 'evidence/summary.json')))
  assert.equal(old.version, '0.5.0-preview.' + previous)
  const versions = {}
  for (const version of [previous, current]) {
    for (const kind of ['stock', 'parallel']) {
      const program = path.join(baseDir, '.orca', dirs[version],
        kind === 'stock' ? '' : 'parallel', 'searchdbpad-gpui-probe.exe')
      const sha256 = createHash('sha256').update(fs.readFileSync(program)).digest('hex')
      if (version === previous) assert.equal(sha256, old.variants[kind].sha256)
      versions[kind + version] = { program, sha256 }
    }
  }
  assert.equal(executable.toLowerCase(), versions['stock' + current].program.toLowerCase())
  const clock = report.clock
  const plan = require('./paired.cjs').map(label => label.replace(/[78]$/, v => v === '7' ? previous : current))
  for (const [position, label] of plan.entries()) {
    const { program, sha256 } = versions[label]
    const name = 'paired-' + (position + 1)
    report = { ...begin(name), label, sha256, clock }
    const before = requests.length
    await withWindow(position + 1, true, program)
    report.searchCount = requests.length - before
    report.complete = true
    save()
    console.log('PASS', name, label, 'query P95', report.ms.query.p95, 'cancel P95', report.ms.cancel.p95)
  }
}

// Compare both native variants on a single disposable node. Never start a
// second window while another build is being measured.
async function cross() {
  const compare = require('./cross.cjs')
  const clock = report.clock
  const pilot = mode === 'crosscheck'
  const plan = compare.order(pilot)
  assert.equal(executable.toLowerCase(), compare.program('stock').toLowerCase())
  assert.ok(!process.env.GPUI_DISABLE_DIRECT_COMPOSITION && !process.env.SDBP_GP_SERIAL_DEVICE)
  const versions = compare.versions()
  for (const [i, item] of plan.entries()) {
    const { variant, round, idle, name } = item
    console.log('Measuring', name)
    if (item.native) {
      const before = requests.length
      report = { ...begin(name), label: variant, clock, round, measureIdle: idle, sha256: versions[variant] }
      await withWindow(i + 1, true, compare.program(variant))
      report.searchCount = requests.length - before
      assert.equal(report.searchCount, 70)
      report.complete = true
      save()
    }
    console.log('PASS', name)
  }
  assert.deepEqual(compare.versions(), versions)
  compare.writeManifest(dir, { id, versions, pilot, plan })
}

async function main() {
  await seed()
  await calibrate()
  proxy.listen(0, '127.0.0.1')
  await once(proxy, 'listening')
  if (mode === 'paired') return paired()
  if (mode === 'cross' || mode === 'crosscheck') return cross()
  if (mode === 'desktop') secondary = await secondOrigin()
  const attempts = benchmark || mode === 'compare' || mode === 'trace' ? 5 : 1
  const clock = report.clock
  const series = mode === 'compare'
    ? ['control','candidate','eager'].map(name => ({ ...begin(name), clock }))
    : [report]
  for (let i = 1; i <= attempts; i++) {
    for (const item of i % 2 ? series : [...series].reverse()) {
      report = item
      const before = requests.length
      await withWindow(i, i === attempts)
      report.searchCount = (report.searchCount || 0) + requests.length - before
      if (i === attempts) {
        report.sha256 = createHash('sha256').update(fs.readFileSync(executable)).digest('hex')
        report.complete = true
        const attention = report.desktop?.attention.length || (input && report.input.status !== 'passed')
        console.log(attention ? 'CHECK' : 'PASS', report.variant, path.join(dir, report.file))
        if (input && attention) process.exitCode = 1
      }
      save()
    }
  }
}

main().catch(error => { console.error(error); process.exitCode = 1 })
  .finally(() => { secondary?.close(); proxy.close(); proxy.closeAllConnections() })
