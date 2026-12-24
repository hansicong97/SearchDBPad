'use strict'
// Synthetic HTTP replies in an actual WebView2 window. Never use saved endpoints.
const assert = require('node:assert/strict')
const fs = require('node:fs')
const http = require('node:http')
const path = require('node:path')
const { randomUUID } = require('node:crypto')
const { once } = require('node:events')
const { until, withWindow } = require('./window.cjs')
const { payload: sample } = require('../../native/probes/es8-readonly/case.json')

const run = path.resolve(__dirname, '../../.orca/live/native-engines-' + randomUUID().replaceAll('-', ''))
fs.mkdirSync(run, { recursive: true })
console.log('Native fixture evidence', run)
const data = { sku: '000777', status: 'failed', count: 3 }
const solrQuery = { q: 'sku:000777', fq: ['status:failed', 'count:[1 TO *]'], sort: 'count desc', start: 0, rows: 20 }
const replies = []
let fixture
const server = http.createServer(async (req, res) => {
  const current = fixture
  const { pathname, searchParams } = new URL(req.url, 'http://127.0.0.1')
  function send(body, status = 200) {
    res.writeHead(status, { 'Content-Type': 'application/json' })
    res.end(JSON.stringify(body))
  }
  if (req.method !== 'GET' && !(req.method === 'POST' && pathname === '/orders/_search')) {
    return send({}, 405)
  }
  if (pathname === '/') return send({ version: { number: current.version, distribution: 'opensearch' } })
  if (pathname === '/_cat/indices') return send([{ index: 'orders' }])
  if (pathname === '/solr/admin/info/system') return send({
    lucene: { 'solr-spec-version': current.version }, mode: current.core ? 'std' : 'solrcloud'
  })
  if (current.core && pathname === '/solr/admin/cores') return send({ status: { orders: { name: 'orders' } } })
  if (!current.core && pathname === '/solr/admin/collections') return send({ collections: ['orders'] })
  if (current.mode === 'noschema') return send({ error: 'hidden-field-data' }, 403)
  if (pathname === '/orders/_mapping') return send({
    orders: { mappings: { properties: { sku: { type: 'keyword' }, status: { type: 'keyword' }, count: { type: 'integer' } } } }
  })
  if (pathname === '/solr/orders/schema') return send({
    schema: { uniqueKey: 'sku', fields: [{ name: 'sku', type: 'string' }, { name: 'status', type: 'string' }, { name: 'count', type: 'pint' }] }
  })
  if (pathname !== '/solr/orders/select' && pathname !== '/orders/_search') return send({}, 404)
  let text = ''
  for await (const chunk of req) text += chunk
  current.queries.push(current.solr ? {
    q: searchParams.get('q'), fq: searchParams.getAll('fq'), sort: searchParams.get('sort'),
    start: searchParams.get('start'), rows: searchParams.get('rows')
  } : JSON.parse(text))
  if (current.mode === 'denied') return send({ error: 'hidden-fixture-data' }, 403)
  if (current.mode === 'hold') {
    current.arrived = true
    res.once('close', () => { current.disconnected = true })
    return
  }
  if (current.solr) return send({
    responseHeader: { QTime: 3, partialResults: current.core }, response: { docs: [data], numFound: 1 }
  })
  send({ took: 1, hits: { total: { value: 1, relation: current.relation },
    hits: [{ _index: 'orders', _id: '1', _source: data, sort: [3] }] } })
})

