'use strict'

// Drive only a process created here. Neither the mock nor the live-server
// route makes state files, command arguments or a test API available to GPUI.
const assert = require('node:assert/strict')
const { spawn, execFile } = require('node:child_process')
const { once } = require('node:events')
const fs = require('node:fs')
const path = require('node:path')
const { setTimeout: sleep } = require('node:timers/promises')
const { promisify } = require('node:util')

function checkRows(screen, rows, { checkTabs = true, checkConnections = true, checkKeys = true } = {}) {
  assert.equal(rows.length, 4)
  const status = rows.map(o => o.status)
  const blank = Array(rows.length).fill('unknown')
  assert.deepEqual(screen.markers, status, 'Unexpected status dot sequence')
  if (checkTabs) {
    assert.deepEqual(screen.tabs, { created: blank, first: status, second: blank, closed: status },
      'Creating and closing an empty tab must leave the first result intact')
    if (checkConnections) {
      assert.deepEqual(screen.connections, { created: blank, first: status, second: blank, restored: status },
        'Switching between a new connection and the query must preserve only the first result')
    }
  }
  if (checkKeys) {
    const extents = screen.keyExtents
    assert.equal(extents.length, rows.length)
    const order = rows.map((row,i) => ({ length: row.id.length, extent: extents[i] })).sort((a,b)=>a.length-b.length)
    assert.ok(order[0].extent > 10 && order.every((row,i)=>!i || row.extent>order[i-1].extent),
      'The visible primary key widths must follow the actual response order')
  }
}

async function drive({ executable, dir, engine, endpoint, report, error, checkTabs = true, checkConnections = true, live = false, layout }) {
  const profile = path.join(dir, 'profile-' + engine)
  fs.mkdirSync(profile)
  const env = { ...process.env, LOCALAPPDATA: profile, APPDATA: profile, USERPROFILE: profile }
  for (const key of Object.keys(env)) {
    if (/^SDBP_/i.test(key)) delete env[key]
  }
  if (layout) env.SDBP_TEST_LAYOUT_DPI = String(layout.dpi)
  const child = spawn(executable, [], { cwd: path.dirname(executable), env, stdio: 'ignore' })
  await once(child, 'spawn')
  const exited = once(child, 'exit')
  async function step(name, expectedRequests) {
    assert.equal(child.exitCode, null, 'App exited before ' + name)
    const { stdout } = await promisify(execFile)('pwsh.exe', [
      '-NoProfile', '-NonInteractive', '-File', path.join(__dirname, 'package-window.ps1'),
      '-AppPid', String(child.pid), '-Executable', executable, '-Step', name, '-OutputDir', dir,
      '-Endpoint', endpoint, '-Engine', engine, ...(checkTabs && name === 'Results' ? ['-CheckTabs'] : []),
      ...(checkConnections && name === 'Results' ? ['-CheckConnections'] : []),
      ...(live && name === 'Results' ? ['-CheckPrimary'] : []),
      ...(layout ? ['-LayoutDpi',String(layout.dpi),'-LayoutWidth',String(layout.width)] : [])
    ], { windowsHide: true, timeout: 30000 })
    if (name === 'Close') return
    const details = JSON.parse(stdout)
    report.native.push(details)
    const deadline = performance.now() + (live ? 20000 : 9000)
    while (!error() && report.requests.length < expectedRequests && performance.now() < deadline) await sleep(40)
    if (error()) throw error()
    assert.equal(report.requests.length, expectedRequests, 'Wrong HTTP request count after ' + name)
    console.log(engine, name, report.requests.at(-1))
    return details
  }
  try {
    await step('Connect', 2)
    await step('Select', 3)
    await step('Run', 4)
    return await step('Results', 4)
  } finally {
    try {
      await step('Close')
      const code = await Promise.race([exited.then(([code]) => code), sleep(7000, 'timeout', { ref: false })])
      assert.equal(code, 0, 'Expected normal exit on WM_CLOSE')
      report.exitCode = code
    } finally {
      if (child.exitCode === null) child.kill()
    }
  }
}

module.exports = { drive, checkRows }
