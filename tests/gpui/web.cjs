'use strict'
// Invoked by web.ps1 after the disposable ES node passes its identity check.
const fs = require('node:fs')
const path = require('node:path')
const http = require('node:http')
const assert = require('node:assert/strict')
const { setTimeout: wait } = require('node:timers/promises')
const { seedOrders } = require('../live/phase-two-ui.cjs')
const { withApp } = require('./web-window.cjs')
const { SDBP_LIVE_ID: id, SDBP_LIVE_DIR: dir, SDBP_LIVE_URL: base } = process.env
const smoke = process.env.SDBP_WEB_SMOKE === '1'
const target = 'sdbp-orders-a'
const orders = require('../../release/phase2-preview/evidence/orders.json')
const defaultBody = { query: { match_all: {} }, size: 20 }
assert.match(id, /^sdbp-[a-f0-9]{32}$/)
assert.equal(dir.toLowerCase(), path.resolve(__dirname, '../../.orca/live', id).toLowerCase())
assert.match(base, /^http:\/\/127\.0\.0\.1:\d+$/)

let gate, searches = 0, body, route
const proxy = http.createServer((req, res) => {
  const search = req.url.includes('/_search')
  const held = search && gate
  if (search) {
    searches++
    route = req.url
    const parts = []
    req.on('data', chunk => parts.push(chunk))
    req.on('end', () => { body = Buffer.concat(parts).toString() })
  }
  const upstream = http.request(base + req.url, { method: req.method, headers: req.headers }, response => {
    if (held) {
      response.resume()
      res.once('close', () => { held.closed = performance.now() })
      held.arrived = response.statusCode
    } else {
      res.writeHead(response.statusCode, response.headers)
      response.pipe(res)
    }
  })
  upstream.on('error', () => res.destroy())
  req.pipe(upstream)
})

async function seed() {
  await seedOrders(base, id, '8.6.1')
  const put = async (route, body) => {
    const response = await fetch(base + '/' + route, { method: 'PUT', redirect: 'error',
      headers: { 'content-type': 'application/json' }, body: JSON.stringify(body) })
    assert.ok(response.ok)
  }
  for (const [i, name] of ['sdbp-orders-a', 'sdbp-orders-b', 'sdbp-orders-c'].entries()) {
    const properties = { sku: { type: 'keyword' }, status: { type: 'keyword' }, count: { type: 'integer' } }
    if (i === 2) properties.only_on_c = { type: 'keyword' }
    await put(name, { settings: { number_of_shards: 1, number_of_replicas: 0 }, mappings: { properties } })
    await put(name + '/_doc/1?refresh=true', { sku: '000777', status: 'failed', count: i + 1 })
  }
}

// Executed in each app's renderer. Clock is translated to the host's spawn
// timestamp. FP/FCP are browser paint metrics, not a physical display sample.
async function ready(electron, endpoint, target, start) {
  const ms = () => performance.timeOrigin + performance.now() - start
  const frame = () => new Promise(resolve => requestAnimationFrame(resolve))
  async function until(selector, test = () => true) {
    const deadline = performance.now() + 10000
    do {
      const el = [...document.querySelectorAll(selector)].find(e => !e.disabled && e.getClientRects().length && test(e))
      if (el) return el
      await frame()
    } while (performance.now() < deadline)
    throw Error('Missing ' + selector)
  }
  const input = async selector => {
    const editor = await until(selector)
    editor.focus()
    if (editor !== document.activeElement || editor.readOnly) throw Error('No editor focus')
    return ms()
  }
  const scriptMs = ms()
  let observedFrameMs
  requestAnimationFrame(() => requestAnimationFrame(() => { observedFrameMs = ms() }))
  let editorMs, connectMs
  if (electron) {
    const saved = await until('span', el => el.innerText.trim() === 'BenchES')
    connectMs = ms()
    saved.click()
  } else {
    editorMs = await input('#editor')
    const url = await until('#url')
    url.value = endpoint
    url.dispatchEvent(new Event('input', { bubbles: true }))
    connectMs = ms()
    document.querySelector('#connect').click()
  }
  const tree = electron ? '.resource-list' : '#resources'
  const resource = await until(tree + ' button[title="' + target + '"]')
  const selectMs = ms()
  resource.click()
  const button = await until(electron ? '.query-outlet .ant-btn-primary' : '#run')
  const enabledMs = ms()
  if (electron) {
    await until('.monaco-editor .view-lines')
    editorMs = await input('.monaco-editor textarea')
  }
  await frame()
  const selected = electron ? document.querySelector('.query-outlet input').value : document.querySelector('#target').innerText
  if (selected !== target || button.disabled) throw Error('Wrong or disabled target')
  const queryableMs = ms()
  // The paint timing entries are dispatched asynchronously by Chromium.
  // Wait only after taking every launch timestamp.
  await new Promise(resolve => setTimeout(resolve, 500))
  const paint = name => {
    const event = performance.getEntriesByName(name, 'paint')[0]
    return event ? performance.timeOrigin + event.startTime - start : null
  }
  return { firstPaintMs: paint('first-paint'), firstContentfulPaintMs: paint('first-contentful-paint'),
    scriptMs, observedFrameMs, connectMs, selectMs, enabledMs, editorMs, queryableMs, width: innerWidth, height: innerHeight,
    dpr: devicePixelRatio, visibility: document.visibilityState }
}