async function verify({ js, call, snap }) {
  const visible = selector => until(selector, () => js(s => !!document.querySelector(s)?.getClientRects().length, selector))
  const click = async selector => {
    await visible(selector)
    await js(s => document.querySelector(s).click(), selector)
  }
  const set = (selector, value) => js((s, v) => {
    const el = document.querySelector(s)
    el.value = v
    el.dispatchEvent(new Event(el.tagName === 'SELECT' ? 'change' : 'input', { bubbles: true }))
  }, selector, value)
  const state = s => visible('#state[data-state="' + s + '"]')
  const endpoint = 'http://127.0.0.1:' + server.address().port
  await call('Emulation.setDeviceMetricsOverride', { width: 1366, height: 768, deviceScaleFactor: 1, mobile: false })
  await visible('#editor')
  for (const [engine, version, kind, relation] of [
    ['opensearch', '1.3.0', '索引', 'eq'], ['opensearch', '2.14.0', '索引', 'gte'],
    ['solr', '8.11.2', 'Core', 'gte'], ['solr', '9.6.1', 'Collection', 'eq']
  ]) {
    const solr = engine === 'solr'
    fixture = { version, core: kind === 'Core', solr, relation, queries: [] }
    await click('#settings')
    await set('#engine', engine)
    await set('#url', endpoint + (solr ? '/solr' : ''))
    await set('#theme', solr ? 'dark' : 'light')
    await click('#connect')
    await click('#resources button[title="orders"]')
    await visible('#fields button[data-field="sku"]')
    assert.ok(await js((version, kind) => document.querySelector('.engine').innerText.includes(version)
      && document.querySelector('.catalog strong').innerText === kind, version, kind))
    await set('#field-search', 'sku')
    const text = JSON.stringify(solr ? solrQuery : sample.query, null, 2).replace('sku', 'FIELD')
    await set('#editor', text)
    await js(() => {
      const editor = document.getElementById('editor')
      const index = editor.value.indexOf('FIELD')
      editor.setSelectionRange(index, index + 5)
    })
    await click('#fields button[data-field="sku"]')
    assert.equal(await js(() => document.getElementById('editor').value), text.replace('FIELD', 'sku'))
    await set('#field-search', '')
    await click('#run:not(:disabled)')
    await state('success')
    assert.deepEqual(fixture.queries, [solr ? {...solrQuery, start: '0', rows: '20'} : sample.query])
    await click('#rows tr[data-index="0"]')
    await visible('.detail pre')
    assert.deepEqual(await js(() => JSON.parse(document.querySelector('.detail pre').innerText)), data)
    await snap('native-' + engine + '-' + version)
    await click('#json')
    await visible('.results pre.json')
    const result = await js(() => JSON.parse(document.querySelector('.results pre.json').innerText))
    assert.deepEqual([result.total, result.totalRelation, result.hits[0].id], [1, relation, solr ? '000777' : '1'])
    if (!solr) assert.deepEqual(result.hits[0].sortValues, [3])
    await click('#table')
    assert.equal(fixture.queries.length, 1)
    fixture.mode = 'denied'
    await click('#run')
    await state('error')
    assert.ok(await js(() => document.body.innerText.includes('资源权限') && !document.body.innerText.includes('hidden-fixture-data')))
    fixture.mode = 'noschema'
    await click('#resources button')
    await visible('#fields [role=alert]')
    assert.ok(await js(() => !document.body.innerText.includes('hidden-field-data')))
    fixture.mode = 'hold'
    await click('#run:not(:disabled)')
    await until('received query', () => fixture.arrived)
    await state('running')
    await js(() => document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true })))
    await state('cancelled')
    await until('client disconnected', () => fixture.disconnected)
    fixture.mode = 'ready'
    await click('#run:not(:disabled)')
    await state('success')
    assert.equal(fixture.queries.length, 4)
    replies.push({ engine, version, kind, fixture: true, fields: result.hits[0].fields, relation, query: fixture.queries[0],
      tableAndJsonSingleRequest: true, simulated403Redacted: true, queryAfterSchemaFailure: true,
      cancelledAndDisconnected: true, rerun: true })
    console.log('PASS', engine, version, kind, relation, 'field insertion, native request, single-response views, denial, missing schema, Esc disconnect and rerun')
  }
}

async function main() {
  server.listen(0, '127.0.0.1')
  await once(server, 'listening')
  await withWindow(run, 'fixtures', verify)
  fs.writeFileSync(path.join(run, 'native-fixtures.json'), JSON.stringify(replies, null, 2))
}
main().catch(error => { console.error(error); process.exitCode = 1 })
  .finally(() => { server.closeAllConnections(); server.close() })
