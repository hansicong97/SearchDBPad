// Protocol fixtures in a real Electron window. These loopback responses do
// not establish compatibility with a running Solr or OpenSearch installation.
'use strict'
const { app } = require('electron')
const fs = require('node:fs')
const path = require('node:path')
const http = require('node:http')
const { once } = require('node:events')
const { execFile } = require('node:child_process')
const { promisify } = require('node:util')
const { setTimeout: delay } = require('node:timers/promises')
const assert = require('node:assert/strict')
const profile = path.resolve(app.getPath('userData'))
const run = path.dirname(profile)
assert.equal(path.basename(profile), 'profile')
assert.equal(path.dirname(run).toLowerCase(), path.resolve(__dirname, '../../.orca/live').toLowerCase())
assert.match(path.basename(run), /^engines-[a-f0-9]{32}$/)
app.setPath('userData', profile)
app.setPath('sessionData', profile)

const data = { sku: '000777', status: 'failed', count: 3 }
const routes = []
const solrSelects = []
const checks = []
let failDetect = false
const server = http.createServer(async (req, res) => {
  const u = new URL(req.url, 'http://127.0.0.1')
  const { pathname: p } = u
  routes.push(req.method + ' ' + p)
  function send(body, code = 200) {
    res.writeHead(code, { 'Content-Type': 'application/json' })
    res.end(JSON.stringify(body))
  }
  if (req.method !== 'GET' && !(req.method === 'POST' && p === '/orders/_search')) {
    return send({ error: 'No mutation endpoint in this test' }, 405)
  }
  if (p === '/solr/admin/info/system') return send({ lucene: { 'solr-spec-version': '9.6.1' }, mode: 'solrcloud' })
  if (p === '/solr/admin/collections') return send({ collections: ['orders'] })
  if (p === '/solr/orders/schema') return send({ schema: { uniqueKey: 'sku', fields: [{ name: 'sku', type: 'string' }] } })
  if (p === '/solr/orders/select') {
    solrSelects.push({ q: u.searchParams.get('q'), fq: u.searchParams.getAll('fq'), sort: u.searchParams.get('sort') })
    return send({ responseHeader: { QTime: 3 }, response: { docs: [data], numFound: 1 } })
  }
  if (p === '/') {
    if (failDetect) return send({ error: 'Test service unavailable' }, 503)
    return send({ cluster_name: 'Local fixture', version: { number: '2.14.0', distribution: 'opensearch' } })
  }
  if (p === '/_cluster/health') return send({ cluster_name: 'Local fixture', status: 'green', number_of_nodes: 1 })
  if (p === '/_cat/indices') return send([{ health: 'green', status: 'open', index: 'orders', 'docs.count': '1' }])
  if (p === '/orders/_mapping') return send({ orders: { mappings: { properties: { sku: { type: 'keyword' } } } } })
  if (p === '/orders/_settings') return send({ orders: { settings: { index: { number_of_shards: 1 } } } })
  if (p === '/orders/_search') {
    req.resume()
    return send({ took: 1, hits: { total: { value: 1, relation: 'eq' }, hits: [{ _index: 'orders', _id: '1', _source: data }] } })
  }
  if (p === '/_alias' || p === '/_template') return send({})
  if (p === '/_index_template') return send({ index_templates: [] })
  return send({ error: 'Unexpected request' }, 404)
})

