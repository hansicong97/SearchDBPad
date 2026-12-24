'use strict'

// Run after tabs.cjs. Two client sessions, two independent loopback origins,
// one identity-checked ES node. Never write credentials to a probe command.
const assert = require('node:assert/strict')

module.exports = async ({ ui, send, wait, snap, native, sleep, hold, searches, passed, orderBody, report, secondary }) => {
  const evidence = report.connections = {
    origins: 2, nodes: 1, before: searches(), secondary: secondary.counts,
    steps: [], disconnects: [], serverTaskTermination: 'unmeasured'
  }
  const snapshot = (label, state) => {
    const { connection, connections, tab, state: status, total, fieldFocus, editorFocus, canRun, catalog } = state
    evidence.steps.push({ label, connection, connections, tab, status, total, fieldFocus, editorFocus, canRun, catalog })
  }
  const expect = (state, values) => {
    for (const [key, value] of Object.entries(values)) assert.deepEqual(state[key], value, key)
  }
  const select = index => ui('connection', undefined, index)
  const current = state => state.connections.find(c => c.id === state.connection)
  async function key(text) {
    await ui('key', text)
    return ui()
  }
  async function until(label, predicate) {
    for (let i = 0; i < 80; i++) {
      const state = await ui()
      if (predicate(state)) return state
      await sleep(40)
    }
    throw Error('Timeout waiting for ' + label)
  }
  async function start(gate) {
    send({ action: 'run', waitLoading: true })
    assert.equal((await gate.arrived).status, 200)
    assert.ok((await wait('loading')).readonly)
    return gate
  }
  async function close(gate, label) {
    expect(await ui('closeConnection'), { disconnect: true })
    const sent = send({ action: 'ui', op: 'confirmConnection' })
    const [, closed] = await Promise.all([wait('ui'), gate.closed])
    assert.ok(closed >= sent)
    evidence.disconnects.push({ label, sent, closed })
    return ui()
  }
  const first = await ui()
  assert.ok(first.catalog >= 4 && first.tabs.length === 2)
  await ui('edit', orderBody)
  expect(await ui('preedit', 'bei', 0), { composing: true })
  expect(await key('ctrl-n'), { composing: true, connection: 1 })
  expect(await ui('closeConnection'), { composing: true, disconnect: false })
  expect(await ui('commit', ''), { composing: false, body: orderBody })
  const a = await start(hold())
  const second = await key('ctrl-n')
  expect(second, { connection: 2, addressFocus: true, target: '', basic: false, form: true, canRun: false })
  assert.equal(second.tabs.length, 1)
  assert.ok(second.connections[0].running)
  await ui('endpoint')
  expect(await ui('credential'), { passwordEmpty: false })
  expect(await key('ctrl-pageup'), { connection: 1, state: 'running', editorFocus: true })
  expect(await key('ctrl-pagedown'), { connection: 2, passwordEmpty: true, addressFocus: true, basic: true })
  passed('Marked text blocks connection shortcuts and switching clears a pending Basic password')

  const pendingTest = secondary.hold('/')
  await ui('credential')
  await ui('testConnection')
  assert.equal((await pendingTest.arrived).status, 200)
  const testing = await ui()
  assert.ok(current(testing).connecting && testing.form && testing.passwordEmpty)
  const stoppedTest = await key('escape')
  assert.ok(!current(stoppedTest).connecting && !current(stoppedTest).connected && stoppedTest.form)
  await ui('credential')
  await ui('testConnection')
  const retriedTest = await until('immediate connection retest', s => current(s).tested)
  assert.ok(!current(retriedTest).connecting && !current(retriedTest).connected && !current(retriedTest).error)
  assert.ok(retriedTest.form && retriedTest.passwordEmpty && !retriedTest.catalog && !retriedTest.canRun)
  await pendingTest.closed
  assert.ok(current(await ui()).tested)
  passed('Escape disconnected a held connection test, retry succeeded without opening or replacing a session')

  const handshake = secondary.hold('/')
  await ui('credential')
  await ui('connect')
  assert.equal((await handshake.arrived).status, 200)
  const foreground = await select(1)
  assert.ok(foreground.connections[1].connecting)
  handshake.release()
  const connected = await until('background connect', s => s.connections[1].connected)
  expect(connected, { connection: 1, editorFocus: true, state: 'running', catalog: first.catalog })
  const bInitial = await select(2)
  expect(bInitial, { form: false, passwordEmpty: true, catalog: 1, target: '', named: true })
  const session = current(bInitial).session
  assert.notEqual(session, current(first).session)
  snapshot('connected', bInitial)
  passed('Independent catalogs, session IDs and focus after a delayed authenticated connection')

  const region = 'user.profile.delivery.region'
  const query = JSON.stringify({ query: { term: { [region]: '北京' } }, sort: [{ created_at: 'desc' }] }, null, 2)
  await ui('select', 'orders')
  await until('second Mapping', s => s.fields.includes(region))
  await ui('edit', query)
  const b = await start(secondary.hold())
  const concurrent = await ui()
  assert.deepEqual(concurrent.connections.map(c => c.running), [first.tab, second.tab])
  snapshot('two running', concurrent)
  await snap('gp-connections-running')
  const sent = send({ action: 'ui', op: 'key', text: 'escape' })
  const [, closed] = await Promise.all([wait('cancelled'), b.closed])
  assert.ok(closed >= sent)
  evidence.disconnects.push({ label: 'cancel second', sent, closed })
  const stopped = await ui()
  expect(stopped, { connection: 2, state: 'cancelled', canRun: true, body: query })
  assert.equal(stopped.connections[0].running, first.tab)
  snapshot('stopped second', stopped)
  send({ action: 'ui', op: 'key', text: 'ctrl-enter' })
  assert.equal((await wait('success')).total, 5)
  await key('alt-f')
  await ui('filter', 'delivery.region')
  a.release()
  const results = await until('first result in background', s => s.connections[0].state === 'success')
  const expectedB = { connection: 2, total: 5, body: query, fieldFocus: true, fields: [region], canRun: true }
  expect(results, expectedB)
  snapshot('second result', results)
  await snap('gp-connections-beijing')
  const expectedA = { connection: 1, tab: first.tab, total: 12, target: 'orders', body: orderBody, editorFocus: true, canRun: true, named: false }
  const restored = await select(1)
  expect(restored, expectedA)
  assert.deepEqual(restored.tabs.map(t => t.id), first.tabs.map(t => t.id))
  snapshot('first result', restored)
  await snap('gp-connections-orders')
  expect(await select(2), expectedB)
  passed('Concurrent searches on orders, stop only B, retry B and retain focused 5 and 12 hit results')

  await ui('settings')
  secondary.deny(true)
  await ui('credential')
  await ui('connect')
  const failed = await until('isolated auth error', s => current(s).error)
  expect(failed, { connection: 2, catalog: 0, form: true, canRun: false, target: '', total: null, body: query, passwordEmpty: true })
  expect(failed, { passwordFocus: true, named: true })
  assert.equal(current(failed).session, null)
  snapshot('auth failed', failed)
  await snap('gp-connections-denied')
  expect(await select(1), expectedA)
  await select(2)
  secondary.deny(false)
  await ui('credential')
  await ui('connect')
  const fresh = await until('reconnect', s => current(s).connected)
  assert.notEqual(current(fresh).session, session)
  expect(fresh, { canRun: false, passwordEmpty: true, target: '', body: query, catalog: 1, named: true })
  snapshot('new session', fresh)
  passed('A rejected Basic reconnect invalidates only B, preserves its DSL and requires fresh target selection')

  await ui('select', 'orders')
  await until('reconnected Mapping', s => s.fields.includes(region))
  const running = await start(secondary.hold())
  expect(await ui('closeConnection'), { disconnect: true })
  await snap('gp-connections-confirm')
  expect(await key('escape'), { disconnect: false, state: 'running' })
  const sibling = await key('ctrl-t')
  assert.ok(!sibling.canRun && sibling.target === 'orders')
  expect(await close(running, 'close running workspace'), expectedA)
  passed('Escape keeps a running connection, confirm closes its entire tab group and disconnects only its request')

  const third = await key('ctrl-n')
  assert.ok(third.connection > 2 && third.tab > sibling.tab)
  await ui('endpoint')
  await ui('credential')
  const delayed = secondary.hold('/')
  await ui('connect')
  assert.equal((await delayed.arrived).status, 200)
  expect(await close(delayed, 'close handshake'), expectedA)
  await key('ctrl-n')
  await ui('endpoint')
  await ui('credential')
  await ui('connect')
  await until('fourth workspace', s => current(s).connected)
  const mapping = secondary.hold('/orders/_mapping')
  await ui('select', 'orders')
  assert.equal((await mapping.arrived).status, 200)
  expect(await close(mapping, 'close mapping'), expectedA)
  passed('Close during handshake and Mapping releases the relevant sockets and preserves A')

  await key('ctrl-n')
  await ui('engine')
  const solr = await ui('engine')
  assert.equal(current(solr).engine, 2)
  assert.notEqual(solr.body, first.body)
  for (let i = 0; i < 3; i++) await key('ctrl-n')
  await snap('gp-connections-narrow', 670, 470)
  expect(await key('ctrl-pagedown'), { ...expectedA, connection: 1 })
  await native('-Width', 1366, '-Height', 768)
  const atEnd = await key('ctrl-pageup')
  while ((await ui()).connections.length > 1) {
    await ui('closeConnection')
    await ui('confirmConnection')
  }
  const last = await ui()
  expect(last, expectedA)
  assert.equal(current(last).session, current(first).session)
  await ui('closeConnection')
  const blank = await ui('confirmConnection')
  expect(blank, { target: '', basic: false, form: true, catalog: 0, canRun: false, body: first.body, passwordEmpty: true })
  assert.ok(blank.connection > atEnd.connection && blank.connections.length === 1 && blank.tabs.length === 1)
  snapshot('last replaced', blank)
  evidence.after = searches()
  assert.equal(evidence.after - evidence.before, 1)
  assert.equal(secondary.counts.searches, 3)
  assert.equal(secondary.counts.rejected, 1)
  assert.equal(secondary.counts.unexpected, 0)
  passed('Solr draft isolation, narrow connection overflow, cycling and fresh last workspace without additional searches')
}
