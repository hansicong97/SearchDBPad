// Entry point for run-local-es.ps1. Run only against that script's freshly
// allocated loopback node. No renderer imports, test globals or app hooks.
'use strict'
const { app } = require('electron')
const assert = require('node:assert/strict')
const fs = require('node:fs')
const path = require('node:path')
const http = require('node:http')
const { setTimeout: delay } = require('node:timers/promises')
const { SDBP_LIVE_URL: url, SDBP_LIVE_ID: id, SDBP_LIVE_MODE: mode } = process.env
assert.match(id, /^sdbp-[a-f0-9]{32}$/)
assert.match(url, /^http:\/\/127\.0\.0\.1:\d+$/)
const run = path.resolve(__dirname, '../../.orca/live', id)
const profile = path.join(run, mode === 'unreadable' ? 'profile-unreadable' : 'profile')
assert.equal(path.resolve(app.getPath('userData')).toLowerCase(), profile.toLowerCase())
app.setPath('userData', profile)
app.setPath('sessionData', profile)
const resources = ['sdbp-orders-a', 'sdbp-orders-b', 'sdbp-orders-c']
const checks = []
function passed(label) {
  checks.push(label)
  console.log('PASS', label)
}

async function seed() {
  const identity = await (await fetch(url)).json()
  assert.equal(identity.cluster_name, id)
  const version = identity.version.number
  const docType = version.startsWith('6.') ? 'doc' : '_doc'
  for (const [offset, name] of resources.entries()) {
    const properties = { sku: { type: 'keyword' }, status: { type: 'keyword' }, count: { type: 'integer' } }
    if (offset === 2) properties.only_on_c = { type: 'keyword' }
    const mappings = version.startsWith('6.') ? { doc: { properties } } : { properties }
    const settings = { number_of_shards: 1, number_of_replicas: 0 }
    const create = await fetch(url + '/' + name, { method: 'PUT', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ settings, mappings }) })
    assert.ok(create.ok, 'create fixture ' + create.status)
    const document = { sku: '000777', status: 'failed', count: offset + 1 }
    const write = await fetch(url + '/' + name + '/' + docType + '/1?refresh=true', {
      method: 'PUT', headers: { 'content-type': 'application/json' }, body: JSON.stringify(document)
    })
    assert.ok(write.ok, 'write fixture ' + write.status)
  }
  passed('verified isolated cluster and seeded three indices')
  return version
}

async function compareNative(ok, version, connectionId, listed) {
  assert.match(version, /^8\./)
  const { execFile } = require('node:child_process')
  const { promisify } = require('node:util')
  const base = path.resolve(__dirname, '../../native/probes/es8-readonly')
  const { payload } = require('../../native/probes/es8-readonly/case.json')
  const request = { ...payload, connectionId }
  const { stdout } = await promisify(execFile)(path.join(base, 'target/debug/es8-readonly.exe'),
    [new URL(url).port, id, connectionId], { windowsHide: true, timeout: 45000, maxBuffer: 2 * 1024 * 1024 })
  const native = JSON.parse(stdout)
  const schema = await ok('searchEngine.schema', { connectionId, resourceName: request.resourceName })
  const result = await ok('searchEngine.query', request)
  assert.equal(native.version, version)
  assert.deepEqual(native.resources, listed.resources.map(r => r.name).filter(name => resources.includes(name)).sort())
  const byName = (a, b) => a.name.localeCompare(b.name)
  assert.deepEqual(native.fields.sort(byName), schema.fields.map(({ name, type }) => ({ name, type })).sort(byName))
  assert.deepEqual(native.query, request.query)
  assert.equal(native.reply.version, 1)
  assert.equal(native.reply.kind, 'queryResult')
  const { took, ...normalized } = native.reply.payload
  assert.ok(Number.isFinite(took) && took >= 0)
  assert.deepEqual(normalized, {
    connectionId, resourceName: result.resourceName, requestSeq: result.requestSeq,
    total: result.total, totalRelation: result.totalRelation,
    hits: result.hits.map(({ id, fields, sortValues }) => ({ id, fields, sortValues }))
  })
  assert.equal(normalized.hits[0].fields.count, 3)
  assert.deepEqual(normalized.hits[0].sortValues, [3])
  fs.writeFileSync(path.join(run, 'native.json'), JSON.stringify(native, null, 2))
  passed('real Rust / TS agreement on ES 8 version, catalog, mapping, request, hit, sort and total relation')
}

