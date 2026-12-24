'use strict'
// node 22+. Started only by run-local-es.ps1 -Mode nativeui.
const assert = require('node:assert/strict')
const fs = require('node:fs')
const path = require('node:path')
const http = require('node:http')
const { setTimeout: wait } = require('node:timers/promises')
const { until, withWindow } = require('./window.cjs')
const { payload: sample } = require('../../native/probes/es8-readonly/case.json')
const { seedOrders } = require('../live/phase-two-ui.cjs')
const { SDBP_LIVE_DIR: dir, SDBP_LIVE_URL: base, SDBP_LIVE_ID: id } = process.env
assert.match(id, /^sdbp-[a-f0-9]{32}$/)
assert.match(base, /^http:\/\/127\.0\.0\.1:\d+$/)
assert.equal(dir.toLowerCase(), path.resolve(__dirname, '../../.orca/live', id).toLowerCase())
const report = { checks: [], launch: [], query: [], cancel: [], cancelUi: [], cancelHttp: [], memory: [] }
function passed(msg) {
  report.checks.push(msg)
  console.log('PASS', msg)
}

let gate, deny = false, searches = 0
const proxy = http.createServer((req, res) => {
  const search = req.url.includes('/_search')
  const held = search && gate
  if (search) searches++
  if (deny && search) {
    req.resume()
    res.writeHead(403, { 'content-type': 'application/json' })
    return res.end('{"error":"private-fixture","status":403}')
  }
  const upstream = http.request(base + req.url, { method: req.method, headers: req.headers }, response => {
    if (held) {
      response.resume()
      res.once('close', () => { held.closed = performance.now() })
      held.arrived = true
      return
    }
    res.writeHead(response.statusCode, response.headers)
    response.pipe(res)
  })
  upstream.on('error', () => res.destroy())
  req.pipe(upstream)
})

async function seed() {
  const identity = await (await fetch(base, { redirect: 'error' })).json()
  assert.equal(identity.cluster_name, id)
  assert.equal(identity.version.number, '8.6.1')
  await seedOrders(base, id, '8.6.1')
  async function put(route, body) {
    const resp = await fetch(base + '/' + route, {
      method: 'PUT', redirect: 'error', headers: { 'content-type': 'application/json' }, body: JSON.stringify(body)
    })
    assert.ok(resp.ok, 'Seed fixture ' + resp.status)
  }
  for (const [i, key] of ['a', 'b', 'c'].entries()) {
    const name = 'sdbp-orders-' + key
    const properties = { sku: {type: 'keyword'}, status: {type: 'keyword'}, count: {type: 'integer'} }
    if (key === 'c') properties.only_on_c = { type: 'keyword' }
    await put(name, {settings: {number_of_shards: 1, number_of_replicas: 0}, mappings: {properties}})
    await put(name + '/_doc/1?refresh=true', {sku: '000777', status: 'failed', count: i + 1})
  }
}

