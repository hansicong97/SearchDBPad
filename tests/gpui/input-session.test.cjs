'use strict'

// node --test tests/gpui/input-session.test.cjs
// Simulated probe snapshots only. No GUI, keyboard, ES node or network.
const test = require('node:test')
const assert = require('node:assert/strict')
const inputSession = require('./input-session.cjs')

const mark = { composing: true, input: 'other' }
const commit = { input: 'expected' }
const run = { ...commit, sequence: 1, count: 1, state: 'running' }
const done = { ...run, state: 'success', matches: true }
const typing = [mark, commit, {}, mark, commit]

async function exercise(t, frames, mode = 'input') {
  const previous = process.env.SDBP_GP_MODE
  process.env.SDBP_GP_MODE = mode
  t.after(() => {
    if (previous === undefined) delete process.env.SDBP_GP_MODE
    else process.env.SDBP_GP_MODE = previous
  })
  const logs = []
  t.mock.method(console, 'log', (...args) => logs.push(args.join(' ')))
  let count = 0
  const commands = []
  const events = [{}, {}, ...frames]
  let index = 0
  const result = await inputSession({
    send: command => commands.push(command),
    wait: async () => {
      const snapshot = events[Math.min(index++, events.length - 1)]
      if (snapshot instanceof Error) throw snapshot
      count = snapshot.count ?? 0
      return {
        event: 'ui', target: 'orders', state: 'idle', composing: false,
        sequence: 0, input: 'empty', matches: false, ...snapshot
      }
    },
    searches: () => count,
    sleep: async () => {}
  })
  return { result, commands, logs }
}

test('explicit attended mode only', async t => {
  await assert.rejects(exercise(t, [], 'desktop'), /-Mode Input/)
})

test('prepares one valid query and caret, then only observes two compositions and one search', async t => {
  const { result, commands } = await exercise(t, [...typing, run, done])
  assert.equal(result.status, 'passed')
  assert.equal(result.candidateWindow, 'manual-observation-required')
  assert.equal(result.physicalKeys, 'not-verified')
  assert.equal(result.attempts, 1)
  assert.equal(result.searches, 1)
  assert.equal(result.noQueryDuringComposition, true)
  for (const key of ['firstMarked', 'firstCommit', 'returnedToEmpty', 'secondMarked', 'secondCommit', 'fiveExpectedHits']) {
    assert.equal(result[key], true)
  }
  const [edit, caret, ...poll] = commands
  assert.equal(edit.action, 'ui')
  assert.equal(edit.op, 'edit')
  assert.deepEqual(JSON.parse(edit.text), {
    query: { term: { 'user.profile.delivery.region': '' } }, sort: [{ created_at: 'desc' }]
  })
  assert.deepEqual(caret, { action: 'ui', op: 'caret', index: edit.text.indexOf('""') + 1 })
  assert.deepEqual(poll.slice(0, 6).map(item => item.step), [1, 1, 2, 3, 3, 4])
  for (const command of poll) assert.deepEqual(command, { action: 'ui', op: 'state', step: command.step })
})

test('another undo before submission allows retry with fresh composition evidence', async t => {
  const { result } = await exercise(t, [...typing, {}, mark, commit, done])
  assert.equal(result.status, 'passed')
  assert.equal(result.extraUndos, 1)
  assert.equal(result.searches, 1)
})

test('an extra undo discards earlier marked evidence for the second commit', async t => {
  const { result } = await exercise(t, [...typing, {}, commit, done])
  assert.equal(result.reason, 'marked-text-not-observed')
  assert.equal(result.secondMarked, false)
  assert.equal(result.fiveExpectedHits, true)
})

test('early submission still observes the response without crediting the undo sequence', async t => {
  const { result } = await exercise(t, [commit, run, done])
  assert.equal(result.status, 'failed')
  assert.equal(result.reason, 'query-before-confirmed-sequence')
  assert.equal(result.noQueryDuringComposition, null)
  assert.equal(result.searches, 1)
  assert.equal(result.fiveExpectedHits, true)
})

test('two marked edits, confirmations and undo with zero searches do not imply a query passed', async t => {
  const { result } = await exercise(t, typing)
  assert.equal(result.noQueryDuringComposition, true)
  assert.equal(result.searches, 0)
  assert.equal(result.attempts, 0)
  assert.equal(result.fiveExpectedHits, false)
  assert.equal(result.status, 'incomplete')
})

test('a search observed during second preedit fails even if the app has not reported it yet', async t => {
  const { result } = await exercise(t, [mark, commit, {}, mark, { ...mark, count: 1 }])
  assert.equal(result.noQueryDuringComposition, false)
  assert.equal(result.status, 'failed')
})

for (const [label, frames, status, reason] of [
  ['direct insertion without marked text', [commit, {}, commit, done], 'incomplete', 'marked-text-not-observed'],
  ['skipped undo', [mark, commit, done], 'failed', 'query-before-confirmed-sequence'],
  ['submit during preedit', [mark, { ...run, composing: true }], 'failed', 'query-before-confirmed-sequence'],
  ['attempt with no network', [mark, { sequence: 1 }], 'failed', 'query-before-confirmed-sequence'],
  ['extra edit instead of restoring empty', [mark, commit, { input: 'other' }], 'incomplete', 'intermediate-edit-before-empty'],
  ['third edit after reconfirmation', [...typing, mark], 'incomplete', 'changed-after-final-confirmation'],
  ['duplicate HTTP request', [...typing, done, { ...done, count: 2 }], 'failed', 'repeated-query'],
  ['duplicate app invocation', [...typing, done, { ...done, sequence: 2 }], 'failed', 'repeated-query'],
  ['unexpected hits', [...typing, { ...done, matches: false }], 'failed', 'unexpected-result'],
  ['missing HTTP request', [...typing, { ...done, count: 0 }], 'failed', 'unexpected-result'],
  ['changed target', [{ target: 'different' }], 'incomplete', 'unexpected-editor'],
  ['user closed window', [new Error('App exited 0 waiting for ui')], 'incomplete', 'window-closed'],
  ['unresponsive probe', [new Error('Timeout waiting for ui')], 'incomplete', 'probe-timeout'],
  ['bounded session without typing', [{}], 'incomplete', 'session-timeout']
]) {
  test(label, async t => {
    const { result } = await exercise(t, frames)
    assert.deepEqual([result.status, result.reason], [status, reason])
  })
}

test('does not copy input or raw errors to the report or console', async t => {
  const secret = 'sensitive-unexpected-input'
  const { result, logs } = await exercise(t, [{ ...mark, body: secret }, new Error(secret)])
  assert.equal(result.reason, 'probe-unavailable')
  assert.equal(JSON.stringify([result, logs]).includes(secret), false)
})
