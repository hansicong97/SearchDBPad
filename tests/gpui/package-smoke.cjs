'use strict'

// node tests/gpui/package-smoke.cjs [--engines] [path\to\searchdbpad-gpui.exe]
// Default: ES 8.6.1. --engines: OpenSearch 2.14.0 and SolrCloud 9.6.1.
// Windows, PowerShell 7 and Node 22+. No ES installation or saved profile.
// Every native message targets the newly spawned app, never the foreground app.
const assert = require('node:assert/strict')
const { spawn, execFile } = require('node:child_process')
const { createHash } = require('node:crypto')
const { once } = require('node:events')
const fs = require('node:fs')
const http = require('node:http')
const path = require('node:path')
const { setTimeout: sleep } = require('node:timers/promises')
const { promisify } = require('node:util')

assert.equal(process.platform, 'win32')
const multi = process.argv.includes('--engines')
const args = process.argv.slice(2).filter(a => a !== '--engines')
assert.ok(args.length <= 1)
const executable = fs.realpathSync(args[0] || path.join(__dirname, '../../release/gpui-startup/searchdbpad-gpui.exe'))
assert.equal(path.basename(executable).toLowerCase(), 'searchdbpad-gpui.exe')
const binary = fs.readFileSync(executable)
assert.equal(binary.includes('SDBP_GP_DIR'), false, 'Use the normal release without the probe feature')
const root = path.resolve(__dirname, '../../.orca/gpui')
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
    executable: path.basename(executable), sha256, node: process.version, native: [], requests: []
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
    await drive(engine, endpoint, report, () => failure)
    if (failure) throw failure
    assert.equal(report.requests.length, routes.length)
    return report
  } finally {
    server.close()
    server.closeAllConnections()
  }
}

async function drive(engine, endpoint, report, error) {
  const env = { ...process.env }
  for (const key of Object.keys(env)) {
    if (/^SDBP_/i.test(key)) delete env[key]
  }
  const child = spawn(executable, [], { cwd: path.dirname(executable), env, stdio: 'ignore' })
  await once(child, 'spawn')
  const exited = once(child, 'exit')
  async function step(name, expectedRequests) {
    assert.equal(child.exitCode, null, 'App exited before ' + name)
    const { stdout } = await promisify(execFile)('pwsh.exe', [
      '-NoProfile', '-NonInteractive', '-File', path.join(__dirname, 'package-window.ps1'),
      '-AppPid', String(child.pid), '-Executable', executable, '-Step', name, '-OutputDir', dir,
      '-Endpoint', endpoint, '-Engine', engine
    ], { windowsHide: true, timeout: 30000 })
    if (name === 'Close') return
    const details = JSON.parse(stdout)
    report.native.push(details)
    const deadline = performance.now() + 9000
    while (!error() && report.requests.length < expectedRequests && performance.now() < deadline) {
      await sleep(40)
    }
    if (error()) throw error()
    assert.equal(report.requests.length, expectedRequests, 'Wrong HTTP request count after ' + name)
    console.log(engine, name, report.requests.at(-1))
    return details
  }
  try {
    await step('Connect', 2)
    await step('Select', 3)
    await step('Run', 4)
    const screen = await step('Results', 4)
    assert.deepEqual(screen.markers, orders.map(o => o._source.status), 'Unexpected status dot sequence')
    if (engine === 'solr') {
      // The fixture supplies no "id". A missing uniqueKey projection renders
      // four identical placeholders instead of differently sized SKUs.
      const [a, b, c, d] = screen.keyExtents
      assert.ok(c > a && a > b && b > d && d > 10, 'Unexpected Solr primary key column')
      report.returnedIds = skus
    } else {
      report.returnedIds = orders.map(o => o._id)
    }
  } finally {
    try {
      await step('Close')
      const code = await Promise.race([exited.then(([code]) => code), sleep(7000, 'timeout', { ref: false })])
      assert.equal(code, 0, 'Expected normal exit on WM_CLOSE')
      report.exitCode = code
    } finally {
      if (child.exitCode === null) child.kill()
    }
  }
}

async function main() {
  console.log('Package smoke directory', dir)
  const result = multi ? [await exercise('opensearch'), await exercise('solr')] : await exercise('elasticsearch')
  const file = multi ? 'package-engines.json' : 'package-smoke.json'
  fs.writeFileSync(path.join(dir, file), JSON.stringify(result, null, 2) + '\n')
  console.log('PASS uninstrumented release, simulated responses, rendered row markers and normal exit', file)
}
main().catch(error => { console.error(error); process.exitCode = 1 })
