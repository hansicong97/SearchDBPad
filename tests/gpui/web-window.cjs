'use strict'
// Separate localhost CDP connections to the packaged desktop applications.
// No API or command line changes in either release.
const assert = require('node:assert/strict')
const fs = require('node:fs')
const path = require('node:path')
const net = require('node:net')
const { once } = require('node:events')
const { spawn, execFile } = require('node:child_process')
const { promisify } = require('node:util')
const { setTimeout: wait } = require('node:timers/promises')
const releases = path.resolve(__dirname, '../../release/phase2-preview')
const run = promisify(execFile)

async function attach(url) {
  assert.match(url, /^ws:\/\/(127\.0\.0\.1|localhost):\d+\//)
  const ws = new WebSocket(url)
  await once(ws, 'open')
  let seq = 0
  const pending = new Map()
  ws.onmessage = e => {
    const msg = JSON.parse(e.data)
    pending.get(msg.id)?.(msg)
  }
  function call(method, params = {}) {
    const id = ++seq
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => reject(Error('CDP timeout ' + method)), 22000)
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
  return { call, js, close: () => ws.close() }
}

async function gpuInfo(host) {
  const info = await (await fetch(host + '/json/version')).json()
  const browser = await attach(info.webSocketDebuggerUrl)
  try {
    const { gpu } = await browser.call('SystemInfo.getInfo')
    const { glRenderer, glVendor, glImplementationParts, directComposition, softwareRendering } = gpu.auxAttributes
    return { browser: info.Browser, devices: gpu.devices, glRenderer, glVendor, glImplementationParts,
      directComposition, softwareRendering, featureStatus: gpu.featureStatus }
  } finally {
    browser.close()
  }
}

async function withApp(dir, endpoint, engine, pass, test) {
  const electron = engine === 'electron'
  const label = engine + '-' + pass
  const profile = path.join(dir, label)
  fs.mkdirSync(profile)
  const exe = path.join(releases, electron ? 'win-unpacked/SearchDBPad-Workbench-Preview.exe' : 'native/searchdbpad-native.exe')
  assert.ok(fs.existsSync(exe))
  if (electron) {
    const date = new Date().toISOString()
    const connection = { id: 'bench', name: 'BenchES', engineType: 'elasticsearch', authType: 'none',
      folderId: null, url: endpoint, createdAt: date, updatedAt: date }
    fs.writeFileSync(path.join(profile, 'connections.json'), JSON.stringify({ connections: [connection], folders: [] }), { flag: 'wx' })
  }
  const listener = net.createServer().listen(0, '127.0.0.1')
  await once(listener, 'listening')
  const port = listener.address().port
  await new Promise(resolve => listener.close(resolve))
  const host = 'http://127.0.0.1:' + port
  const flags = ['--remote-debugging-port=' + port, '--remote-debugging-address=127.0.0.1',
    '--disable-background-timer-throttling', '--disable-renderer-backgrounding', '--disable-backgrounding-occluded-windows']
  const env = { ...process.env }
  if (!electron) {
    env.WEBVIEW2_USER_DATA_FOLDER = profile
    env.WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = flags.join(' ')
  }
  const args = electron ? [...flags, '--user-data-dir=' + profile] : []
  const start = Date.now()
  const child = spawn(exe, args, { cwd: path.dirname(exe), windowsHide: true, env, stdio: 'ignore' })
  let page
  try {
    while (Date.now() - start < 20000) {
      assert.equal(child.exitCode, null, 'Early exit ' + label)
      const list = await fetch(host + '/json/list', { signal: AbortSignal.timeout(500) }).then(r => r.json()).catch(() => [])
      const target = list.find(p => p.type === 'page' && (electron
        ? p.url.toLowerCase().endsWith('/phase2-preview/win-unpacked/resources/app.asar/dist/renderer/index.html')
        : /^http:\/\/tauri\.localhost\//.test(p.url)))
      if (target) {
        page = await attach(target.webSocketDebuggerUrl)
        break
      }
      await wait(15)
    }
    assert.ok(page, 'Cannot attach to packaged ' + label)
    const attachedMs = Date.now() - start
    // Electron can expose the target URL while replacing about:blank.
    while (Date.now() - start < 20000) {
      const loaded = await page.js(() => location.href !== 'about:blank' && document.readyState !== 'loading')
        .catch(err => {
          if (/context/i.test(err.message)) return false
          throw err
        })
      if (loaded) break
      await wait(12)
    }
    const screenshot = async name => {
      const { data } = await page.call('Page.captureScreenshot', { format: 'png', captureBeyondViewport: true })
      fs.writeFileSync(path.join(dir, label + '-' + name + '.png'), Buffer.from(data, 'base64'))
    }
    const memory = async () => {
      const result = await run('pwsh.exe', ['-NoProfile', '-NonInteractive', '-File', path.join(__dirname, 'web-memory.ps1'),
        '-RootPid', String(child.pid)], { windowsHide: true, timeout: 120000 })
      const data = JSON.parse(result.stdout)
      assert.ok(data.processes.length > 1)
      if (!electron) assert.ok(data.processes.some(p => p.name === 'msedgewebview2.exe'))
      return data
    }
    try {
      return await test({ ...page, screenshot, start, attachedMs, electron, gpu: () => gpuInfo(host), memory })
    } catch (e) {
      await screenshot('failed').catch(() => {})
      throw e
    }
  } finally {
    page?.close()
    if (child.pid && child.exitCode === null) {
      await run('pwsh.exe', ['-NoProfile', '-NonInteractive', '-Command',
        '$p=Get-Process -Id ' + child.pid + '; if ($p.CloseMainWindow()) { $null=$p.WaitForExit(3000) }'
      ], { windowsHide: true, timeout: 6000 }).catch(() => {})
      if (child.exitCode === null) {
        child.kill()
        await once(child, 'exit')
      }
    }
  }
}

module.exports = { withApp }
