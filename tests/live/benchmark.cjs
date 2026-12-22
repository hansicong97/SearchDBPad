// Windows local comparison only. The launcher supplies an empty profile and
// the loopback node created by run-local-es.ps1. Both builds use the same
// Electron runtime, offscreen viewport, test data, proxy and visible actions.
'use strict'
const { app } = require('electron')
const assert = require('node:assert/strict')
const http = require('node:http')
const fs = require('node:fs')
const path = require('node:path')
const { setTimeout: delay } = require('node:timers/promises')
const { SDBP_LIVE_ID: id, SDBP_LIVE_URL: base, SDBP_BENCH: label, SDBP_START: start } = process.env
assert.match(id, /^sdbp-[a-f0-9]{32}$/)
assert.match(base, /^http:\/\/127\.0\.0\.1:\d+$/)
assert.match(label, /^(v041|current)-[1-5]$/)
const run = path.resolve(__dirname, '../../.orca/live', id)
const profile = path.join(run, label)
assert.equal(app.getPath('userData').toLowerCase(), profile.toLowerCase())
app.setPath('userData', profile)
app.setPath('sessionData', profile)
const target = 'sdbp-orders-a'
const reports = { label, query: [], cancel: [], cancelHttp: [], cancelUi: [], cancelFrame: [] }
let held

// A real ES search is forwarded on every run. Hold only the response for
// cancellation, and require a client disconnect before the delay expires.
async function setup() {
  const proxy = http.createServer((req, res) => {
    const gate = req.url.endsWith('/_search') ? held : null
    const upstream = http.request(base + req.url, { method: req.method, headers: req.headers }, response => {
      if (gate) {
        response.resume()
        gate.arrived()
        const limit = setTimeout(() => gate.failed(new Error('Client did not abort HTTP request')), 3000)
        res.once('close', () => {
          clearTimeout(limit)
          gate.closed()
        })
        return
      }
      res.writeHead(response.statusCode, response.headers)
      response.pipe(res)
    })
    upstream.on('error', () => res.destroy())
    req.pipe(upstream)
  })
  await new Promise(resolve => proxy.listen(0, '127.0.0.1', resolve))
  const connection = {
    id: 'bench', name: 'BenchES', engineType: 'elasticsearch', authType: 'none', folderId: null,
    url: 'http://127.0.0.1:' + proxy.address().port,
    createdAt: '2026-01-01T00:00:00.000Z', updatedAt: '2026-01-01T00:00:00.000Z'
  }
  fs.writeFileSync(path.join(profile, 'connections.json'), JSON.stringify({ connections: [connection], folders: [] }), { flag: 'wx' })
}