async function action(electron, op, expected) {
  const run = () => document.querySelector(electron ? '.query-outlet .ant-btn-primary' : '#run')
  const stop = () => document.querySelector(electron ? '.query-outlet button[title^="停止"]' : '#stop')
  const frame = () => new Promise(resolve => requestAnimationFrame(resolve))
  const button = op === 'cancel' ? stop() : run()
  if (!button || button.disabled) throw Error('Unavailable ' + op)
  const before = performance.now()
  button.click()
  if (op === 'start') return
  do {
    await frame()
    const state = document.querySelector('#state')?.dataset.state
    if (state === 'error') throw Error('Search failed')
    const enabled = run()
    if (!enabled || enabled.disabled || enabled.classList.contains('ant-btn-loading') || stop()) continue
    if (op === 'cancel') {
      if (electron || state === 'cancelled') return { frame: performance.now() - before, click: performance.timeOrigin + before }
    } else {
      const rows = document.querySelector(electron ? '.result-grid tbody' : '#rows')
      if (rows?.innerText.includes(expected) && (electron || state === 'success')) return performance.now() - before
    }
  } while (performance.now() - before < 10000)
  throw Error('Timeout ' + op)
}

async function verifyOrders({ js, call, screenshot, electron }) {
  await js(async electron => {
    const tree = electron ? '.resource-list' : '#resources'
    const old = document.querySelector('.monaco-editor textarea')
    document.querySelector(tree + ' button[title="orders"]').click()
    for (let i = 0; i < 240; i++) {
      await new Promise(resolve => requestAnimationFrame(resolve))
      const editor = document.querySelector(electron ? '.monaco-editor textarea' : '#editor')
      const name = electron ? document.querySelector('.query-outlet input')?.value : document.querySelector('#target').innerText
      if (name === 'orders' && editor && old !== editor) {
        editor.focus()
        return
      }
    }
    throw Error('Missing orders editor')
  }, electron)
  if (electron) {
    await wait(400)
    await js(() => {
      const input = document.querySelector('.monaco-editor textarea')
      input.focus()
      if (document.activeElement !== input) throw Error('Monaco lost focus')
    })
    for (const type of ['rawKeyDown', 'keyUp']) await call('Input.dispatchKeyEvent',
      { type, key: 'a', code: 'KeyA', windowsVirtualKeyCode: 65, modifiers: 2 })
  }
  await js((electron, value) => {
    if (electron) {
      const clipboardData = new DataTransfer()
      clipboardData.setData('text/plain', value)
      document.activeElement.dispatchEvent(new ClipboardEvent('paste', { bubbles: true, cancelable: true, clipboardData }))
    } else {
      document.activeElement.value = value
      document.activeElement.dispatchEvent(new Event('input', { bubbles: true }))
    }
  }, electron, JSON.stringify(orders, null, 2))
  await wait(300)
  const before = searches
  await js(action, electron, 'query', 'ORD-20716')
  assert.equal(route, '/orders/_search')
  assert.deepEqual(JSON.parse(body), orders)
  await wait(200)
  await screenshot('orders')
  const result = await js(async electron => {
    const btn = electron ? [...document.querySelectorAll('.result-toolbar button')].find(b => b.innerText === 'JSON')
      : document.querySelector('#json')
    btn.click()
    await new Promise(resolve => requestAnimationFrame(resolve))
    const raw = JSON.parse(document.querySelector(electron ? '.result-json' : '.results pre.json').textContent)
    return electron
      ? { total: raw.hits.total.value, relation: raw.hits.total.relation, ids: raw.hits.hits.map(h => h._id) }
      : { total: raw.total, relation: raw.totalRelation, ids: raw.hits.map(h => h.id) }
  }, electron)
  assert.deepEqual(result, { total: 12, relation: 'eq', ids: Array.from({ length: 10 }, (_, i) => 'ORD-' + (20716 - i)) })
  assert.equal(searches, before + 1)
  return result
}

async function awaitProxy(held, field) {
  const limit = performance.now() + 3000
  while (!held[field] && performance.now() < limit) await wait(2)
  assert.ok(held[field], 'Proxy timeout ' + field)
}