async function measure({ call, js, snap, start, memory }, last) {
  const visible = s => until(s, () => js(s => !!document.querySelector(s)?.getClientRects().length, s))
  const click = async s => { await visible(s); await js(s => document.querySelector(s).click(), s) }
  const set = (s, value) => js((s, v) => {
    const el = document.querySelector(s)
    el.value = v
    el.dispatchEvent(new Event(el.tagName === 'SELECT' ? 'change' : 'input', { bubbles: true }))
  }, s, value)
  const resource = name => click('#resources button[title="' + name + '"]')
  const state = status => visible('#state[data-state="' + status + '"]')
  const viewport = (width, height, scale) => call('Emulation.setDeviceMetricsOverride',
    { width: Math.round(width / scale), height: Math.round(height / scale), deviceScaleFactor: scale, mobile: false })
  await viewport(1366, 768, 1)
  await visible('#editor')
  if (last && process.env.SDBP_NATIVE_BENCH !== '1') await snap('native-offline')
  const endpoint = 'http://127.0.0.1:' + proxy.address().port
  await set('#url', endpoint)
  await click('#connect')
  await resource('sdbp-orders-a')
  await visible('#run:not(:disabled)')
  const ready = await js(async () => {
    const editor = document.querySelector('#editor')
    editor.focus()
    await new Promise(resolve => requestAnimationFrame(resolve))
    return document.activeElement === editor && !editor.disabled && !editor.readOnly
  })
  assert.ok(ready)
  report.launch.push(Date.now() - start)
  console.log('Launch ms', report.launch.at(-1))
  if (!last) return

  const action = mode => js(async mode => {
    const frame = () => new Promise(resolve => requestAnimationFrame(resolve))
    const before = performance.now()
    if (mode === 'cancel') document.querySelector('#stop').click()
    else document.querySelector('#run').click()
    if (mode === 'start') return
    do {
      await frame()
      const status = document.querySelector('#state').dataset.state
      if (status === 'error') throw Error('Failed ' + mode)
      if (!document.querySelector('#run:not(:disabled)')) continue
      if (mode === 'cancel' ? status === 'cancelled'
        : status === 'success' && document.querySelector('#rows')?.innerText.includes('000777')) {
        return performance.now() - before
      }
    } while (performance.now() - before < 10000)
    throw Error('Timeout ' + mode)
  }, mode)
  const bench = process.env.SDBP_NATIVE_BENCH === '1'
  for (let i = bench ? -3 : 0; i < (bench ? 30 : 1); i++) {
    const before = searches
    const time = await action('query')
    assert.equal(searches, before + 1)
    if (i >= 0) report.query.push(time)
  }
  for (let i = bench ? -3 : 0; i < (bench ? 30 : 1); i++) {
    const held = gate = {}
    await action('start')
    await until('proxy response', () => held.arrived)
    gate = undefined
    const t = performance.now()
    await action('cancel')
    const ui = performance.now() - t
    await until('client HTTP closed', () => held.closed, 3000)
    if (i >= 0) {
      report.cancelHttp.push(held.closed - t)
      report.cancelUi.push(ui)
      report.cancel.push(Math.max(ui, held.closed - t))
    }
  }
  passed('ES 8 hot query, Stop, real HTTP disconnect and loading cleared')
  if (bench) {
    console.log('Idle 60 seconds before full process tree sample')
    await wait(60000)
    fs.writeFileSync(path.join(dir, 'native-latency.json'), JSON.stringify(report, null, 2))
    report.memory = await memory()
    fs.writeFileSync(path.join(dir, 'native-bench.json'), JSON.stringify(report, null, 2))
  }
  await resource(sample.resourceName)
  await visible('#fields button[data-field="only_on_c"]')
  await set('#editor', JSON.stringify(sample.query, null, 2))
  await click('#run')
  await state('success')
  const count = searches
  await click('#json')
  await visible('.results pre.json')
  const result = await js(() => JSON.parse(document.querySelector('pre.json').textContent))
  assert.deepEqual([result.total, result.totalRelation, result.resourceName], [1, 'eq', sample.resourceName])
  assert.deepEqual(result.hits[0], { id: '1', fields: {sku:'000777', status:'failed', count:3}, sortValues:[3] })
  await snap('native-json')
  await click('#table')
  await click('#rows tr[data-index="0"]')
  await visible('.detail pre')
  assert.equal(searches, count)
  passed('N1 sorted sample, ID, source, sort, exact total, table, normalized JSON and expanded document')
  deny = true
  await click('#run')
  await state('error')
  assert.equal(await js(() => document.body.innerText.includes('private-fixture')), false)
  await snap('native-denied')
  deny = false
  await set('#editor', '{"query":{"match_none":{}}}')
  await click('#run')
  await state('success')
  assert.ok(await js(() => document.querySelector('.count').innerText.includes('0') && !document.querySelector('#rows')))
  passed('Simulated HTTP 403 redaction and empty ES result')
  await resource('orders')
  await set('#field-search', 'status')
  await visible('#fields button[data-field="status"]')
  const body = '{"query": {"bool": {"filter": [\n  {"term": {FIELD: "failed"}},\n  {"range": {"created_at": {"gte": "now-1d"}}}\n]}},\n"sort": [{"created_at": "desc"}]}'
  await set('#editor', body)
  await js(() => {
    const e = document.querySelector('#editor')
    const start = e.value.indexOf('FIELD')
    e.setSelectionRange(start, start + 5)
  })
  await click('#fields button[data-field="status"]')
  await set('#field-search', '')
  assert.equal(await js(() => document.querySelector('#editor').value), body.replace('FIELD','"status"'))
  await js(() => document.querySelector('#editor').dispatchEvent(new KeyboardEvent('keydown',
    { key: 'Enter', ctrlKey: true, bubbles: true })))
  await state('success')
  assert.equal(await js(() => document.querySelectorAll('#rows tr[data-index]').length), 10)
  assert.ok(await js(() => document.querySelector('.count').innerText.includes('12')))
  for (const [w, h, s] of [[1366,768,1],[1920,1080,1],[1920,1080,1.5],[1366,768,1.5]]) {
    await set('#theme', s === 1 ? 'light' : 'dark')
    await viewport(w, h, s)
    await wait(100)
    if (w/s < 1040 && await js(() => document.querySelector('#toggle-fields').ariaPressed === 'true')) await click('#toggle-fields')
    assert.ok(await js(() => ['#target','#run','#editor','#rows tr[data-index] button'].every(selector => {
      const el = document.querySelector(selector)
      const r = el.getBoundingClientRect()
      return r.width > 0 && r.height > 0 && el.contains(document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2))
    })))
    await snap('native-' + w + 'x' + h + '-' + s * 100)
  }
  passed('Order filter, schema search and insertion, Ctrl+Enter, two sizes, light/dark, 100%/150% emulated viewports')
}

async function main() {
  await seed()
  await new Promise(resolve => proxy.listen(0, '127.0.0.1', resolve))
  const attempts = process.env.SDBP_NATIVE_BENCH === '1' ? 5 : 1
  for (let n = 1; n <= attempts; n++) {
    await withWindow(dir, n, app => measure(app, n === attempts))
  }
  fs.writeFileSync(path.join(dir, 'native-window.json'), JSON.stringify(report, null, 2))
}
main().catch(err => { console.error(err); process.exitCode = 1 })
  .finally(() => { proxy.closeAllConnections(); proxy.close() })
