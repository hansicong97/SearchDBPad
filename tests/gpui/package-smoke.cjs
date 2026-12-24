'use strict'

// node tests/gpui/package-smoke.cjs [--engines] [path\to\searchdbpad-gpui.exe]
// Default: ES 8.6.1. --engines: OpenSearch 2.14.0 and SolrCloud 9.6.1.
// Windows, PowerShell 7 and Node 22+. No ES installation or saved profile.
// Every native message targets the newly spawned app, never the foreground app.
const assert = require('node:assert/strict')
const { drive, checkRows } = require('./package-driver.cjs')
const { createHash } = require('node:crypto')
const { once } = require('node:events')
const fs = require('node:fs')
const http = require('node:http')
const path = require('node:path')

assert.equal(process.platform, 'win32')
const multi = process.argv.includes('--engines')
const scale = process.argv.find(a=>a.startsWith('--layout='))
const args = process.argv.slice(2).filter(a => a !== '--engines' && a !== scale)
let layout
if (scale) {
  const match = /^--layout=(96|144)x(1366|1920)$/.exec(scale)
  assert.ok(match && args.length===1)
  layout = { dpi:Number(match[1]), width:Number(match[2]), height:match[2]==='1366'?768:1080 }
}
assert.ok(args.length <= 1)
const executable = fs.realpathSync(args[0] || path.join(__dirname, '../../release/gpui-rc2/searchdbpad-gpui.exe'))
assert.equal(path.basename(executable).toLowerCase(), 'searchdbpad-gpui.exe')
const binary = fs.readFileSync(executable)
assert.equal(binary.includes('SDBP_GP_DIR'), false, 'Use the normal release without the probe feature')
assert.equal(binary.includes('SDBP_GP_TEST_AUTH'), false)
const release = path.relative(path.resolve(__dirname, '../../release'), executable)
const historical = /^gpui-(?:startup|cancel)[\\/]/i.test(release)
const layoutRoot = path.resolve(__dirname,'../../.orca/gpui-rc2/layout/searchdbpad-gpui.exe')
assert.equal(binary.includes('SDBP_TEST_LAYOUT_DPI'),Boolean(layout))
if(layout) assert.equal(executable,layoutRoot)
const replacement = Boolean(layout) || /^gpui-rc2[\\/]/i.test(release)
const checkConnections = replacement || /^gpui-connections[\\/]/i.test(release)
const checkTabs = checkConnections || /^gpui-tabs[\\/]/i.test(release)
const root = path.resolve(__dirname, '../../.orca', replacement ? 'gpui-rc2' : historical ? 'gpui' : checkConnections ? 'gpui-connections' : 'gpui-tabs')
fs.mkdirSync(root, { recursive: true })
const dir = fs.mkdtempSync(path.join(root, 'package-'))
const sha256 = createHash('sha256').update(binary).digest('hex')
const versions = { elasticsearch: '8.6.1', opensearch: '2.14.0', solr: '9.6.1' }
const skus = ['000777', '0022', '000000011', '003']

