'use strict'

// Opt-in, attended mode. The probe classifies the document in memory before
// emitting each snapshot. Never persist or print arbitrary editor text here.
const head = '{\n  "query": {\n    "term": { "user.profile.delivery.region": "'
const tail = '" }\n  },\n  "sort": [{ "created_at": "desc" }]\n}'
const interval = 150
const limit = 180000

module.exports = async function inputSession({ send, wait, searches, sleep }) {
  if (process.env.SDBP_GP_MODE !== 'input') throw Error('Requires explicit -Mode Input')
  const result = {
    status: 'incomplete', candidateWindow: 'manual-observation-required',
    inputMethod: 'not-detected', physicalKeys: 'not-verified',
    firstMarked: false, firstCommit: false, returnedToEmpty: false,
    secondMarked: false, secondCommit: false, fiveExpectedHits: false,
    noQueryDuringComposition: null,
    attempts: 0, searches: 0, extraUndos: 0
  }
  function finish(status, reason) {
    result.status = status
    result.reason = reason
    console.log('人工输入观测', status, reason)
    return result
  }
  async function ui(op, fields = {}) {
    send({ action: 'ui', op, ...fields })
    return wait('ui', 5000)
  }
  function valid(sample) {
    return sample?.target === 'orders' && typeof sample.composing === 'boolean'
      && Number.isSafeInteger(sample.sequence) && sample.sequence >= 0
      && ['empty', 'expected', 'other'].includes(sample.input)
      && ['idle', 'running', 'success', 'error', 'cancelled'].includes(sample.state)
  }
  try {
    console.log('这是人工输入法验收。请仅输入指定的合成样例，勿输入个人信息。')
    const draft = await ui('edit', { text: head + tail })
    if (!valid(draft) || draft.input !== 'empty') return finish('incomplete', 'unexpected-editor')
    const initial = await ui('caret', { index: head.length })
    if (!valid(initial) || initial.state !== 'idle' || initial.input !== 'empty' || initial.composing ||
        initial.sequence !== 0 || searches() !== 0) return finish('incomplete', 'unexpected-start')
    console.log('可以开始。光标已置于订单地区的空引号内。每一步请停留约一秒。')
    console.log('1. 用实体键盘输入 beijing，观察候选窗位置，稍等后选中“北京”。')
    console.log('2. 按一次 Ctrl+Z 撤销至空引号。再次输入 beijing，稍等后选中“北京”。')
    console.log('3. 确认选词已结束，再按一次 Ctrl+Enter。请勿提前运行。')
    console.log('候选窗、输入法名称和实际按键需要人工确认。可关窗结束，最多等待 3 分钟。')
    const deadline = performance.now() + limit
    let stable = 0
    let missingUndo = false
    for (let i = 0; i < limit / interval && performance.now() < deadline; i++) {
      await sleep(interval)
      const step = result.secondCommit ? 4 : result.returnedToEmpty ? 3 : result.firstCommit ? 2 : 1
      const sample = await ui('state', { step })
      if (!valid(sample)) return finish('incomplete', 'unexpected-editor')
      const count = searches()
      if (!Number.isSafeInteger(count) || count < 0) return finish('incomplete', 'missing-request-count')
      result.attempts = sample.sequence
      result.searches = count
      if (count || sample.sequence || sample.state !== 'idle') {
        if (sample.composing || sample.input !== 'expected' || !result.firstCommit) {
          result.noQueryDuringComposition = false
          return finish('failed', 'query-before-confirmed-sequence')
        }
        // If a user ran the committed text without the full undo sequence,
        // still observe the actual result. This cannot pass the strict check.
        if (!result.secondCommit) missingUndo = true
        if (count > 1 || sample.sequence > 1) return finish('failed', 'repeated-query')
        if (sample.state === 'error' || sample.state === 'cancelled') return finish('failed', 'query-not-completed')
        if (sample.state !== 'success') continue
        if (sample.matches !== true || count !== 1 || sample.sequence !== 1) return finish('failed', 'unexpected-result')
        result.fiveExpectedHits = true
        // Continue observing briefly so an accidental second run cannot pass.
        if (++stable < 6) continue
        if (missingUndo) return finish('failed', 'query-before-confirmed-sequence')
        if (!result.firstMarked || !result.secondMarked) return finish('incomplete', 'marked-text-not-observed')
        return finish('passed', 'editor-sequence-and-one-query')
      }
      if (result.secondCommit && !sample.composing && sample.input === 'empty') {
        // A second undo before any request is recoverable. Do not credit
        // the removed composition as evidence for the submitted text.
        result.extraUndos++
        result.secondCommit = false
        result.secondMarked = false
        result.noQueryDuringComposition = null
        console.log('已再次恢复为空，请重新组词并确认后运行。')
        continue
      }
      if (result.secondCommit && (sample.composing || sample.input !== 'expected')) {
        return finish('incomplete', 'changed-after-final-confirmation')
      }
      if (sample.composing) {
        if (!result.firstCommit) result.firstMarked = true
        else if (result.returnedToEmpty) result.secondMarked = true
        continue
      }
      if (!result.firstCommit && sample.input === 'expected') {
        result.firstCommit = true
        console.log('已观察到首次确认，请按一次 Ctrl+Z。')
      } else if (result.firstCommit && !result.returnedToEmpty) {
        if (sample.input === 'other') return finish('incomplete', 'intermediate-edit-before-empty')
        if (sample.input === 'empty') {
          result.returnedToEmpty = true
          console.log('已观察到文本恢复为空，请再次组词。')
        }
      } else if (result.returnedToEmpty && !result.secondCommit && sample.input === 'expected') {
        result.secondCommit = true
        if (result.firstMarked && result.secondMarked) result.noQueryDuringComposition = true
        console.log('已观察到再次确认，请按一次 Ctrl+Enter。')
      }
    }
    return finish('incomplete', 'session-timeout')
  } catch (error) {
    // The outer gp.cjs finally block owns the app and disposable node.
    if (/^App exited/.test(error?.message) ||
        (error?.code === 'ERR_ASSERTION' && error.expected === null && Number.isInteger(error.actual))) {
      return finish('incomplete', 'window-closed')
    }
    return finish('incomplete', /^Timeout/.test(error?.message) ? 'probe-timeout' : 'probe-unavailable')
  }
}
