'use strict'
// Test-only ephemeral file realm. The password never goes in a command, file,
// screenshot or test assertion. Only the first app process receives it.
const fs = require('node:fs')
const path = require('node:path')
const assert = require('node:assert/strict')
const { createHash, randomBytes } = require('node:crypto')
const { withFixtureWindow } = require('./fixture-window.cjs')
const { SDBP_FIXTURE_URL: base, SDBP_FIXTURE_ID: id, SDBP_FIXTURE_DIR: run,
  SDBP_FIXTURE_VERSION: version, SDBP_FIXTURE_ENGINE: engine, SDBP_FIXTURE_SECRET: secret } = process.env
delete process.env.SDBP_FIXTURE_SECRET
delete process.env.SDBP_GP_TEST_AUTH
const project = path.resolve(__dirname, '../..')
assert.ok(/^[0-9A-F]{48}$/.test(secret))
assert.match(id, /^sdbp-[a-f0-9]{32}$/)
assert.equal(run, path.join(project, '.orca/gpui-rc2/runs', id))
assert.equal(fs.realpathSync.native(run).toLowerCase(), run.toLowerCase())
assert.equal(process.env.SDBP_FIXTURE_MODE, 'Credentials')
assert.ok(['elasticsearch', 'opensearch', 'solr'].includes(engine))
assert.equal(base, 'http://127.0.0.1:' + new URL(base).port + (engine === 'solr' ? '/solr' : ''))
assert.ok(Number(new URL(base).port) >= 11000)
const root = path.join(run, 'gp-1')
const report = { engine, version, mode: 'Credentials', id, ok: false, checks: [], clicks: 0, screens: [],
  scope: 'Win32 app, injected ephemeral test-only input, same Windows account, real Basic on loopback' }