async function measure(win) {
  const wc = win.webContents
  const js = (fn, ...args) => wc.executeJavaScript('(' + fn.toString() + ')(...' + JSON.stringify(args) + ')', true)
  const ready = await js(async target => {
    const next = () => new Promise(resolve => requestAnimationFrame(resolve))
    const until = async (selector, text) => {
      const limit = performance.now() + 10000
      while (performance.now() < limit) {
        const el = [...document.querySelectorAll(selector)].find(el =>
          el.getClientRects().length && (!text || el.textContent.trim() === text))
        if (el) return el
        await next()
      }
      throw Error('Missing ' + selector)
    }
    ;(await until('span', 'BenchES')).click()
    ;(await until('.ant-table-row td span, .ant-table-row td', target)).click()
    ;(await until('[role=tab]', '查询')).click()
    await until('.monaco-editor .view-lines')
    const editor = await until('.monaco-editor textarea')
    editor.focus()
    await next()
    return document.activeElement === editor && !editor.disabled && !editor.readOnly
  }, target)
  assert.ok(ready, 'Editor did not accept focus')
  reports.launch = Date.now() - Number(start)
  if (label.endsWith('-5')) {
    // Reset the previous result before timing. Timing ends on a frame with
    // the hit content and the enabled Run button, not on HTTP completion.
    const action = (mode, value) => js(async (mode, value) => {
      const next = () => new Promise(resolve => requestAnimationFrame(resolve))
      const button = () => [...document.querySelectorAll('button')].find(b =>
        b.textContent.replace(/\s/g, '') === '执行查询' && b.getClientRects().length)
      const input = document.querySelector('input[placeholder="目标索引"]')
      const hasResult = () => /1 hits|本次返回 1 条/.test(document.body.innerText)
      const change = val => {
        Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(input, val)
        input.dispatchEvent(new Event('input', { bubbles: true }))
      }
      if (mode === 'prepare') {
        change('sdbp-orders-b')
        change(value)
        await next()
        if (input.value !== value || button().disabled || hasResult()) throw Error('Not reset')
        return
      }
      const start = performance.now()
      if (mode === 'cancel') change('sdbp-orders-b')
      else button().click()
      if (mode === 'start') return
      while (performance.now() - start < 10000) {
        await next()
        if (button().disabled || button().classList.contains('ant-btn-loading')) continue
        if (mode === 'cancel' || (hasResult() && document.body.innerText.includes('000777'))) {
          return performance.now() - start
        }
      }
      throw Error('Result or cancelled state not visible')
    }, mode, value)
    for (let i = -3; i < 30; i++) {
      await action('prepare', target)
      const elapsed = await action('query')
      if (i >= 0) reports.query.push(elapsed)
    }
    for (let i = -3; i < 30; i++) {
      await action('prepare', target)
      const gate = {}
      const arrived = new Promise(resolve => { gate.arrived = resolve })
      const closed = new Promise((resolve, reject) => { gate.closed = resolve; gate.failed = reject })
      held = gate
      await action('start')
      await arrived
      held = null
      // Both builds support cancellation by changing the target. The
      // current build's Stop button is covered by the separate UI suite.
      const start = performance.now()
      const [{ ui, frame }, http] = await Promise.all([
        action('cancel').then(frame => ({ ui: performance.now() - start, frame })),
        closed.then(() => performance.now() - start)
      ])
      if (i >= 0) {
        reports.cancel.push(Math.max(ui, http))
        reports.cancelHttp.push(http)
        reports.cancelUi.push(ui)
        reports.cancelFrame.push(frame)
      }
    }
    await action('prepare', target)
    for (const key of ['query', 'cancel', 'cancelHttp', 'cancelUi', 'cancelFrame']) {
      const sorted = [...reports[key]].sort((a, b) => a - b)
      console.log(label, key, 'p50 / p95 (ms)', ((sorted[14] + sorted[15]) / 2).toFixed(2), sorted[28].toFixed(2))
    }
    if (!process.argv.includes('--latency-only')) {
      console.log('Completed 30 query and 30 cancellation measurements, sampling after 60 s idle')
      await delay(60000)
      reports.memory = app.getAppMetrics().map(({ type, memory }) => ({
        type, workingSetKiB: memory.workingSetSize, privateKiB: memory.privateBytes
      }))
    }
  }
  console.log(label, 'launch ms', reports.launch, 'samples', reports.query.length, reports.cancel.length)
  fs.writeFileSync(path.join(run, label + '.json'), JSON.stringify(reports))
  app.exit(0)
}

function failed(error) {
  console.error(error)
  app.exit(1)
}
app.once('browser-window-created', (_event, win) => {
  win.setSkipTaskbar(true)
  win.setFocusable(false)
  win.setPosition(-12000, -12000)
  win.setContentSize(1366, 768)
  win.webContents.setBackgroundThrottling(false)
  win.webContents.once('did-finish-load', () => measure(win).catch(failed))
})
setup().then(() => {
  if (label.startsWith('v041-')) require('../../.orca/bench/v041/dist/main/index.js')
  else require('../../dist/main/index.js')
}).catch(failed)
