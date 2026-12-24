'use strict'

// Run at the end of desktop.cjs with its isolated fixtures and real GPUI
// window. Keystrokes and marked text use GPUI dispatch, not a physical IME.
const assert = require('node:assert/strict')

module.exports = async ({ ui, send, wait, snap, native, sleep, hold, holdMapping, searches, passed, orderBody, report }) => {
  const before = searches()
  const evidence = report.tabs = {
    before, steps: [], input: 'GPUI synthetic keys and EntityInputHandler',
    serverTaskTermination: 'unmeasured'
  }
  const record = (label, state) => {
    const { tab, tabs, canRun, editorFocus, fieldFocus, filter, selection, confirm, json, expanded } = state
    evidence.steps.push({ label, tab, tabs, canRun, editorFocus, fieldFocus, filter, selection,
      confirm, json, expanded, searches: searches() })
  }
  const expect = (state, expected) => {
    for (const [name, value] of Object.entries(expected)) assert.deepEqual(state[name], value, name)
  }
  // Keyboard dispatch is deferred. Always observe a subsequent frame.
  async function key(text) {
    await ui('key', text)
    return ui()
  }
  async function until(label, test) {
    for (let i = 0; i < 60; ++i) {
      const state = await ui()
      if (test(state)) return state
      await sleep(50)
    }
    throw Error('Timeout waiting for ' + label)
  }
  async function runHeld() {
    const gate = hold()
    send({ action: 'run', waitLoading: true })
    assert.equal((await gate.arrived).status, 200)
    assert.equal((await wait('loading')).readonly, true)
    expect(await ui(), { tab: 2, state: 'running', editorFocus: true, canRun: false })
    return gate
  }

  const first = await ui()
  expect(first, { tab: 1, target: 'orders', state: 'success', total: 12, json: false })
  assert.deepEqual(JSON.parse(first.body), JSON.parse(orderBody))
  await ui('json')
  await key('alt-f')
  const region = 'user.profile.delivery.region'
  const original = { tab: 1, body: first.body, target: 'orders', total: 12, state: 'success',
    fields: [region], filter: 'delivery.region', fieldFocus: true, json: true }
  expect(await ui('filter', original.filter), original)
  expect(await ui('fields'), { editorFocus: true, fieldFocus: false })
  expect(await key('alt-f'), original)
  const fresh = await key('ctrl-t')
  expect(fresh, { tab: 2, target: 'orders', state: 'idle', filter: '', editorFocus: true,
    json: false, canRun: true })
  assert.deepEqual(JSON.parse(fresh.body), { query: { match_all: {} }, size: 20 })
  assert.ok(fresh.fields.includes(region) && fresh.fields.includes('status'))
  record('new', fresh)

  for (const invalid of ['{"size":', '{"q":1,"q":2}', '{"size":9007199254740993}', '{"size":1.0000000000000001}']) {
    await ui('edit', invalid)
    expect(await key('ctrl-shift-f'), { body: invalid, state: 'error' })
  }
  // Exercise byte offsets after CJK and a non-BMP character. Do not parse
  // and re-serialize the expected output (that would lose lexical precision).
  const literal = '上海😀北京🌏\\u5317[{},:]'
  const compact = '{"size":1.00e+2,"query":{"term":{"channel":"' + literal + '"}}}'
  const pretty = '{\n  "size": 1.00e+2,\n  "query": {\n    "term": {\n      "channel": "' + literal + '"\n    }\n  }\n}'
  const selection = body => {
    const start = Buffer.byteLength(body.slice(0, body.indexOf('北京')))
    return [start, start + Buffer.byteLength('北京🌏')]
  }
  await ui('edit', compact)
  const [start, end] = selection(compact)
  expect(await ui('caret', String(end), start), { selection: [start, end] })
  const formatted = await key('ctrl-shift-f')
  expect(formatted, { body: pretty, selection: selection(pretty), editorFocus: true })
  record('formatted selection', formatted)
  expect(await ui('insert', 'status'), { body: pretty.replace('北京🌏', 'status') })
  assert.equal((await key('ctrl-z')).body, pretty)
  assert.equal((await key('ctrl-z')).body, compact)
  assert.equal((await key('ctrl-y')).body, pretty)
  assert.equal(searches(), before)
  passed('Strict formatting preserves tokens and Unicode selection, field replacement and format undo separately')

  const head = '{"query":{"term":{"' + region + '":"'
  const tail = '"}},"sort":[{"created_at":"desc"}]}'
  await ui('edit', head + tail)
  await ui('preedit', 'beijing', head.length)
  for (const shortcut of ['ctrl-t', 'ctrl-tab', 'ctrl-shift-tab', 'ctrl-w', 'ctrl-shift-f', 'escape', 'ctrl-f', 'ctrl-enter']) {
    const marked = await key(shortcut)
    expect(marked, { tab: 2, composing: true, confirm: null, body: head + 'beijing' + tail })
    assert.equal(marked.tabs.length, 2, shortcut)
  }
  const committed = head + '北京' + tail
  expect(await ui('commit', '北京'), { body: committed, composing: false })
  const beijing = JSON.stringify(JSON.parse(committed), null, 2)
  const second = await key('ctrl-shift-f')
  expect(second, { body: beijing, editorFocus: true })
  expect(await key('ctrl-shift-tab'), original)
  expect(await key('ctrl-tab'), { tab: 2, body: beijing, selection: second.selection, editorFocus: true })
  assert.equal((await key('ctrl-z')).body, committed)
  assert.equal((await key('ctrl-z')).body, head + tail)
  assert.equal((await key('ctrl-y')).body, committed)
  assert.equal((await key('ctrl-y')).body, beijing)
  assert.equal(searches(), before)
  passed('Marked text guards tab and query shortcuts, independent filter focus, selection, undo and redo')

  const pending = await runHeld()
  expect(await key('ctrl-tab'), { ...original, canRun: false })
  expect(await key('ctrl-enter'), { ...original, canRun: false })
  const background = await key('escape')
  expect(background, { tab: 1, total: 12, canRun: false })
  assert.equal(background.tabs.find(t => t.id === 2).state, 'running')
  expect(await key('ctrl-t'), { tab: 3, target: 'orders', editorFocus: true, canRun: false })
  const target = 'sdbp-orders-c'
  await ui('select', target)
  const schema = await until('C mapping', s => s.fields.includes('only_on_c'))
  assert.ok(!schema.fields.includes(region))
  const query = '{"query":{"term":{"sku":"000777"}}}'
  const third = { tab: 3, body: query, target, editorFocus: true }
  await ui('edit', query)
  const blocked = await key('ctrl-enter')
  expect(blocked, { ...third, canRun: false, state: 'idle' })
  assert.equal(searches(), before + 1)
  record('background query', blocked)
  await snap('gp-tabs-background')
  const running = { tab: 2, state: 'running', target: 'orders', body: beijing, editorFocus: true, canRun: false }
  expect(await ui('tab', undefined, 2), running)
  expect(await ui('insert', 'status'), running)
  expect(await key('ctrl-tab'), { ...third, state: 'idle', canRun: false })
  pending.release()
  const finished = await until('background result', s => s.canRun)
  expect(finished, { ...third, state: 'idle' })
  expect(finished.tabs.find(t => t.id === 2), { state: 'success', total: 5, target: 'orders' })
  record('background success', finished)
  passed('One active query per session, edit and select on a sibling, background result routed to its owner')

  send({ action: 'ui', op: 'key', text: 'ctrl-enter' })
  const hit = await wait('success')
  assert.deepEqual([hit.total, hit.hits[0].fields.count], [1, 3])
  const expanded = { ...third, expanded: 0, total: 1, state: 'success', json: false }
  expect(await ui('expand', undefined, 0), expanded)
  const orders = await ui('tab', undefined, 2)
  expect(orders, { tab: 2, target: 'orders', body: beijing, editorFocus: true, total: 5,
    state: 'success', json: false, expanded: null })
  assert.ok(orders.fields.includes(region) && !orders.fields.includes('only_on_c'))
  assert.deepEqual(orders.tabs.map(t => [t.id, t.total]), [[1, 12], [2, 5], [3, 1]])
  record('three results', orders)
  await snap('gp-tabs-orders')
  await snap('gp-tabs-narrow', 670, 470)
  await native('-Width', 1366, '-Height', 768)
  expect(await ui('tab', undefined, 3), expanded)
  assert.equal(searches(), before + 2)
  passed('Three retained ES results with totals 12, 5 and 1, distinct Mapping, JSON and expanded row')

  expect(await key('ctrl-w'), { confirm: 3 })
  expect(await key('escape'), { ...expanded, confirm: null })
  await ui('tab', undefined, 2)
  const closing = await runHeld()
  expect(await ui('tab', undefined, 3), { ...expanded, canRun: false })
  const prompt = await ui('close', undefined, 2)
  expect(prompt, { confirm: 2 })
  record('confirm running close', prompt)
  await snap('gp-tabs-confirm')
  const sent = send({ action: 'ui', op: 'confirm' })
  const [, closed] = await Promise.all([wait('ui'), closing.closed])
  assert.ok(closed >= sent)
  evidence.disconnect = { sent, closed }
  const kept = await until('closed query and unlocked sibling', s => s.canRun && s.tabs.length === 2)
  expect(kept, { ...expanded, confirm: null })
  assert.deepEqual(kept.tabs.map(t => t.id), [1, 3])
  record('closed running tab', kept)
  send({ action: 'ui', op: 'key', text: 'ctrl-enter' })
  assert.equal((await wait('success')).hits[0].fields.count, 3)
  expect(await ui(), { ...third, total: 1, state: 'success' })
  assert.equal(searches(), before + 4)
  passed('Dismiss close with Escape, confirm a running background tab, observe HTTP disconnect and rerun sibling')

  expect(await ui('close', undefined, 1), { confirm: 1 })
  expect(await ui('confirm'), { ...third, total: 1, confirm: null })
  expect(await key('ctrl-w'), { confirm: 3 })
  const next = await ui('confirm')
  expect(next, { tab: 4, body: fresh.body, target: '', state: 'idle', editorFocus: true, canRun: false })
  assert.equal(next.tabs.length, 1)
  const last = await key('ctrl-w')
  expect(last, { tab: 5, confirm: null, state: 'idle', target: '', body: fresh.body })
  assert.equal(last.tabs.length, 1)
  record('new empty tab', last)
  evidence.after = searches()
  assert.equal(evidence.after, before + 4)
  passed('Dirty close confirmation, clean close and fresh last-tab replacement without ID reuse')

  // Hold only the response for C. "orders" must remain interactive and
  // its distinct fields must survive the late reply on subsequent frames.
  evidence.mapping = []
  async function pauseMapping() {
    const gate = holdMapping()
    expect(await ui('select', target), { tab: 6, target, fields: [] })
    const upstream = await gate.arrived
    assert.equal(upstream.status, 200)
    return { gate, upstream }
  }
  const ordersTab = tab => ({ tab, target: 'orders', state: 'idle', editorFocus: true,
    filter: '', body: fresh.body, fields: fresh.fields })
  async function releaseMapping(label, { gate, upstream }, tab) {
    const settled = await gate.release()
    const frames = []
    // A socket flush is not a GPUI callback. Check several subsequent
    // rendered states, including the observed interval in the evidence.
    for (let i = 0; i < 5; i++) {
      await sleep(40)
      const state = await ui()
      expect(state, ordersTab(tab))
      assert.equal(state.sequence, last.sequence)
      frames.push(state.at)
    }
    const delivery = gate.aborted ? { disconnected: settled } : { flushed: settled }
    evidence.mapping.push({ label, owner: 6, active: tab, upstream, ...delivery, frames })
  }

  await ui('select', 'orders')
  expect(await until('orders fields', s => s.fields.includes(region)), ordersTab(5))
  expect(await key('ctrl-t'), ordersTab(6))
  const switching = await pauseMapping()
  expect(await key('ctrl-tab'), ordersTab(5))
  await releaseMapping('switched', switching, 5)
  expect(await key('ctrl-tab'), { tab: 6, target })
  expect(await until('background Mapping', s => s.fields.includes('only_on_c')), { fields: schema.fields })
  passed('A delayed Mapping updates only its background tab')

  const changing = await pauseMapping()
  await ui('select', 'orders')
  expect(await until('changed target fields', s => s.fields.includes(region)), ordersTab(6))
  await releaseMapping('changed target', changing, 6)
  passed('A newer target on the same tab keeps its Mapping after the old reply')

  const removing = await pauseMapping()
  expect(await key('ctrl-w'), ordersTab(5))
  expect(await key('ctrl-t'), ordersTab(7))
  await releaseMapping('closed and replaced', removing, 7)
  const survivor = await key('ctrl-tab')
  expect(survivor, ordersTab(5))
  assert.deepEqual(survivor.tabs.map(t => t.id), [5, 7])
  evidence.after = searches()
  assert.equal(evidence.after, before + 4)
  passed('A closed tab cannot overwrite a new tab reusing its display position')
}