// The UI pass delays one real response and simulates an explicit 403 so the
// spinner and stop/error interactions remain deterministic on a fast machine.
let fault = ''
async function startProxy() {
  const proxy = http.createServer((req, res) => {
    const search = req.url.includes('/_search')
    const action = search ? fault : ''
    if (action === 'forbidden') {
      res.writeHead(403, { 'content-type': 'application/json' })
      return res.end('{"error":"fixture access denied","status":403}')
    }
    const upstream = http.request(url + req.url, { method: req.method, headers: req.headers }, result => {
      const send = () => {
        if (res.destroyed) return result.resume()
        res.writeHead(result.statusCode, result.headers)
        result.pipe(res)
      }
      if (action === 'slow') setTimeout(send, 2500)
      else send()
    })
    upstream.on('error', () => res.destroy())
    req.pipe(upstream)
  })
  await new Promise(resolve => proxy.listen(0, '127.0.0.1', resolve))
  return 'http://127.0.0.1:' + proxy.address().port
}

async function verify(win) {
  const wc = win.webContents
  const js = (fn, ...args) => wc.executeJavaScript('(' + fn.toString() + ')(...' + JSON.stringify(args) + ')', true)
  const call = (method, arg) => js((method, arg) => {
    const [group, name] = method.split('.')
    return window.searchApi[group][name](arg)
  }, method, arg)
  async function ok(method, arg) {
    const response = await call(method, arg)
    assert.ok(response.success, method + ' ' + response.error?.code + ' ' + response.error?.message)
    return response.data
  }
  const snap = async label => {
    wc.invalidate()
    await delay(120)
    const data = await wc.capturePage(undefined, { stayHidden: true, stayAwake: true })
    fs.writeFileSync(path.join(run, label + '.png'), data.toPNG())
  }
  try {
    if (mode === 'auth') {
      const version = await require('./workbench-auth.cjs')({
        wc, js, ok, call, snap, delay, passed, resources, url, id, profile
      })
      fs.writeFileSync(path.join(run, 'passed.json'), JSON.stringify({ version, checks }, null, 2))
      app.exit(0)
      return
    }
    if (mode === 'unreadable') {
      const broken = path.join(profile, 'query-workbench.json')
      const original = '{"schemaVersion":999,"keep":"future-test-profile"}'
      fs.writeFileSync(broken, original, { flag: 'wx' })
      const saved = await ok('connections.create', {
        name: '未识别工作台', engineType: 'elasticsearch', url, authType: 'none', folderId: null
      })
      await require('./workbench-ui.cjs')({ win, js, ok, snap, delay, passed, resources, connectionId: saved.id, unreadable: true })
      assert.equal(fs.readFileSync(broken, 'utf8'), original)
      passed('newer file remained byte-for-byte intact after editing and querying')
      fs.writeFileSync(path.join(run, 'unreadable.json'), JSON.stringify(checks))
      app.exit(0)
      return
    }
    if (mode === 'restart') {
      const [saved] = await ok('connections.list')
      assert.ok(saved)
      await ok('connections.update', { ...saved, url })
      await require('./workbench-ui.cjs')({ win, js, ok, snap, delay, passed, resources, connectionId: saved.id, restart: true })
      fs.writeFileSync(path.join(run, 'restart.json'), JSON.stringify(checks))
      app.exit(0)
      return
    }
    const version = await seed()
    assert.equal(await js(() => typeof window.require), 'undefined')
    assert.equal((await ok('connections.list')).length, 0)
    const input = { name: '本地 ES ' + version, engineType: 'elasticsearch', url, authType: 'none', folderId: null }
    await ok('connections.test', input)
    const connection = await ok('connections.create', input)
    const connectionId = connection.id
    const { engineType, capabilities } = await ok('searchEngine.capabilities', connectionId)
    assert.equal(engineType, 'elasticsearch')
    assert.ok(capabilities.dslQuery)
    const listed = await ok('searchEngine.resources', connectionId)
    for (const name of resources) assert.ok(listed.resources.some(r => r.name === name))
    const scope = { connectionId, resourceName: resources[0] }
    const schema = await ok('searchEngine.schema', scope)
    assert.ok(schema.fields.some(f => f.name === 'sku' && f.type === 'keyword'))
    passed('production Electron preload, engine detection, resources and schema ' + version)
    if (process.env.SDBP_NATIVE_PROBE === '1') await compareNative(ok, version, connectionId, listed)
    const context = { ...scope, queryLanguage: 'elasticsearch-dsl' }
    const filter = { ...context, source: 'dsl' }
    const query = { ...context, query: { query: { term: { sku: '000777' } } }, requestSeq: 800, history: { record: true, source: 'dsl' } }
    const first = await ok('searchEngine.query', query)
    assert.equal(first.total, 1)
    assert.equal(first.hits[0].id, '1')
    assert.equal(first.hits[0].fields.count, 1)
    assert.equal((await ok('queryHistory.list', filter))[0].queryOmitted, true)
    assert.equal(JSON.stringify(await ok('queryHistory.list', filter)).includes('000777'), false)
    const prefs = { connectionId, persistDrafts: true, history: 'full' }
    await ok('queryWorkbench.configure', prefs)
    const targetName = resources[2]
    const draft = { ...context, kind: 'dsl' }
    const dsl = '{\n  "query": {"match_all": {}}\n}'
    const editors = [
      { id: 'tab-first', title: '历史订单', targetName, dsl, active: true },
      { id: 'incomplete', title: '未完成', targetName, dsl: '{\r\n\t"sku": 9007199254740993,', active: false },
      { id: 'closed', title: '临时订单', targetName, dsl: '{}', active: false }
    ]
    await ok('queryWorkbench.save', { ...draft, editors })
    const restored = (await ok('queryWorkbench.load', draft)).drafts
    assert.equal(restored[0].targetName, targetName)
    assert.equal(restored[0].dsl, dsl)
    const targetQuery = { ...query, requestSeq: 801, resourceName: targetName, query: JSON.parse(dsl), history: { ...query.history, dsl } }
    const targetResult = await ok('searchEngine.query', targetQuery)
    assert.equal(targetResult.hits[0].fields.count, 3)
    const targetHistory = await ok('queryHistory.list', { ...filter, resourceName: targetName })
    assert.equal(targetHistory[0].dsl, dsl)
    assert.equal(targetHistory[0].status, 'success')
    assert.equal((await ok('queryHistory.list', filter)).length, 1)
    passed('summary privacy, multiline draft, alternate target, query and full replay')
    const empty = await ok('searchEngine.query', { ...query, requestSeq: 802, query: { query: { match_none: {} } } })
    assert.equal(empty.total, 0)
    const failed = await call('searchEngine.query', { ...query, requestSeq: 803, query: { query: { invalid_test_query: {} } } })
    assert.equal(failed.success, false)
    const [pending, cancel] = await js(async request => {
      const api = window.searchApi.searchEngine
      return Promise.all([api.query(request), api.cancel({
        connectionId: request.connectionId, resourceName: request.resourceName, requestSeq: request.requestSeq
      })])
    }, { ...query, requestSeq: 804 })
    assert.equal(cancel.data?.cancelled, true)
    assert.equal(pending.error?.code, 'cancelled')
    const rows = await ok('queryHistory.list', filter)
    assert.deepEqual(rows.slice(0, 3).map(row => row.status), ['cancelled', 'failed', 'success'])
    assert.equal(rows[2].total, 0)
    await ok('queryHistory.clear', { ...filter, ids: rows.map(row => row.id) })
    assert.equal((await ok('queryHistory.list', filter)).length, 0)
    assert.equal((await ok('queryHistory.list', { ...filter, resourceName: targetName })).length, 1)
    passed('empty, real invalid-query response, client cancellation and scoped removal')
    if (mode === 'ui') {
      const proxy = await startProxy()
      await ok('connections.update', { ...input, id: connectionId, url: proxy })
      await require('./workbench-ui.cjs')({ win, js, ok, snap, delay, passed, resources, connectionId, setFault: value => { fault = value } })
    }
    fs.writeFileSync(path.join(run, 'passed.json'), JSON.stringify({ version, checks }, null, 2))
    if (mode === 'ui') win.close()
    else app.exit(0)
  } catch (error) {
    console.error(error)
    await snap('failure').catch(() => {})
    app.exit(1)
  }
}
app.once('browser-window-created', (_event, win) => {
  win.setSkipTaskbar(true)
  // Exercise the actual production window off-screen without taking focus.
  win.setFocusable(false)
  win.setPosition(-12000, -12000)
  win.webContents.setBackgroundThrottling(false)
  win.webContents.once('did-finish-load', () => { void verify(win) })
})
require('./load-build.cjs')