const check = message => { report.checks.push(message); console.log('OK', message) }
const original = '临时授权测试'
const rejected = randomBytes(24).toString('hex')
const active = s => s.connections.find(c => c.id === s.connection)
const login = async ({ui, settle, read}, success) => {
  await ui('connect')
  await settle((v, s) => {
    const row = active(s)
    return !row.connecting && (row.error || row.connected)
  }, 'authentication')
  const s = read()
  assert.ok(!s.studio.write && s.passwordEmpty && s.basic)
  assert.equal(active(s).connected, success)
  assert.equal(active(s).error, !success)
  assert.equal(s.form, !success)
}
async function testOnly(w, success) {
  const before = w.read()
  assert.ok(before.form && !active(before).connecting)
  await w.click('test-connection')
  await w.settle((v, s) => !active(s).connecting && (v.tested || active(s).error), 'isolated connection test')
  const after = w.read()
  assert.equal(after.studio.tested, success)
  assert.equal(active(after).error, !success)
  assert.ok(after.form && !after.studio.write && after.passwordEmpty)
  assert.deepEqual([after.connection, active(after).connected, after.target, after.sequence,
    after.studio.profiles, after.studio.history, after.studio.drafts],
    [before.connection, active(before).connected, before.target, before.sequence,
      before.studio.profiles, before.studio.history, before.studio.drafts])
}
async function save(w) {
  const { read, click, key, ui, input } = w
  assert.ok(!read().studio.profiles && !read().studio.remembered && read().passwordEmpty && read().form)
  await ui('credential')
  assert.ok(!read().passwordEmpty)
  await key('ctrl-k')
  await input({ name: original })
  await click('remember')
  await click('save-server')
  assert.ok(!read().studio.error && read().studio.remembered && read().passwordEmpty)
  await click('studio-back')
  await testOnly(w, true)
  check('standalone connection test verified saved Basic without opening a session or changing workspace')
  await login(w, true)
  check('explicit opt-in cleared the control and allowed Basic from account-protected storage')
  if (engine === 'opensearch') {
    const restricted = read().studio.restricted
    if (restricted) {
      await input({ resource: '*' })
      await click('known-resource')
      assert.equal(read().target, '')
      await input({ resource: id })
      await click('known-resource')
      await w.settle((v, s) => s.target === id, 'exact restricted target')
      await key('ctrl-k')
      await click('studio-access')
      assert.ok(!read().studio.write && !read().studio.prompt && read().studio.error)
      await click('studio-back')
    } else {
      await ui('select', { text: id })
      await w.settle((v, s) => s.target === id, 'catalog target')
    }
    const data = await w.runQuery({ query: { match_all: {} }, size: 1 })
    assert.equal(data.total, 0)
    report.restricted = restricted
    check(restricted ? 'restricted catalog, blocked wildcard and grant, read known index by exact name' :
      'authorized catalog and read known index')
  }
}
async function reopen(w) {
  await w.key('ctrl-k')
  await w.click('server-load-0')
  const s = w.read()
  assert.ok(s.studio.saved && s.form && s.basic && s.passwordEmpty && !active(s).connected && !s.studio.write)
}
async function restart(w) {
  const { read, click, key, ui, input } = w
  await reopen(w)
  assert.ok(read().studio.remembered)
  await login(w, true)
  check('new process received no password and authenticated after manual connect')
  await ui('settings')
  const old = read().connection
  await ui('different-user')
  assert.ok(read().form && read().passwordEmpty && !read().studio.saved && !read().studio.remembered)
  await testOnly(w, false)
  assert.equal(active(read()).connected, true)
  const session = active(read()).session
  const engine = active(read()).engine
  await ui('engine')
  assert.equal(active(read()).engine, engine)
  await click('back')
  assert.ok(!read().form && !active(read()).error && read().studio.remembered && read().passwordEmpty)
  assert.equal(active(read()).session, session)
  assert.ok(!read().studio.write && !read().studio.tested)
  check('test against a changed username retained the live session and Back discarded the error and credentials')
  await ui('settings')
  await ui('different-user')
  await key('ctrl-k')
  await input({ name: original })
  await click('save-server')
  assert.ok(read().studio.separate && read().studio.error && read().studio.profiles === 1)
  await input({ name: '新身份' })
  await click('save-server')
  assert.equal(read().studio.page, null)
  assert.notEqual(read().connection, old)
  assert.ok(read().studio.profiles === 2 && !read().studio.remembered && read().passwordEmpty)
  await login(w, false)
  await ui('connection', { index: old })
  assert.ok(read().studio.remembered && read().passwordEmpty)
  await login(w, true)
  check('username change offered a distinct profile without inheriting saved credentials, original still works')
}
async function forget(w) {
  await reopen(w)
  await w.ui('credential')
  await testOnly(w, false)
  check('wrong credentials failed the isolated test without overwriting the saved password')
  await w.ui('credential')
  await login(w, false)
  assert.ok(w.read().studio.remembered)
  await login(w, true)
  check('incorrect one-time override failed, was cleared and did not overwrite the saved credential')
  await w.key('ctrl-k')
  await w.click('forget')
  await w.click('save-server')
  assert.ok(!w.read().studio.error && !w.read().studio.remembered)
  check('explicit forget saved')
}
async function verify(w) {
  await reopen(w)
  assert.ok(!w.read().studio.remembered)
  await login(w, false)
  check('fourth process could no longer authenticate after forgetting')
}
async function main() {
  fs.mkdirSync(root)
  if (engine === 'opensearch') {
    // Verify both identity and version once more before creating the one
    // resource permitted by the test-only role.
    const options = { redirect: 'error', headers: { 'content-type': 'application/json',
      authorization: 'Basic ' + Buffer.from('sdbp_local:' + secret).toString('base64') } }
    const info = await (await fetch(base + '/', { ...options, signal: AbortSignal.timeout(10000) })).json()
    assert.ok(info.cluster_name === id && info.version.number === version)
    const response = await fetch(base + '/' + id, { ...options, method: 'PUT', signal: AbortSignal.timeout(20000),
      body: JSON.stringify({ settings: { number_of_shards: 1, number_of_replicas: 0 } }) })
    assert.ok(response.ok)
    await response.arrayBuffer()
  }
  for (const [pass, test, credential] of [[1, save, secret], [2, restart], [3, forget, rejected], [4, verify]]) {
    await withFixtureWindow({ run, base, report, pass, credential, form: true }, test)
    const files = [path.join(root, 'protected/library.secure'), path.join(root, 'events.jsonl'),
      path.join(root, 'cmd.jsonl'), path.join(run, 'probe-' + pass + '.log')]
    for (const file of files) {
      const raw = fs.readFileSync(file)
      for (const token of [secret, rejected]) {
        for (const form of [Buffer.from(token), Buffer.from(token, 'utf16le'),
          Buffer.from(Buffer.from('sdbp_local:' + token).toString('base64'))]) {
          assert.ok(!raw.includes(form), 'unexpected credential bytes in test output')
        }
      }
    }
  }
  check('fixture secret and Basic token absent from persisted bytes, probe log and control channel')
  report.probeSha256 = createHash('sha256')
    .update(fs.readFileSync(path.join(project, '.orca/gpui-rc2/searchdbpad-gpui-probe.exe'))).digest('hex')
  report.ok = true
}
main().catch(e => {
  // Report only the location. Keep assertion payloads out of the log.
  console.error(e.name, e.stack?.split('\n').filter(l => l.startsWith('    at ')).slice(0, 4))
  process.exitCode = 1
}).finally(() => fs.writeFileSync(path.join(run, 'report.json'), JSON.stringify(report, null, 2)))