async function verify(win) {
  const wc = win.webContents
  const js = (fn, ...args) => wc.executeJavaScript('(' + fn.toString() + ')(...' + JSON.stringify(args) + ')', true)
  const request = (method, arg) => js((m, arg) => {
    const [group, name] = m.split('.')
    return window.searchApi[group][name](arg)
  }, method, arg)
  async function ok(method, arg) {
    const res = await request(method, arg)
    assert.ok(res.success, method + ' ' + res.error?.message)
    return res.data
  }
  function passed(label) { checks.push(label); console.log('PASS', label) }
  async function snap(name) {
    if (['solr', 'opensearch', 'opensearch-mapping', 'legacy-dsl'].includes(name)) {
      // Keep connection confirmations from obscuring the query controls.
      await until('connection notices dismissed', () => js(() => !document.querySelector('.ant-message-success')))
    }
    await delay(480)
    fs.writeFileSync(path.join(run, name + '.png'), (await wc.capturePage()).toPNG())
  }
  const { until, find, click, tab, button, contains, set, hasValue, checkPopover } = require('./controls.cjs')({ js, delay })
  const more = name => click('button[aria-label="' + name + '更多操作"]')
  const open = name => click('button[aria-label="打开连接 ' + name + '"]')
  const orders = () => click('.ant-table-row td span, .ant-table-row td', 'orders')
  async function testBoth(name, route) {
    const start = routes.length
    await more(name)
    await click('[role=menuitem]', '测试连接')
    await until('list connection test', () => routes.length > start)
    assert.equal(routes[start], route)
    await contains('连接成功', '.ant-message-success')
    await delay(400)
    await more(name)
    await click('[role=menuitem]', '编辑')
    await contains('编辑连接', '.ant-modal')
    await hasValue('.ant-modal input#name', name)
    const next = routes.length
    await click('.ant-modal button', '测试连接')
    await until('form connection test', () => routes.length > next)
    assert.equal(routes[next], route)
    await contains('连接成功', '.ant-modal .ant-alert')
    await click('.ant-modal-close')
    await delay(400)
    passed(name + ' list and form test use the same route')
  }

  try {
    const second = once(app, 'second-instance', { signal: AbortSignal.timeout(14000) })
    await Promise.all([second, promisify(execFile)(process.execPath,
      ['--user-data-dir=' + profile, '--disable-gpu', path.resolve(__dirname, '../..')],
      { windowsHide: true, timeout: 12000 })])
    passed('second process activates the profile owner and exits without opening a competing writer')
    await new Promise(resolve => server.listen(0, '127.0.0.1', resolve))
    const base = 'http://127.0.0.1:' + server.address().port
    const input = { url: base, authType: 'none', folderId: null }
    const os = await ok('connections.create', { ...input, name: 'OpenSearch fixture', engineType: 'opensearch' })
    const solr = await ok('connections.create', { ...input, name: 'Solr fixture', engineType: 'solr', url: base + '/solr' })
    for (const item of [os, solr]) {
      await ok('queryWorkbench.configure', { connectionId: item.id, persistDrafts: true, history: 'full' })
    }
    const ready = once(wc, 'did-finish-load')
    wc.reload()
    await ready
    await open(os.name)
    await contains('索引模板', '.workspace-actions')
    await orders()
    await tab('查询')
    await contains('match_all', '.monaco-editor .view-lines')
    await button('目标字段')
    await contains('sku', '.query-target-fields')
    await snap('opensearch-mapping')
    await checkPopover('.query-target-fields')
    await button('目标字段')
    await tab('简单查询')
    await set('#simple-query-field', 'sku')
    await set('#simple-query-value', '000777')
    await button('查询')
    await contains('本次返回 1 条')
    await snap('opensearch')
    await button('重置')
    await button('历史')
    await click('.ant-drawer button', '打开')
    await hasValue('#simple-query-value', '000777')
    await hasValue('#simple-query-field', 'sku')
    await contains('填写字段')
    passed('OpenSearch form and replay retain the original string')
    await delay(400)
    await button('返回索引列表')
    // Start fresh on the simple tab, before the DSL panel has ever mounted.
    await orders()
    await tab('简单查询')
    await hasValue('#simple-query-value', '000777')
    const ctx = { connectionId: os.id, resourceName: 'orders', queryLanguage: 'elasticsearch-dsl' }
    await ok('searchEngine.query', {
      ...ctx, requestSeq: 774, history: { record: true, source: 'simple' },
      query: { query: { term: { sku: 'legacy-only' } } }
    })
    const beforeReplay = routes.filter(route => route.endsWith('/_search')).length
    await button('历史')
    await click('.ant-drawer button', '打开')
    await contains('legacy-only', '.monaco-editor .view-lines')
    await snap('legacy-dsl')
    await button('返回索引列表')
    const restored = (await ok('queryWorkbench.load', { ...ctx, kind: 'dsl' })).drafts
    assert.ok(restored.some(tab => tab.active && tab.dsl.includes('legacy-only')), 'newly opened legacy DSL missing on disk')
    assert.equal(routes.filter(route => route.endsWith('/_search')).length, beforeReplay)
    passed('legacy simple history opens a durable new DSL tab without sending another request')
    await ok('queryWorkbench.configure', { connectionId: os.id, persistDrafts: false, history: 'full' })
    const reloaded = once(wc, 'did-finish-load')
    wc.reload()
    await reloaded
    await open(os.name)
    await orders()
    await tab('查询')
    await contains('match_all', '.monaco-editor .view-lines')
    await click('button[aria-label="查询保存设置"]')
    await click('.ant-modal [aria-label="重启后恢复草稿"]')
    await click('.ant-modal button', '保存设置')
    await contains('legacy-only', '.monaco-editor .view-lines')
    await tab('简单查询')
    await hasValue('#simple-query-value', '000777')
    await button('返回索引列表')
    passed('re-enabling storage after a fresh renderer replaces defaults with retained DSL and form drafts')
    await ok('queryWorkbench.configure', { connectionId: os.id, persistDrafts: false, history: 'full' })
    const again = once(wc, 'did-finish-load')
    wc.reload()
    await again
    await open(os.name)
    await orders()
    await tab('简单查询')
    await hasValue('#simple-query-value', '')
    await set('#simple-query-field', 'sku')
    await js(() => {
      const input = document.querySelector('#simple-query-value')
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(input, '测'.repeat(700000))
      input.dispatchEvent(new Event('input', { bubbles: true }))
    })
    await contains('超出容量', '.query-storage-button')
    await click('button[aria-label="查询保存设置"]')
    await click('.ant-modal [aria-label="重启后恢复草稿"]')
    await click('.ant-modal button', '保存设置')
    const simple = { ...ctx, kind: 'simple' }
    await until('opt-in completed', async () => (await ok('queryWorkbench.load', simple)).preferences.persistDrafts)
    await delay(600)
    assert.equal(await js(() => document.querySelector('#simple-query-value')?.value.length), 700000)
    assert.equal((await ok('queryWorkbench.load', simple)).drafts[0].form.value, '000777')
    await set('#simple-query-value', 'smaller')
    await until('resumed save', async () => (await ok('queryWorkbench.load', simple)).drafts[0].form.value === 'smaller')
    passed('a session edit over 2 MiB survives opt-in, preserves the old disk copy and saves after shrinking')
    // Simulate a policy change that invalidates the outgoing panel's save.
    await ok('queryWorkbench.configure', { connectionId: os.id, persistDrafts: false, history: 'full' })
    await set('#simple-query-value', 'retry-on-return')
    await button('返回索引列表')
    await delay(400)
    await ok('queryWorkbench.configure', { connectionId: os.id, persistDrafts: true, history: 'full' })
    assert.equal((await ok('queryWorkbench.load', simple)).drafts[0].form.value, 'smaller')
    await orders()
    await tab('简单查询')
    await hasValue('#simple-query-value', 'retry-on-return')
    await until('recovered save', async () => (await ok('queryWorkbench.load', simple)).drafts[0].form.value === 'retry-on-return')
    await button('返回索引列表')
    passed('a failed navigation save retains its latest session revision and retries when reopened')
    failDetect = true
    await click('.workspace-actions button', '刷新')
    await contains('写入已暂停', '.ant-alert')
    assert.equal(await find('button', '索引模板'), false)
    assert.equal(await find('button', '删除'), false)
    await ok('connections.update', { ...input, id: os.id, engineType: 'opensearch', name: os.name })
    const rejected = await request('indices.delete', { connectionId: os.id, index: 'orders' })
    assert.equal(rejected.error?.code, 'unsupported_capability')
    assert.ok(!routes.some(r => r.startsWith('DELETE')))
    await snap('failed-capabilities')
    failDetect = false
    await click('.workspace-actions button', '刷新')
    await contains('索引模板', '.workspace-actions')
    passed('failed refresh prevents UI and main mutations even on cached identity, successful retry restores actions')
    await testBoth(os.name, 'GET /')
    await testBoth(solr.name, 'GET /solr/admin/info/system')
    const routeStart = routes.length
    await open(solr.name)
    await contains('Collection', '.ant-table-row')
    await contains('已连接', '.workspace-header')
    assert.equal(await find('button', '索引模板'), false)
    assert.equal(await find('button', '新建索引'), false)
    await orders()
    await tab('Solr 查询')
    for (const label of ['查询', 'Mapping', 'Settings', 'Alias', '分片', '维护']) {
      assert.equal(await find('[role=tab]', label), false, label)
    }
    const form = { q: 'sku:000777', fq: 'status:failed\ncount:[1 TO *]', sort: 'count desc', start: '00', rows: '0020' }
    for (const [name, value] of Object.entries(form)) await set('#simple-query-' + name, value)
    await button('查询')
    await contains('本次返回 1 条')
    assert.deepEqual(solrSelects.at(-1), { q: form.q, fq: form.fq.split('\n'), sort: form.sort })
    await snap('solr')
    const count = solrSelects.length
    await button('重置')
    await button('历史')
    await click('.ant-drawer button', '打开')
    for (const [name, value] of Object.entries(form)) await hasValue('#simple-query-' + name, value)
    await delay(400)
    assert.equal(solrSelects.length, count)
    assert.ok(routes.slice(routeStart).every(route => route.startsWith('GET /solr/')))
    assert.equal(await find('.ant-message-error'), false)
    passed('Solr hides index actions, restores q, ordered fq, sort and numeric text without another request')
    await set('#simple-query-fq', 'status:failed\nauthorization:fixture-secret')
    await button('查询')
    await until('sensitive search', () => solrSelects.length === count + 1)
    await contains('敏感草稿仅本次会话可用', '.query-storage-button')
    const solrScope = { connectionId: solr.id, resourceName: 'orders', queryLanguage: 'solr' }
    const limited = await ok('queryHistory.list', { ...solrScope, source: 'simple' })
    assert.equal(limited[0].queryOmitted, true)
    assert.equal((await ok('queryWorkbench.load', { ...solrScope, kind: 'solr' })).drafts.length, 0)
    assert.ok(!fs.readFileSync(path.join(profile, 'query-workbench.json'), 'utf8').includes('fixture-secret'))
    passed('Solr sensitive fq is session-only even with full draft and history opt-in')
    const preview = await ok('queryWorkbench.previewCleanup', { connectionId: solr.id })
    assert.equal(preview.historyIds.length, 2)
    await click('button[aria-label="查询保存设置"]')
    await click('.ant-modal label', '清理此连接的全部历史记录')
    await click('.ant-modal button', '保存设置')
    await contains('2 条历史记录', '.ant-modal-confirm')
    await contains(solr.name, '.ant-modal-confirm')
    await snap('connection-cleanup')
    await ok('searchEngine.query', { ...solrScope, requestSeq: 775,
      history: { record: true, source: 'simple' }, query: { q: '*:*' } })
    await click('.ant-modal-confirm button', '确认清理')
    await until('late record retained', async () => {
      const saved = await ok('queryWorkbench.previewCleanup', { connectionId: solr.id })
      return saved.historyIds.length === 1 && !preview.historyIds.includes(saved.historyIds[0])
    })
    assert.ok((await ok('queryWorkbench.previewCleanup', { connectionId: os.id })).historyIds.length > 0)
    passed('connection cleanup shows a count, protects other connections and retains new arrivals')
    fs.writeFileSync(path.join(run, 'passed.json'), JSON.stringify({ checks, routes }, null, 2))
    app.exit(0)
  } catch (error) {
    console.error(error, routes.slice(-8))
    await snap('failure').catch(() => {})
    app.exit(1)
  }
}
app.once('browser-window-created', (_, win) => {
  win.setSkipTaskbar(true)
  win.setFocusable(false)
  win.setPosition(-12000, -12000)
  win.setContentSize(1366, 768)
  win.webContents.setBackgroundThrottling(false)
  win.webContents.on('console-message', (_e, severity, message) => {
    if (severity >= 2 && !message.includes('DevTools')) console.warn('renderer', message.slice(0, 280))
  })
  win.webContents.once('did-finish-load', () => void verify(win))
})
require('./load-build.cjs')
