'use strict'
// This suite receives a window driver only after workbench.cjs has checked
// the one-use node identity and seeded its own synthetic order index.
const assert = require('node:assert/strict')

async function operations(w, { request, base, index, old, id, isMain, check, engine }) {
  const { read, click, shot, key, settle, input, runQuery } = w
  const state = () => read().studio
  const ok = () => assert.ok(!state().error, state().status || 'unexpected desktop error')
  const capture = async name => { if (isMain) await shot(name) }
  const page = async i => {
    await click('studio-nav-' + i)
    assert.equal(state().page, i)
    ok()
  }
  const readEngine = async path => request('GET', path)
  const choose = async (i, params) => {
    await click('operation-' + i)
    assert.ok(!state().prompt)
    if (params) await input(params)
    ok()
  }
  const accept = async typed => {
    assert.ok(state().prompt)
    await input({ typed })
    await click('prompt-submit')
    ok()
    assert.ok(!state().prompt)
  }
  const change = async (i, target, payload, name, typed = target) => {
    await choose(i, { target, name, editor: payload && JSON.stringify(payload, null, 2) })
    await click('prepare')
    ok()
    await accept(typed)
    assert.ok(state().result)
  }
  assert.equal(w.ready.target, index)
  assert.ok(!state().write && !state().restricted)
  await key('ctrl-k')
  await page(4)
  for (const op of [0, 1, 2, 3, 4, 5, 6, 7]) {
    await choose(op)
    assert.ok(state().result)
    if (op === 0) {
      assert.ok(state().rowCount >= 1)
      await input({ filter: 'not-an-index-xyz' })
      assert.ok(!('overview-link-0' in state().buttons))
      await input({ filter: index })
      assert.ok(Object.keys(state().buttons).some(k => k.startsWith('overview-link-')))
      await input({ filter: '' })
    }
    if (op === 4) {
      assert.ok(state().rowCount >= 3)
      await capture('mapping')
    }
    if ([0, 2, 7].includes(op)) await capture(['resources', '', 'health', '', '', '', '', 'shards'][op])
  }
  await click('overview-link-0')
  assert.equal(state().page, 6)
  assert.equal(state().operation, '迁移分片')
  assert.ok(!state().prompt && !state().write)
  await capture('shard-prefill')
  check('read and filter resource panels, inspect mappings and prepare a shard move without granting writes')
  await page(6)
  await click('studio-access')
  await accept(new URL(base).host)
  assert.ok(state().write)
  assert.equal(process.env.SDBP_FIXTURE_TOPOLOGY, 'pair')
  await require('./shard-window.cjs').shardWindow({
    index, readEngine, choose, change, click, input, state, capture, check
  })
  const stage = id + '-stage', alias = id + '-alias', dest = id + '-copy'
  const exists = async name => !!(await request('GET', '/' + name, undefined, false, true))[name]
  await change(4, stage, { settings: { number_of_shards: 1, number_of_replicas: 0 } })
  assert.ok(await exists(stage))
  await change(7, stage, { index: { refresh_interval: '3s' } })
  assert.equal((await readEngine('/' + stage + '/_settings'))[stage].settings.index.refresh_interval, '3s')
  await change(8, stage, { properties: { sdbp_checked: { type: 'keyword' } } })
  const mapping = (await readEngine('/' + stage + '/_mapping'))[stage].mappings
  assert.equal((old ? Object.values(mapping)[0] : mapping).properties.sdbp_checked.type, 'keyword')
  check('dedicated index creation, settings and mapping updates read back independently')
  for (const op of [9, 10, 11, 12]) await change(op, stage)
  await change(6, stage)
  const status = async name => (await readEngine('/_cat/indices/' + name + '?format=json&h=status'))[0].status
  assert.match(await status(stage), /^clos/)
  await change(5, stage)
  assert.equal(await status(stage), 'open')
  check('refresh, flush, merge, cache clear, close and reopen on the staged index')
  await page(7)
  await change(1, stage, undefined, alias)
  assert.ok((await readEngine('/_alias/' + alias))[stage].aliases[alias])
  await choose(0)
  await capture('aliases')
  await click('studio-back')
  const count = read().catalog
  await key('ctrl-t')
  const search = async (resource, expected) => {
    await input({ resource })
    await click('known-resource')
    await settle((v, s) => s.target === resource, 'named read target')
    assert.ok(!state().write)
    assert.equal(read().catalog, count)
    const result = await runQuery({ query: { match_all: {} }, size: 2 })
    assert.equal(result.total, expected)
    if (expected) {
      assert.equal(result.hits[0].index, index)
      assert.equal(state().columns[0][0], '_index')
    }
  }
  await search(alias, 0)
  await key('ctrl-k')
  await click('studio-access')
  assert.ok(state().error && !state().write && !state().prompt)
  await click('studio-back')
  await search(index + ',' + alias, 20)
  await capture('multi-target')
  const sequence = read().sequence
  await click('left')
  assert.equal(state().visibility[0], false)
  await key('ctrl-l')
  await settle(v => v.locatedTarget && v.visibility[0], 'full active target selection')
  await capture('locate-target')
  await key('enter')
  await settle((v, s) => !v.locatedTarget && s.editorFocus, 'return to editor')
  assert.equal(read().sequence, sequence)
  assert.equal(read().target, index + ',' + alias)
  assert.ok(state().columns.some(c => c[0] === '_index') && !state().write)
  check('Ctrl+L reveals full multiple target even when hidden, Enter preserves result and read only')
  await search('sdbp-orders-*', 20)
  await key('ctrl-tab')
  assert.equal(read().target, index)
  await key('ctrl-k')
  await page(7)
  await click('studio-access')
  await accept(new URL(base).host)
  assert.ok(state().write)
  check('alias and multi-index queries with exact and prefix targets, no catalog pollution or writes, switched back to original index')
  await change(2, stage, undefined, alias)
  assert.ok(!(await readEngine('/' + stage + '/_alias'))[stage].aliases[alias])
  const templates = old ? [[5, 6, false]] : [[5, 6, true], [8, 9, false]]
  for (const [put, remove, modern] of templates) {
    const name = id + (modern ? '-composable' : '-legacy')
    const route = (modern ? '/_index_template/' : '/_template/') + name
    const pattern = name + '-*'
    await change(put, '', { index_patterns: [pattern], settings: { number_of_replicas: 0 } }, name, name)
    const found = await readEngine(route)
    const data = modern ? found.index_templates[0].index_template : found[name]
    assert.deepEqual(data.index_patterns, [pattern])
    await choose(3)
    await input({ filter: name })
    const key = Object.keys(state().buttons).find(key => key.startsWith('overview-link-'))
    assert.ok(key)
    await click(key)
    ok()
    assert.ok(state().result && state().rowCount === 1)
    await click('overview-link-0')
    assert.ok(!state().prompt && state().operation.includes('保存'))
    await click('operation-0')
    assert.ok(state().prompt)
    await click('prompt-submit')
    ok()
    await change(remove, '', undefined, name, name)
    const after = await request('GET', route, undefined, false, true)
    assert.ok(!after[name] && !after.index_templates?.length)
  }
  check('alias lifecycle and version-specific template save and removal')
  await page(8)
  const reindex = { source: { index, size: 1 }, dest: { index: dest }, requests_per_second: 0.5 }
  await change(2, index, reindex, undefined, dest)
  await settle(v => v.taskStates[0] === '执行中' && 'task-stop-0' in v.buttons, 'server reindex progress')
  const live = (await readEngine('/_tasks?detailed=true&group_by=none&actions=*reindex')).tasks
  const entry = live.find(row => row.cancellable && row.action.endsWith('reindex'))
  assert.ok(entry)
  const token = entry.node + ':' + entry.id
  await capture('task-running')
  await click('task-stop-0')
  assert.ok(state().prompt)
  await input({ typed: 'unrelated:123' })
  await click('prompt-submit')
  assert.ok(state().prompt && state().error)
  await accept(token)
  await settle(v => v.taskStates[0] === '已取消', 'confirmed server cancellation', 30000)
  const final = await readEngine('/_tasks/' + token)
  assert.ok(final.completed && (final.task?.cancelled || final.task?.status?.canceled ||
    final.response?.canceled || final.error?.type === 'task_cancelled_exception'))
  await capture('task-stopped')
  check('task board followed submission through real progress, rejected wrong id and confirmed server cancellation')
  await change(3, index, { query: { term: { sequence_i: 1 } },
    script: { source: "ctx._source.status_s = params.label", params: { label: '已复核' } } })
  await settle(v => v.taskStates[0] === '已完成', 'query update complete')
  await change(4, index, { query: { term: { sequence_i: 20 } } })
  await settle(v => v.taskStates[0] === '已完成' && v.taskStates.length >= 3, 'query delete complete')
  await choose(0)
  await capture('tasks')
  await click('task-status-0')
  assert.ok(state().result && !state().error)
  await page(6)
  await change(9, index)
  await choose(15, { target: stage })
  await click('prepare')
  await capture('delete-confirmation')
  await click('prompt-back')
  assert.ok(await exists(stage))
  await click('prepare')
  await accept(stage)
  assert.ok(!await exists(stage))
  if (await exists(dest)) await change(15, dest)
  check('cancelled delete confirmation preserved the staging index, explicit name removed it')
  await click('studio-back')
  const first = await runQuery({ query: { match_all: {} }, sort: [{ sequence_i: 'asc' }], size: 1 })
  assert.equal(first.total, 19)
  assert.equal(first.hits[0].fields.status_s, '已复核')
  check(engine + ' update/delete by query with final statuses and read back in editor')
}
module.exports = { operations }
