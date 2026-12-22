// Disposable, resource-scoped Elasticsearch file realm managed by run-local-es.ps1.
'use strict'
const assert = require('node:assert/strict')
const fs = require('node:fs')
const path = require('node:path')
const { once } = require('node:events')

module.exports = async function verifyAuth({ wc, js, ok, call, snap, delay, passed, resources, url, id, profile }) {
  const password = process.env.SDBP_LIVE_PASSWORD
  delete process.env.SDBP_LIVE_PASSWORD
  assert.ok(password?.length === 48, 'missing one-time secret')
  const username = 'sdbp_local'
  const authorization = 'Basic ' + Buffer.from(username + ':' + password).toString('base64')
  const send = (route, method = 'GET', body) => fetch(url + route, {
    method, headers: { authorization, 'content-type': 'application/json' },
    body: body && JSON.stringify(body), redirect: 'error'
  })
  assert.equal((await fetch(url, { redirect: 'error' })).status, 401)
  const identity = await (await send('/')).json()
  assert.equal(identity.cluster_name, id)
  assert.match(identity.version.number, /^8\./)
  const [allowed, denied] = resources
  const index = { settings: { number_of_shards: 1, number_of_replicas: 0 } }
  for (const name of [allowed, denied]) assert.ok((await send('/' + name, 'PUT', index)).ok, 'create fixture index')
  assert.ok((await send('/' + allowed + '/_doc/1?refresh=true', 'PUT', { sku: '000777' })).ok, 'seed document')
  assert.equal((await send('/' + denied + '/_search')).status, 403)
  passed('real 401 for anonymous access and 403 for a restricted target on the isolated ES 8 node')
  const input = { name: '受限测试连接', engineType: 'elasticsearch', url, authType: 'basic', username, folderId: null }
  const saved = await ok('connections.create', { ...input, password })
  const connectionId = saved.id
  const safe = data => {
    const text = JSON.stringify(data)
    assert.ok(!text.includes(password) && !text.includes(authorization), 'credential appeared in a public response')
  }
  try {
    assert.ok(!Object.hasOwn(saved, 'password'))
    safe(await ok('connections.list'))
    assert.equal((await ok('connections.test', saved)).reachable, true)
    safe(await ok('connections.update', { ...saved, password: '' }))
    const failure = await call('connections.test', { ...saved, url: url + '/different' })
    assert.equal(failure.success, false)
    safe(failure)
    await ok('searchEngine.capabilities', connectionId)
    passed('Basic test and edit use the saved secret only on the original endpoint')
    const context = { connectionId, resourceName: denied, queryLanguage: 'elasticsearch-dsl' }
    const failed = await call('searchEngine.query', {
      ...context, requestSeq: 820, history: { record: true, source: 'dsl' }, query: { query: { match_all: {} } }
    })
    safe(failed)
    assert.equal(failed.error?.code, 'auth_failed')
    assert.match(failed.error.message, /权限/)
    const { click, tab, button, set, contains } = require('./controls.cjs')({ js, delay })
    const ready = once(wc, 'did-finish-load')
    wc.reload()
    await ready
    await click('.connection-row__main')
    await contains(allowed, '.ant-table-row')
    await click('.connection-row__menu')
    await click('[role=menuitem]', '测试连接')
    await contains('连接成功', '.ant-message-success')
    await delay(350)
    await click('.connection-row__menu')
    await click('[role=menuitem]', '编辑')
    await contains('编辑连接', '.ant-modal')
    assert.equal(await js(() => document.querySelector('.ant-modal input[type=password]')?.value), '')
    await click('.ant-modal button', '测试连接')
    await contains('连接成功', '.ant-modal .ant-alert')
    await click('.ant-modal-close')
    await delay(400)
    passed('both connection tests succeed in a live window while the password field remains empty')
    await click('.ant-table-row td span, .ant-table-row td', allowed)
    await tab('查询')
    await contains('match_all', '.monaco-editor .view-lines')
    const target = 'input[aria-label="执行目标索引"]'
    await set(target, denied)
    await button('执行查询')
    await contains('权限', '.ant-alert')
    await delay(3300)
    safe(await js(() => document.body.innerText))
    await snap('auth-denied')
    await set(target, allowed)
    await button('执行查询')
    await contains('本次返回 1 条', '.query-editor-panel')
    await snap('auth-retry')
    const history = await ok('queryHistory.list', { ...context, source: 'dsl' })
    assert.equal(history.length, 2)
    assert.ok(history.every(row => row.status === 'failed' && row.errorCode === 'auth_failed' && row.queryOmitted))
    const workbench = fs.readFileSync(path.join(profile, 'query-workbench.json'), 'utf8')
    safe(workbench)
    assert.ok(!workbench.includes(username) && !workbench.includes('security_exception'))
    passed('real 403 gets a permission message, switching back to the allowed index succeeds, history is redacted')
  } finally {
    await ok('connections.delete', connectionId)
    safe(fs.readFileSync(path.join(profile, 'connections.json'), 'utf8'))
  }
  return identity.version.number
}
