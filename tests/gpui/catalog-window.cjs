'use strict'
// An explicitly simulated, read-only endpoint. Large synthetic names exercise
// the real GPUI lists, not the capacity or speed of any particular server.
const fs = require('node:fs')
const path = require('node:path')
const { createHash, randomUUID } = require('node:crypto')
const http = require('node:http')
const assert = require('node:assert/strict')
const { once } = require('node:events')
const { withFixtureWindow } = require('./fixture-window.cjs')
const root = path.resolve(__dirname, '../..')
const scratch = path.join(root, '.orca/gpui-rc2')
const probe = path.join(scratch, 'searchdbpad-gpui-probe.exe')
const run = path.join(scratch, 'catalog-' + randomUUID())
fs.mkdirSync(run)
fs.mkdirSync(path.join(run, 'gp-1'))
const sha = file => createHash('sha256').update(fs.readFileSync(file)).digest('hex')
const report = { ok: false, probeSha256: sha(probe), mode: 'Catalog', clicks: 0, screens: [],
  scope: 'Simulated ES 8 catalog and fields on loopback, real Win32 probe, no live backend', checks: [] }
const check = label => { report.checks.push(label); console.log('OK', label) }
const first = 'sdbp-orders-a'
const target = 'warehouse-2026-international-inventory-fulfillment-quick-test-last-123456789'
const fields = Object.fromEntries(Array.from({ length: 9996 }, (_, i) =>
  ['item_' + String(i).padStart(5, '0'), { type: 'keyword' }]))
fields.shipping = { properties: { destination: { properties: { address: {
  properties: { 北京分拣中心: { type: 'text' } }
} } } } }
const last = 'shipping.destination.address.北京分拣中心'
const catalog = Array.from({ length: 9998 }, (_, i) => ({ index: 'orders-' + String(i).padStart(5, '0') }))
catalog.push({ index: first }, { index: target })
const routes = new Map([
  ['/', { cluster_name: 'simulated-local', version: { number: '8.6.1' } }],
  ['/_cat/indices?format=json&h=index', catalog],
  ['/' + first + '/_mapping', { [first]: { mappings: { properties: fields } } }],
  ['/' + target + '/_mapping', { [target]: { mappings: { properties: fields } } }]
])
const requests = []
const server = http.createServer((req, res) => {
  requests.push(req.url)
  if (req.socket.remoteAddress !== '127.0.0.1' || req.headers.authorization || req.method !== 'GET' || !routes.has(req.url)) {
    res.writeHead(400).end()
    return
  }
  res.setHeader('Content-Type', 'application/json')
  res.end(JSON.stringify(routes.get(req.url)))
})

async function main() {
  server.listen(0, '127.0.0.1')
  await once(server, 'listening')
  const base = 'http://127.0.0.1:' + server.address().port
  process.env.SDBP_FIXTURE_MODE = 'Catalog'
  process.env.SDBP_FIXTURE_ENGINE = 'elasticsearch'
  await withFixtureWindow({ run, base, report, pass: 1 }, async w => {
    const { ui, click, read, hover, settle, input, key, shot } = w
    const rows = kind => Object.keys(read().studio.buttons).filter(name => name.startsWith(kind + '-row-'))
    assert.equal(read().catalog, 10000)
    assert.equal(read().fields.length, 10000)
    assert.ok(read().fields.includes(last))
    report.rows = { catalog: rows('catalog').length, schema: rows('schema').length }
    for (const n of Object.values(report.rows)) assert.ok(n >= 5 && n < 60)
    await shot('large')
    for (const name of ['catalog', 'schema']) {
      await hover(name + '-row-2', -5)
      await settle(() => !rows(name).includes(name + '-row-0'), 'viewport scroll ' + name, 2000)
    }
    check('10,000 resources and 10,000 mapping fields, only viewport rows laid out, independent wheel scrolling')
    await input({ resource: 'QuICK-TEST-Last' })
    assert.deepEqual(rows('catalog'), ['catalog-row-0'])
    await hover('catalog-row-0')
    await shot('name')
    await click('catalog-row-0')
    await settle((v, s) => s.target === target && s.editorFocus && s.fields.length === 10000)
    await key('ctrl-l')
    await settle(v => v.locatedTarget, 'selection')
    await key('enter')
    assert.equal(read().target, target)
    assert.ok(read().editorFocus)
    check('case-insensitive filtering after scroll, select and inspect the last long resource')
    await ui('edit', { text: '{}' })
    await ui('caret', { index: 1 })
    await ui('filter', { text: '北京分拣' })
    await settle((v,s) => s.fields.length === 1 && s.fields[0] === last)
    assert.deepEqual(rows('schema'), ['schema-row-0'])
    await hover('schema-row-0')
    await shot('field')
    await click('schema-row-0')
    await settle((v,s) => s.editorFocus && s.body === '{"' + last + '"}', 'insert field')
    await key('ctrl-z')
    assert.equal(read().body, '{}')
    await ui('filter', { text: 'KeYWoRD' })
    await settle((v,s) => s.fields.length === 9996)
    assert.ok(rows('schema').length < 60)
    check('recursive Chinese field filtering, actual row click, undo, type filtering')
    assert.deepEqual(requests, [...routes.keys()])
  })
  assert.equal(sha(probe), report.probeSha256)
  report.verifiedAt = new Date().toISOString()
  const out = path.join(root, 'release/gpui-rc2/evidence/catalog')
  fs.mkdirSync(out, { recursive: true })
  for (const screen of report.screens) {
    const f = screen.name + '.png'
    fs.copyFileSync(path.join(run, f), path.join(out, f))
    screen.sha256 = sha(path.join(out, f))
  }
  report.ok = true
  fs.writeFileSync(path.join(out, 'report.json'), JSON.stringify(report, null, 2))
}
console.log(run)
main().catch(e => { console.error(e.stack); process.exitCode = 1 }).finally(() => {
  server.closeAllConnections()
  server.close()
})
