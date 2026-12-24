'use strict'
// For the probe binary and newly created sibling fixture directories only.
// Use its normal GPUI event handlers. No grant, write or confirmation command.
const fs = require('node:fs')
const path = require('node:path')
const { createInterface } = require('node:readline')
const { spawn, execFile } = require('node:child_process')
const { promisify } = require('node:util')
const { setTimeout: delay } = require('node:timers/promises')
const assert = require('node:assert/strict')
const { once } = require('node:events')

async function withFixtureWindow({ run, base, report, pass, credential, form = false }, callback) {
  const folder = path.join(run, 'gp-1')
  const commands = path.join(folder, 'cmd.jsonl')
  const events = path.join(folder, 'events.jsonl')
  for (const file of [commands, events]) {
    if (pass !== 1) fs.renameSync(file, file + '.' + (pass - 1))
    fs.writeFileSync(file, '', { flag: 'wx' })
  }
  const exe = path.resolve(__dirname, '../../.orca/gpui-rc2/searchdbpad-gpui-probe.exe')
  const log = fs.openSync(path.join(run, 'probe-' + pass + '.log'), 'wx')
  const env = { ...process.env, SDBP_GP_DIR: folder, SDBP_LIVE_DIR: run, LOCALAPPDATA: folder, USERPROFILE: folder,
    SDBP_GP_URL: base, SDBP_GP_MODE: 'workbench' }
  // The shell resolves its standard per-user locations in the disposable
  // USERPROFILE. Do not expose the account's normal desktop to the picker.
  for (const dir of ['Desktop', 'Documents', 'Downloads', 'Pictures', 'AppData/Roaming', 'AppData/Local']) {
    fs.mkdirSync(path.join(folder, dir), { recursive: true })
  }
  env.APPDATA = path.join(folder, 'AppData/Roaming')
  delete env.SDBP_FIXTURE_SECRET
  delete env.SDBP_GP_TEST_AUTH
  if (credential) env.SDBP_GP_TEST_AUTH = credential
  const app = spawn(exe, [], {
    cwd: folder, stdio: ['ignore', log, log],
    env
  })
  fs.closeSync(log)
  let driver, replies, current, offset = 0, pending = []
  function send(data) {
    fs.appendFileSync(commands, JSON.stringify(data) + '\n')
  }
  async function wait(type, timeout = 12000) {
    const end = Date.now() + timeout
    do {
      assert.equal(app.exitCode, null, 'Test app exited')
      const lines = fs.readFileSync(events, 'utf8').split('\n')
      while (offset < lines.length - 1) pending.push(JSON.parse(lines[offset++]))
      const idx = pending.findIndex(e => e.event === type || e.event === 'error')
      if (idx >= 0) {
        const [e] = pending.splice(idx, 1)
        assert.equal(e.event, type, 'Unexpected query error')
        return e
      }
      await delay(12)
    } while (Date.now() < end)
    throw Error('Timed out waiting for ' + type)
  }
  async function ui(op = 'state', extra = {}) {
    send({ action: 'ui', op, ...extra })
    current = await wait('ui')
    return current
  }
  async function settle(condition = () => true, message = 'desktop state', timeout = 15000) {
    const until = Date.now() + timeout
    do {
      const s = await ui()
      if (!s.studio.busy && condition(s.studio, s)) return s
      await delay(35)
    } while (Date.now() < until)
    throw Error('Did not reach ' + message)
  }
  async function input(extra) {
    await ui('studio', extra)
    return settle()
  }
  async function key(text) {
    await ui('key', { text })
    return settle()
  }
  async function runQuery(query) {
    send({ action: 'run', body: query && JSON.stringify(query, null, 2) })
    const result = await wait('success')
    await settle()
    return result
  }
  async function acknowledgement(expected, ms = 4000) {
    const reply = await Promise.race([replies.next(), delay(ms, null, { ref: false })])
    assert.equal(reply?.value, expected, 'Window driver exited or failed')
  }
  async function mouse(x, y, wheel = 0) {
    driver.stdin.write([Math.round(x), Math.round(y), wheel].join(',') + '\n')
    await acknowledgement('ok')
    await delay(wheel ? 145 : 75)
  }
  async function hover(name, wheel = 0) {
    const { studio: v } = await ui()
    const [x, y, w, h] = v.buttons[name]
    const point = [Math.round(x + w / 2), Math.round(y + h / 2), wheel]
    if (wheel) return mouse(...point)
    driver.stdin.write('hover,' + point.join(',') + '\n')
    await acknowledgement('ok')
    await delay(850)
  }
  async function askClose() {
    driver.stdin.write('close\n')
    await acknowledgement('ok')
    return settle(v => v.exit === true, 'window close guard', 2500)
  }
  async function click(name, busy = false) {
    for (let i = 0; i < 16; i++) {
      const { studio: v } = await ui()
      const rect = v.buttons[name]
      if (!rect && i < 2) { await delay(50); continue }
      assert.ok(rect, 'No button ' + name)
      const [x, y, w, h] = rect
      const cx = x + w / 2, cy = y + h / 2
      const bottom = v.height - (v.page === null ? 0 : 42)
      assert.ok(w > 0 && h > 0 && cx > 0 && cx < v.width, 'Bad x for ' + name)
      if (v.page !== null && name !== 'studio-back' && name !== 'studio-access' &&
          (cy > bottom || cy < 61)) {
        await mouse(name.startsWith('studio-nav-') ? 70 : v.width * 0.67, v.height / 2, cy < 61 ? 2 : -2)
        continue
      }
      assert.ok(cy > 0 && cy < v.height, 'Bad y for ' + name)
      await mouse(cx, cy)
      report.clicks++
      return busy ? ui() : settle()
    }
    throw Error('Cannot scroll to ' + name)
  }
  async function picker(action) {
    const tls = report.mode === 'Tls'
    assert.ok((tls ? ['authority', 'invalid'] : ['open', 'save', 'cancel']).includes(action))
    assert.equal(pass, 1)
    assert.ok(['Workbench','Picker','Tls'].includes(report.mode))
    const { studio: v } = await ui()
    assert.equal(v.page, tls ? null : 9)
    assert.ok(!v.busy && !v.prompt)
    const [x, y, width, height] = v.buttons[tls ? 'tls-authority' : 'choose-path']
    await mouse(x + width / 2, y + height / 2)
    report.clicks++
    driver.stdin.write('picker-' + action + '\n')
    await acknowledgement('picked', 11000)
    await delay(210)
    if (tls) await settle(s => action === 'invalid' ? s.page === null : s.prompt, 'certificate check', 8000)
    else await settle(s => s.page === 9 && 'choose-path' in s.buttons, 'returned from native picker', 8000)
  }
  async function chooseSettings() {
    const v = (await ui()).studio
    const [x, y, width] = v.buttons['file-menu']
    // GPUI Kit draws this menu in the client's own HWND. Item 5, including
    // the leading separator. Coordinates are in logical (DPI-aware) pixels.
    await mouse(x + width / 2, y + 164)
    report.clicks++
    return settle(s => s.page === 13, 'File / Settings', 2500)
  }
  async function drag(name, delta) {
    const { studio: v } = await ui()
    const [x, y, w, h] = v.buttons[name]
    const startX = Math.round(x + w / 2)
    assert.ok(startX + delta > 0 && startX + delta < v.width)
    await promisify(execFile)('pwsh.exe', ['-NoProfile', '-File', path.join(__dirname, 'window.ps1'),
      '-AppPid', String(app.pid), '-DragX', String(startX), '-DragY', String(Math.round(y + h / 2)),
      '-OffsetX', String(delta)], { windowsHide: true, timeout: 15000 })
    await delay(90)
    return settle()
  }
  async function shot(name, width, height) {
    const capture = path.join(run, name + '.png')
    const args = ['-NoProfile', '-File', path.join(__dirname, 'window.ps1'), '-AppPid', String(app.pid), '-Capture', capture]
    if (width) args.push('-Width', String(width), '-Height', String(height))
    await delay(105)
    const { stdout } = await promisify(execFile)('pwsh.exe', args, { windowsHide: true, timeout: 16000 })
    report.screens.push({ name, ...JSON.parse(stdout) })
  }
  try {
    const ready = await wait(form ? 'form' : 'ready', 35000)
    if (!form) assert.ok(ready.schema)
    driver = spawn('pwsh.exe', ['-NoProfile', '-File', path.join(__dirname, 'window-driver.ps1'), '-AppPid', String(app.pid)],
      { windowsHide: true, stdio: ['pipe', 'pipe', 'inherit'] })
    replies = createInterface({ input: driver.stdout })[Symbol.asyncIterator]()
    await acknowledgement('ready')
    await settle()
    await callback({ ready, picker, hover, askClose, click, chooseSettings, drag, shot, key, ui, input, runQuery, wait, settle, read: () => current })
    await settle(v => !v.dirty, 'persistence')
  } catch (err) {
    if (current) {
      const { buttons, ...info } = current.studio
      console.log('State at failure', { ...info, controls: Object.keys(buttons), clicks: report.clicks })
      if (!form && app.exitCode === null) await shot('failure').catch(() => {})
    }
    throw err
  } finally {
    if (driver) driver.stdin.end()
    if (app.exitCode === null) {
      const closed = once(app, 'exit')
      send({ action: 'quit' })
      if (!await Promise.race([closed, delay(6000, null, { ref: false })])) {
        app.kill()
        await closed
        throw Error('Probe failed to exit')
      }
    }
    assert.equal(app.exitCode, 0)
  }
}

module.exports = { withFixtureWindow }