async function benchmark(app) {
  const { js, electron, memory } = app
  const warmups = smoke ? 1 : 3
  const count = smoke ? 2 : 30
  // Estimate host minus renderer clock offset using the shortest CDP RTT.
  let clock
  for (let i = 0; i < 12; i++) {
    const before = performance.now()
    const stamp = await js(() => performance.timeOrigin + performance.now())
    const after = performance.now()
    if (!clock || after - before < clock.roundtripMs) {
      clock = { offsetMs: performance.timeOrigin + (before + after) / 2 - stamp, roundtripMs: after - before }
    }
  }
  const samples = { query: [], queryDriver: [], cancel: [], cancelDriver: [], cancelUi: [], cancelHttp: [],
    cancelUiDriver: [], cancelHttpDriver: [] }
  const warm = { query: [], cancel: [] }
  for (let i = -warmups; i < count; i++) {
    const before = searches
    const t = performance.now()
    const duration = await js(action, electron, 'query', '000777')
    if (i >= 0) samples.queryDriver.push(performance.now() - t)
    assert.equal(searches, before + 1)
    assert.equal(route, '/' + target + '/_search')
    assert.deepEqual(JSON.parse(body), defaultBody)
    ;(i < 0 ? warm : samples).query.push(duration)
  }
  for (let i = -warmups; i < count; i++) {
    const held = gate = {}
    const before = searches
    await js(action, electron, 'start')
    await awaitProxy(held, 'arrived')
    assert.equal(held.arrived, 200)
    assert.equal(searches, before + 1)
    assert.equal(route, '/' + target + '/_search')
    assert.deepEqual(JSON.parse(body), defaultBody)
    gate = undefined
    const t = performance.now()
    const {frame, click} = await js(action, electron, 'cancel')
    const ui = performance.now() - t
    await awaitProxy(held, 'closed')
    const http = held.closed - t
    const fromClick = performance.timeOrigin + held.closed - click - clock.offsetMs
    assert.ok(http > 0)
    ;(i < 0 ? warm : samples).cancel.push(Math.max(frame, fromClick))
    if (i >= 0) {
      samples.cancelDriver.push(Math.max(ui, http))
      samples.cancelHttp.push(fromClick)
      samples.cancelUi.push(frame)
      samples.cancelHttpDriver.push(http)
      samples.cancelUiDriver.push(ui)
    }
  }
  const idleMs = smoke ? 100 : 60000
  console.log('Completed', count, 'measurements plus', warmups, 'warmups each, idle ms', idleMs)
  await wait(idleMs)
  const usage = await memory()
  return { target, defaultBody, clock, warm, samples, idleMs, usage, orders: await verifyOrders(app) }
}

function summary(report) {
  const stats = values => {
    if (values.some(v => v === null)) return null
    const sorted = [...values].sort((a, b) => a - b)
    const n = sorted.length
    const median = (sorted[Math.floor(n / 2)] + sorted[Math.floor((n - 1) / 2)]) / 2
    return { median, p95: sorted[Math.ceil(n * 0.95) - 1] }
  }
  const out = {}
  for (const key of Object.keys(report.launch[0]).filter(key => key.endsWith('Ms'))) {
    out[key] = stats(report.launch.map(p => p[key]))
  }
  for (const [key, values] of Object.entries(report.samples)) out[key] = stats(values)
  return out
}

async function main() {
  await seed()
  await new Promise(resolve => proxy.listen(0, '127.0.0.1', resolve))
  const endpoint = 'http://127.0.0.1:' + proxy.address().port
  const results = {}
  const attempts = smoke ? 1 : 5
  for (let i = 1; i <= attempts; i++) {
    for (const engine of i % 2 ? ['electron', 'tauri'] : ['tauri', 'electron']) {
      const report = results[engine] ??= { engine, version: '0.5.0-preview.2', node: process.version, id, smoke, launch: [] }
      await withApp(dir, endpoint, engine, i, async app => {
        const data = await app.js(ready, app.electron, endpoint, target, app.start)
        report.launch.push({ attachedMs: app.attachedMs, ...data, gpu: await app.gpu() })
        console.log(engine, i, JSON.stringify(data), report.launch.at(-1).gpu.glRenderer)
        if (i === attempts) {
          Object.assign(report, await benchmark(app))
          report.summaryMs = summary(report)
          console.log(engine, JSON.stringify(report.summaryMs), JSON.stringify(report.usage.totals))
        }
        fs.writeFileSync(path.join(dir, engine + '.json'), JSON.stringify(report, null, 2))
      })
    }
  }
  console.log('PASS', dir)
}
main().catch(e => { console.error(e); process.exitCode = 1 })
  .finally(() => { proxy.closeAllConnections(); proxy.close() })
