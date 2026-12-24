'use strict'
// Test-only WebView2 driver. No automation features in the shipping binary.
const assert = require('node:assert/strict')
const fs = require('node:fs')
const path = require('node:path')
const net = require('node:net')
const { spawn, execFile } = require('node:child_process')
const { once } = require('node:events')
const { promisify } = require('node:util')
const { setTimeout: wait } = require('node:timers/promises')
const binary = path.resolve(__dirname, '../../release/phase2-preview/native/searchdbpad-native.exe')

async function until(label, probe, ms = 12000) {
  const deadline = Date.now() + ms
  do {
    const result = await probe()
    if (result) return result
    await wait(30)
  } while (Date.now() < deadline)
  throw Error('Timeout ' + label)
}

async function tree(pid) {
  // Only record the fresh app instance and its descendants.
  const { stdout } = await promisify(execFile)('pwsh.exe', ['-NoProfile', '-NonInteractive', '-Command',
    '$all=Get-Process -Name searchdbpad-native,msedgewebview2 -ErrorAction Stop;' +
    'function Read-AppTree($procId){foreach($item in $all){if($item.Id -eq $procId){[pscustomobject]@{type=$item.Name+".exe";workingSetKiB=[int]($item.WorkingSet64 / 1024)}}};' +
    'foreach($child in $all){if($child.Parent.Id -eq $procId){Read-AppTree $child.Id}}}; Read-AppTree ' + pid + ' | ConvertTo-Json -Compress'
  ], { windowsHide: true, timeout: 60000 })
  const memory = JSON.parse(stdout)
  assert.ok(Array.isArray(memory) && memory.some(p => p.type === 'msedgewebview2.exe'))
  return memory
}

async function withWindow(dir, pass, test) {
  const listener = net.createServer().listen(0, '127.0.0.1')
  await once(listener, 'listening')
  const port = listener.address().port
  await new Promise(resolve => listener.close(resolve))
  const userData = path.join(dir, 'webview-' + pass)
  fs.mkdirSync(userData)
  assert.ok(fs.existsSync(binary))
  const start = Date.now()
  const child = spawn(binary, [], { cwd: path.dirname(binary), windowsHide: true,
    env: { ...process.env, WEBVIEW2_USER_DATA_FOLDER: userData,
      WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: '--remote-debugging-port=' + port +
        ' --disable-gpu --disable-background-timer-throttling --disable-renderer-backgrounding --disable-backgrounding-occluded-windows' } })
  child.on('error', err => console.error(err.message))
  let ws
  let seq = 0
  const pending = new Map()
  function call(method, params = {}) {
    const id = ++seq
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => reject(Error('CDP timeout: ' + method)), 18000)
      pending.set(id, msg => {
        clearTimeout(timer)
        pending.delete(id)
        if (msg.error) reject(Error(msg.error.message))
        else resolve(msg.result)
      })
      ws.send(JSON.stringify({ id, method, params }))
    })
  }
  async function js(fn, ...args) {
    const expression = '(' + fn.toString() + ')(...' + JSON.stringify(args) + ')'
    const { result, exceptionDetails } = await call('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true })
    if (exceptionDetails) throw Error(exceptionDetails.exception?.description ?? exceptionDetails.text)
    return result.value
  }
  async function snap(label) {
    await wait(220)
    const { data } = await call('Page.captureScreenshot', { format: 'png', captureBeyondViewport: true })
    fs.writeFileSync(path.join(dir, label + '.png'), Buffer.from(data, 'base64'))
  }
  try {
    const page = await until('local preview WebView', async () => {
      assert.equal(child.exitCode, null, 'Preview exited ' + child.exitCode)
      const pages = await fetch('http://127.0.0.1:' + port + '/json/list', { signal: AbortSignal.timeout(500) })
        .then(r => r.json()).catch(() => [])
      return pages.find(p => p.type === 'page' && /^http:\/\/tauri\.localhost\//.test(p.url))
    }, 22000)
    ws = new WebSocket(page.webSocketDebuggerUrl)
    ws.onmessage = e => {
      const msg = JSON.parse(e.data)
      pending.get(msg.id)?.(msg)
    }
    await once(ws, 'open')
    try {
      await test({ call, js, snap, start, memory: () => tree(child.pid) })
    } catch (error) {
      console.error(await js(() => document.body.innerText.slice(0, 750)).catch(() => 'Window unavailable'))
      await snap('native-failure').catch(() => {})
      throw error
    }
  } finally {
    ws?.close()
    if (child.exitCode === null && child.pid) {
      await promisify(execFile)('powershell.exe', ['-NoProfile', '-NonInteractive', '-Command',
        '$app=Get-Process -Id ' + child.pid + ';$null=$app.CloseMainWindow();$null=$app.WaitForExit(4000)'
      ], { windowsHide: true, timeout: 6000 }).catch(() => {})
      if (child.exitCode === null) child.kill()
    }
  }
}
module.exports = { until, withWindow }
