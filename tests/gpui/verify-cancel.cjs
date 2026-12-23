'use strict'

// Smoke test the local report in a hidden, isolated Electron renderer.
const { app, BrowserWindow } = require('electron')
const assert = require('node:assert/strict')
const fs = require('node:fs')
const path = require('node:path')
const root = path.resolve(__dirname, '../..')
const work = path.join(root, '.orca/gpui-cancel')
const dir = path.join(root, 'release/gpui-cancel/evidence')
app.setPath('userData', fs.mkdtempSync(path.join(work, 'viewer-')))
app.whenReady().then(async () => {
  const win = new BrowserWindow({ width: 1160, height: 890, show: false, frame: false, useContentSize: true,
    webPreferences: { offscreen: true, sandbox: true, nodeIntegration: false, contextIsolation: true, backgroundThrottling: false } })
  const page = win.webContents
  page.setWindowOpenHandler(() => ({ action: 'deny' }))
  await win.loadFile(path.join(dir, 'index.html'))
  const results = []
  for (const width of [1160, 680, 390]) {
    win.setContentSize(width, 890)
    await new Promise(r => setTimeout(r, 200))
    const test = await page.executeJavaScript(`(async () => {
      const byId = id => document.getElementById(id)
      const change = (field, index) => {
        field.selectedIndex = index
        field.dispatchEvent(new Event('change'))
      }
      const run = byId('run'), group = byId('group'), shots = byId('gallery')
      let views = 0
      if (byId('matrix').rows.length !== run.length + 1 || run.length < 3) throw Error('Summary')
      for (let i = 0; i < run.length; i++) {
        change(run, i)
        for (let j = 0; j < group.length; j++) {
          change(group, j)
          const rows = [...byId('detail').rows]
          if (rows.length !== (j ? 30 : 90)) throw Error('Wrong sample count')
          const tail = rows.filter(row => row.querySelector('.slow')).length
          byId('tail').click()
          if (byId('detail').rows.length !== tail) throw Error('Filter')
          byId('all').click()
          views++
        }
      }
      change(run, 2)
      change(group, 0)
      for (let i = 0; i < shots.length; i++) {
        change(shots, i)
        await byId('shot').decode()
      }
      const { clientWidth, scrollWidth } = document.documentElement
      return { width: innerWidth, clientWidth, scrollWidth, views, images: shots.length }
    })()`)
    assert.ok(Math.abs(width - test.width) <= 3 && test.clientWidth >= test.scrollWidth)
    assert.ok(test.images >= 19 && test.views >= 12)
    results.push(test)
    if (width === 1160) fs.writeFileSync(path.join(work, 'viewer.png'), (await page.capturePage()).toPNG())
  }
  fs.writeFileSync(path.join(work, 'viewer.json'), JSON.stringify(results, null, 2))
  console.log('PASS', results)
  app.exit(0)
}).catch(error => {
  console.error(error)
  app.exit(1)
})