const orders = ['failed', 'paid', 'failed', 'paid'].map((status, i) => ({
  _index: 'orders', _id: 'ORD-' + (20716 - i), _source: {
    status, created_at: '2026-12-23T08:0' + (8 - i) + ':00Z',
    channel: ['web', 'ios', 'android', 'web'][i],
    amount: [128.5, 79, 313.8, 44][i], reason: ['timeout', null, 'declined', null][i],
    tags: i % 2 ? [] : ['retry']
  }
}))
const properties = {
  status: { type: 'keyword' }, created_at: { type: 'date' }, channel: { type: 'keyword' },
  amount: { type: 'double' }, reason: { type: 'keyword' }, tags: { type: 'keyword' }
}
function fixture(engine) {
  const number = versions[engine]
  if (engine === 'solr') {
    const fields = Object.keys(properties).map(name => ({
      name, type: ({ created_at: 'pdate', amount: 'pdouble' })[name] || 'string'
    }))
    fields.push({ name: 'sku', type: 'string' })
    const docs = orders.map((o, i) => ({ ...o._source, sku: skus[i] }))
    return [
      ['GET /solr/admin/info/system?wt=json', { mode: 'solrcloud', lucene: { 'solr-spec-version': number } }],
      ['GET /solr/admin/collections?action=LIST&wt=json', { collections: ['orders'] }],
      ['GET /solr/orders/schema?wt=json', { schema: { uniqueKey: 'sku', fields } }],
      ['GET /solr/orders/select', { responseHeader: { QTime: 3 }, response: { numFound: docs.length, docs } }]
    ]
  }
  const os = engine === 'opensearch'
  const version = os ? { number, distribution: 'opensearch' } : { number }
  const total = { value: orders.length, relation: os ? 'gte' : 'eq' }
  return [
    ['GET /', { cluster_name: 'local-gpui-fixture', version }],
    ['GET /_cat/indices?format=json&h=index', [{ index: 'orders' }]],
    ['GET /orders/_mapping', { orders: { mappings: { properties } } }],
    ['POST /orders/_search', { took: 1, hits: { total, hits: orders } }]
  ]
}

async function exercise(engine) {
  const solr = engine === 'solr'
  const routes = fixture(engine)
  const report = {
    fixture: 'Simulated ' + engine + ' ' + versions[engine] + ' on loopback, no live server',
    engine, version: versions[engine], resourceKind: solr ? 'collection' : 'index',
    executable: path.basename(executable), sha256, layout, node: process.version, native: [], requests: []
  }
  let failure
  const server = http.createServer(async (req, res) => {
    try {
      const select = solr && report.requests.length === 3
      const route = req.method + ' ' + req.url
      const [expected, response] = routes[report.requests.length] || []
      assert.equal(select ? route.split('?')[0] : route, expected)
      assert.equal(req.headers.authorization, undefined)
      let body = ''
      for await (const part of req) {
        assert.ok(body.length + part.length < 4096)
        body += part.toString()
      }
      if (req.method === 'POST') {
        report.query = JSON.parse(body)
        assert.deepEqual(report.query, { query: { match_all: {} }, size: 20 })
      } else {
        assert.equal(body, '')
      }
      if (select) {
        const params = new URL(req.url, 'http://127.0.0.1').searchParams
        assert.deepEqual([...params].sort(), [['q', '*:*'], ['rows', '20'], ['start', '0'], ['wt', 'json']])
        report.query = Object.fromEntries(params)
        report.uniqueKey = routes[2][1].schema.uniqueKey
      }
      report.requests.push(route)
      res.writeHead(200, { 'content-type': 'application/json' })
      res.end(JSON.stringify(response))
    } catch (error) {
      failure = error
      res.writeHead(400).end()
    }
  })
  try {
    server.listen(0, '127.0.0.1')
    await once(server, 'listening')
    const endpoint = 'http://127.0.0.1:' + server.address().port + (solr ? '/solr' : '')
    const screen = await drive({ executable, dir, engine, endpoint, report, error: () => failure, checkTabs, checkConnections, layout })
    const rows = orders.map((o,i) => ({ id: solr ? skus[i] : o._id, status: o._source.status }))
    checkRows(screen, rows, { checkTabs, checkConnections, checkKeys:solr })
    report.returnedIds = rows.map(row => row.id)
    if (failure) throw failure
    assert.equal(report.requests.length, routes.length)
    return report
  } finally {
    server.close()
    server.closeAllConnections()
  }
}

async function main() {
  console.log('Package smoke directory', dir)
  const result = multi ? [await exercise('opensearch'), await exercise('solr')] : await exercise('elasticsearch')
  const file = multi ? 'package-engines.json' : 'package-smoke.json'
  fs.writeFileSync(path.join(dir, file), JSON.stringify(result, null, 2) + '\n')
  console.log('PASS',layout?'simulated layout':'uninstrumented release', 'simulated responses, rendered row markers and normal exit', file)
}
main().catch(error => { console.error(error); process.exitCode = 1 })
