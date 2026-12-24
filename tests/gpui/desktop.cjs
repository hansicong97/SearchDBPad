'use strict'

// The workbench handles ui commands on its GPUI event loop. Only window.ps1
// drives native window sizing, pointer messages, UTF-16 messages and captures.
// Run via gp.ps1 -Mode Desktop, separately from the latency measurement.
const assert = require('node:assert/strict')
const { execFile } = require('node:child_process')
const fs = require('node:fs')
const path = require('node:path')
const { promisify } = require('node:util')

module.exports = async ({ pid, send, wait, dir, sleep, searches, hold, holdMapping, deny, simulateLarge, orderBody, secondary }) => {
  const report = {
    checks: [], attention: [], captures: [],
    keyboard: 'GPUI synthetic key dispatch',
    input: 'Win32 WM_CHAR, no IME composition',
    sizing: 'Requested client sizes in logical pixels, native system DPI unchanged',
    virtual: { source: 'simulated HTTP response, visible indices zero-based and end-exclusive' }
  }
  const save = () => fs.writeFileSync(path.join(dir, 'gp-desktop-progress.json'), JSON.stringify(report, null, 2))
  const passed = label => {
    report.checks.push(label)
    console.log('PASS', label)
    save()
  }
  async function optional(label, check) {
    try {
      await check()
      passed(label)
    } catch (error) {
      report.attention.push({ label, error: error.message.slice(0, 300) })
      console.warn('CHECK', label, error.message.slice(0, 300))
      save()
    }
  }
  async function native(...args) {
    const { stdout } = await promisify(execFile)('pwsh.exe', [
      '-NoProfile', '-NonInteractive', '-File', path.join(__dirname, 'window.ps1'),
      '-AppPid', String(pid), ...args.map(String)
    ], { windowsHide: true, timeout: 30000 })
    return JSON.parse(stdout.trim().split('\n').at(-1))
  }
  async function ui(op = 'state', text, index) {
    send({ action: 'ui', op, text, index })
    return wait('ui')
  }
  async function snap(label, width, height) {
    const file = label + '.png'
    const full = path.join(dir, file)
    const args = width ? ['-Width', width, '-Height', height] : []
    await sleep(180)
    const { width: w, height: h, scale } = await native(...args, '-Capture', full)
    const png = fs.readFileSync(full)
    assert.equal(png.readUInt32BE(16), w)
    assert.equal(png.readUInt32BE(20), h)
    const { target, theme, visible, state, drawer, left, right, split, expanded, json } = await ui()
    report.captures.push({ file, requested: width && [width, height], pixels: [w, h], scale,
      target, theme, visible, state, drawer, left, right, split, expanded, json, requests: searches() })
    if (width && (Math.abs(width * scale - w) > 1 || Math.abs(height * scale - h) > 1)) {
      report.attention.push({ label, error: 'Window size constrained. See measured client size.' })
    }
    save()
    console.log('PNG', file, w, h, 'DPI', scale * 96)
  }

  await native('-Width', 1366, '-Height', 768)
  await ui('theme', 'light')
  send({ action: 'run', target: 'orders', body: '{\n  "query": { "match_none": {} }\n}' })
  const empty = await wait('success')
  assert.equal(empty.total, 0)
  assert.equal((await ui()).target, 'orders')
  await snap('gp-empty')
  passed('ES 8.6.1: selected orders and empty match_none result')

  const prefix = '{\n  "query": { "bool": {\n    "filter": [\n      { "term": { '
  const suffix = ': "failed" } },\n      { "range": { "created_at": { "gte": "now-1d" } } }\n    ]\n  } },\n  "sort": [{ "created_at": "desc" }]\n}'
  await optional('GPUI Alt+F focuses Schema filter', async () => {
    await ui('key', 'alt-f')
    report.fieldFocus = (await ui()).fieldFocus
    assert.equal(report.fieldFocus, true)
  })
  const nested = await ui('filter', 'delivery.region')
  assert.ok(nested.fields.includes('user.profile.delivery.region'))
  report.filtered = nested.fields
  await snap('gp-field-search')
  const status = await ui('filter', 'status')
  assert.ok(status.fields.includes('status'))
  await ui('edit', prefix)
  const inserted = await ui('insert', 'status')
  assert.equal(inserted.body, prefix + '"status"')
  const body = inserted.body + suffix
  assert.deepEqual(JSON.parse(body), JSON.parse(orderBody))
  await ui('filter', '')
  assert.equal((await ui('edit', body)).body, body)
  passed('Live Mapping: nested field filter and quoted status token inserted at cursor')

  const before = searches()
  send({ action: 'ui', op: 'key', text: 'ctrl-enter' })
  const result = await wait('success')
  assert.deepEqual([result.total, result.relation, result.hits.length, result.hits[0].id], [12, 'eq', 10, 'ORD-20716'])
  assert.equal(searches(), before + 1)
  report.order = { body, total: result.total, ids: result.hits.map(h => h.id) }
  await snap('gp-orders-light-1366x768', 1366, 768)
  await ui('expand', undefined, 0)
  await snap('gp-document')
  assert.equal(report.captures.at(-1).expanded, 0)
  await ui('expand', undefined, 0)
  await ui('json')
  await snap('gp-json')
  assert.equal(report.captures.at(-1).json, true)
  await ui('json')
  const table = await ui()
  assert.deepEqual([table.json, table.expanded], [false, null])
  assert.equal(searches(), before + 1)
  report.reuse = { before, after: searches() }
  passed('GPUI Ctrl+Enter, 12 matches, 10 returned, document and JSON without another HTTP search')

  assert.equal((await ui('theme', 'dark')).theme, 'dark')
  await snap('gp-orders-dark-1536x864', 1536, 864)
  await snap('gp-orders-dark-1093x614', 1093, 614)
  assert.equal((await ui('theme', 'light')).theme, 'light')
  await snap('gp-orders-light-911x512', 911, 512)
  await optional('Narrow Schema drawer opens and closes', async () => {
    const initial = await ui()
    if (!initial.drawer) await ui('fields')
    await snap('gp-fields-drawer')
    const open = await ui()
    await ui('fields')
    assert.equal(open.drawer, true)
    assert.equal((await ui()).drawer, false)
  })
  await snap('gp-orders-light-670x470', 670, 470)
  assert.equal(searches(), before + 1)
  passed('Light and dark themes, window resize, no query during layout changes')

  await native('-Width', 1366, '-Height', 768)
  const gate = hold()
  send({ action: 'run', waitLoading: true })
  const upstream = await gate.arrived
  assert.equal(upstream.status, 200)
  report.loading = await wait('loading')
  assert.equal(report.loading.readonly, true)
  assert.equal((await ui()).state, 'running')
  await snap('gp-loading')
  send({ action: 'ui', op: 'key', text: 'escape' })
  const [cancelled, closed] = await Promise.all([wait('cancelled'), gate.closed])
  assert.equal((await ui()).state, 'cancelled')
  report.disconnect = { esResponseAt: upstream.at, uiAt: cancelled.at, clientClosedAt: closed, esTask: 'unmeasured' }
  await snap('gp-cancelled')
  passed('GPUI Escape while proxy held ES response, cancelled UI and observed client disconnect')

  // Issue the next query immediately after the terminal frame. Do not wait
  // for the proxy's disconnect first. A late completion must never win.
  report.reruns = []
  for (const waitLoading of [false, true, false, true]) {
    const initial = await ui()
    const before = searches()
    const held = hold()
    send({ action: 'run', body: orderBody, waitLoading })
    assert.equal((await held.arrived).status, 200)
    if (waitLoading) assert.equal((await wait('loading')).readonly, true)
    const sent = send({ action: 'cancel' })
    send({ action: 'cancel' })
    const terminal = await wait('cancelled')
    const next = send({ action: 'run', body: '{"query":{"match_none":{}}}' })
    const [result, closed] = await Promise.all([wait('success'), held.closed])
    const final = await ui()
    assert.ok(closed >= sent)
    assert.deepEqual([result.total, result.hits, final.state], [0, [], 'success'])
    assert.equal(final.sequence, initial.sequence + 2)
    assert.equal(searches(), before + 2)
    report.reruns.push({ waitLoading, sent, stopped: terminal.at, closed, next,
      end: result.at, sequence: final.sequence, via: terminal.timeline.via })
  }
  await ui('edit', orderBody)
  passed('Repeated stop and immediate rerun returns only the new result, before and after loading')

  const countBeforeEdit = searches()
  const edit = '{ "query": { "match_none": {} } }'
  send({ action: 'run', editBeforeFrame: edit })
  const stale = await wait('error')
  assert.match(stale.message, /已忽略旧结果/)
  assert.equal((await ui()).body, edit)
  assert.equal(searches(), countBeforeEdit + 1)
  await ui('edit', orderBody)
  passed('Edit before first loading frame preserves new DSL and rejects stale result')

  deny(true)
  send({ action: 'run' })
  const error = await wait('error')
  deny(false)
  assert.ok(error.message && !JSON.stringify(error).includes('private-fixture'))
  assert.equal((await ui()).state, 'error')
  await snap('gp-denied')
  passed('Proxy HTTP 403 with fixed public error')

  simulateLarge(true)
  send({ action: 'run', body: '{\n  "query": { "match_all": {} },\n  "size": 10000\n}' })
  const large = await wait('success')
  simulateLarge(false)
  assert.equal(large.total, 10000)
  const largeCount = searches()
  report.virtual.total = large.total
  async function visible(index) {
    for (let i = 0; i < 25; i++) {
      await sleep(60)
      const { visible: range } = await ui()
      const [start, end] = range
      if (start <= index && index < end) {
        assert.ok(start >= 0 && end <= 10000 && end - start < 100, 'Expected viewport-sized row window')
        return range
      }
    }
    throw Error('Missing visible row ' + index)
  }
  report.virtual.first = await visible(0)
  for (const [label, index] of [['middle', 4999], ['end', 9999]]) {
    await ui('scroll', undefined, index)
    report.virtual[label] = await visible(index)
    await snap('gp-10000-' + label)
  }
  assert.equal(searches(), largeCount)
  passed('Simulated 10,000 rows: first, 5000th and last row in bounded GPUI ranges without refetch')
  await optional('GPUI Ctrl+Alt+Home and Ctrl+Alt+End navigate the simulated rows', async () => {
    await ui('key', 'ctrl-alt-home')
    report.virtual.homeKey = await visible(0)
    await ui('key', 'ctrl-alt-end')
    report.virtual.endKey = await visible(9999)
    assert.equal(searches(), largeCount)
  })

  await optional('Win32 WM_CHAR UTF-16 text delivery only', async () => {
    await ui('edit', '')
    await native('-Chinese')
    await sleep(240)
    report.wmChar = (await ui()).body
    await snap('gp-chinese-text')
    assert.equal(report.wmChar, '北京订单')
  })
  // Keep even the pinyin drafts valid DSL: a stray submission would reach ES.
  const head = '{\n  "query": {\n    "term": { "user.profile.delivery.region": "'
  const tail = '" }\n  },\n  "sort": [{ "created_at": "desc" }]\n}'
  const draft = head + tail
  await optional('Simulated editor preedit, Enter guards, commit, undo, cancellation and one explicit ES query', async () => {
    const initial = await ui('edit', draft)
    const before = searches()
    const steps = []
    report.composition = {
      input: 'Simulated GPUI EntityInputHandler marked text, no Windows candidate window or physical IME',
      before, initialSequence: initial.sequence, steps
    }
    assert.equal(initial.composing, false)
    assert.ok(Number.isSafeInteger(initial.sequence))
    async function check(label, token, marked) {
      const { body, composing, sequence, state } = await ui()
      steps.push({ label, body, composing, sequence, state, requests: searches() })
      save()
      assert.equal(body, head + token + tail, label)
      assert.equal(composing, marked, label)
      assert.equal(sequence, initial.sequence, label)
      assert.equal(searches(), before, label)
    }
    await ui('preedit', 'bei', head.length)
    await check('start', 'bei', true)
    await ui('preedit', 'beijing')
    await check('update', 'beijing', true)
    for (const key of ['ctrl-enter', 'enter']) {
      await ui('key', key)
      await check(key, 'beijing', true)
    }
    await snap('gp-preedit')
    await ui('commit', '北京')
    await check('commit', '北京', false)
    await ui('key', 'ctrl-z')
    await check('undo composition', '', false)
    await ui('preedit', 'quxiao', head.length)
    await check('new preedit', 'quxiao', true)
    await ui('commit', '')
    await check('discard preedit', '', false)
    await ui('preedit', 'beijing', head.length)
    await ui('commit', '北京')
    await check('confirmed', '北京', false)
    send({ action: 'ui', op: 'key', text: 'ctrl-enter' })
    const result = await wait('success')
    const ids = result.hits.map(hit => hit.id)
    const final = await ui()
    Object.assign(report.composition, { ids, after: searches(), finalSequence: final.sequence })
    assert.equal(result.total, 5)
    assert.deepEqual(ids, [20716, 20713, 20710, 20707, 20704].map(id => 'ORD-' + id))
    assert.equal(final.sequence, initial.sequence + 1)
    assert.equal(searches(), before + 1)
    await snap('gp-composed')
  })
  report.undo = {}
  for (const outcome of ['success', 'cancelled']) {
    await optional('GPUI Ctrl+Z / Ctrl+Y across read-only loading and ' + outcome, async () => {
      // Seed just the empty template. From the commit through the last redo,
      // never set the editor value or focus it again, even after a failed undo.
      const initial = await ui('edit', draft)
      const entry = report.undo[outcome] = {
        before: searches(), initialSequence: initial.sequence, passed: false
      }
      const committed = head + '北京' + tail
      const marked = await ui('preedit', 'beijing', head.length)
      assert.equal(marked.composing, true)
      assert.equal(marked.body, head + 'beijing' + tail)
      const edit = await ui('commit', '北京')
      assert.equal(edit.composing, false)
      assert.equal(edit.body, committed)
      async function roundTrip(stage, n) {
        const steps = entry[stage] = []
        for (const key of ['ctrl-z', 'ctrl-y']) {
          await ui('key', key)
          const { body, composing, sequence } = await ui()
          steps.push({ key, body, composing, sequence, requests: searches() })
        }
        assert.equal(steps[0].body, draft, stage + ' Ctrl+Z must remove the commit')
        assert.equal(steps[1].body, committed, stage + ' Ctrl+Y must restore the commit')
        for (const step of steps) {
          assert.equal(step.composing, false)
          assert.equal(step.sequence, initial.sequence + n)
          assert.equal(step.requests, entry.before + n)
        }
      }
      await roundTrip('control', 0)
      const gate = hold()
      send({ action: 'run', waitLoading: true })
      entry.upstream = await gate.arrived
      entry.loading = await wait('loading')
      if (outcome === 'success') {
        gate.release()
        const result = await wait('success')
        entry.total = result.total
        assert.equal(result.total, 5)
      } else {
        const sent = send({ action: 'ui', op: 'key', text: 'escape' })
        const [, closed] = await Promise.all([wait('cancelled'), gate.closed])
        entry.disconnect = { sent, closed }
        assert.ok(closed >= sent)
      }
      assert.equal(entry.upstream.status, 200)
      assert.equal(entry.loading.readonly, true)
      const terminal = await ui()
      entry.state = terminal.state
      entry.after = searches()
      assert.equal(terminal.state, outcome)
      assert.equal(terminal.body, committed)
      assert.equal(terminal.sequence, initial.sequence + 1)
      assert.equal(entry.after, entry.before + 1)
      await roundTrip('restored', 1)
      entry.passed = true
    })
  }
  send({ action: 'run', body })
  assert.equal((await wait('success')).total, 12)
  report.drag = {}
  const size = await native()
  const w = size.width / size.scale
  const h = size.height / size.scale
  for (const key of ['left', 'right', 'split']) {
    await optional('Win32 divider drag: ' + key, async () => {
      const start = (await ui())[key]
      const x = key === 'left' ? start + 2 : key === 'right' ? w - start - 2 : w / 2
      const y = key === 'split' ? 54 + (h - 84) * start + 2 : 240
      const offset = key === 'right' ? -36 : 36
      await native('-DragX', Math.round(x), '-DragY', Math.round(y), key === 'split' ? '-OffsetY' : '-OffsetX', offset)
      await sleep(240)
      const end = (await ui())[key]
      report.drag[key] = { start, end, x, y, offset }
      const delta = (end - start) * (key === 'split' ? h - 84 : 1)
      assert.ok(delta > 5 && delta < 50, 'Pane did not follow the drag')
    })
  }
  await snap('gp-split')
  if ((await ui()).tabs) {
    await require('./tabs.cjs')({ ui, send, wait, snap, native, sleep, hold, holdMapping, searches, passed, orderBody, report })
  }
  if ((await ui()).connections) {
    await require('./connections.cjs')({ ui, send, wait, snap, native, sleep, hold, searches, passed, orderBody, report, secondary })
  }
  return report
}
