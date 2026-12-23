'use strict'

// Run with the repository's Electron binary after assembling the local report.
const { app, BrowserWindow } = require('electron')
const fs = require('node:fs')
const path = require('node:path')
const assert = require('node:assert/strict')
const dist = path.resolve(__dirname, '../../release/gpui-startup')
const work = path.resolve(__dirname, '../../.orca/gpui-startup')
const output = path.join(work, 'viewer.json')
const progress = stage => fs.writeFileSync(output, JSON.stringify({ complete: false, stage }))
progress('start')
app.setPath('userData', fs.mkdtempSync(path.join(work, 'viewer-')))
app.whenReady().then(async () => {
  const win = new BrowserWindow({
    show: false, width: 1220, height: 890, frame: false, useContentSize: true,
    webPreferences: { sandbox: true, contextIsolation: true, nodeIntegration: false,
      offscreen: true, backgroundThrottling: false }
  })
  const page = win.webContents
  page.on('console-message', (_, level, message) => { if (level >= 2) console.log(message.slice(0, 240)) })
  page.setWindowOpenHandler(() => ({ action: 'deny' }))
  await win.loadFile(path.join(dist, 'evidence/index.html'))
  progress('loaded')
  const sizes = []
  for (const width of [1220, 670, 390]) {
    progress('width ' + width)
    win.setContentSize(width, 890)
    await new Promise(r => setTimeout(r, 220))
    const result = await page.executeJavaScript(`(async () => {
      const $ = selector => document.querySelector(selector)
      const count = selector => document.querySelectorAll(selector).length
      const rows = []
      for (const variant of ['parallel', 'stock']) {
        $('button[data-mode=' + variant + ']').click()
        if (document.body.dataset.variant !== variant) throw Error('Variant')
        if (count('#launches tbody tr') !== 10 || count('#packages a') !== 2) throw Error('Downloads or launches')
        const group = $('#group')
        const over = $('#over')
        over.checked = false
        for (const name of ['immediate','threshold','loaded','all']) {
          group.value = name
          group.dispatchEvent(new Event('change'))
          const expected = name === 'all' ? 90 : 30
          if (count('#plot button') !== expected || count('#samples tbody tr') !== expected) throw Error(name)
        }
        over.click()
        const tail = window.startup.variants[variant].stress.cancellations.filter(r => r.ms > 20).length
        if (count('#plot button') !== tail) throw Error('Tail')
        over.click()
        const menu = $('#gallery')
        if (menu.options.length < 19) throw Error('Gallery')
        for (let i = 0; i < menu.options.length; i++) {
          menu.selectedIndex = i
          menu.dispatchEvent(new Event('change'))
          const image = $('#screen')
          await Promise.race([image.decode(), new Promise((_, reject) =>
            setTimeout(() => reject(Error('Decode failed ' + image.src)), 4000))])
          if (!image.src.includes('/'+variant+'/desktop/') || image.naturalWidth < 600) throw Error(image.src)
        }
        const { clientWidth, scrollWidth } = document.documentElement
        rows.push({ variant, images: menu.options.length, tail, clientWidth, scrollWidth })
      }
      return { width: innerWidth, rows }
    })()`)
    console.log(result)
    // At 125% the Windows content bounds can round by 1–2 CSS px.
    result.requestedWidth = width
    assert.ok(Math.abs(result.width - width) <= 3)
    for (const row of result.rows) assert.ok(row.scrollWidth <= row.clientWidth)
    sizes.push(result)
    if (width === 1220) {
      await new Promise(r => setTimeout(r, 200))
      fs.writeFileSync(path.join(work, 'viewer.png'), (await page.capturePage()).toPNG())
    }
  }
  fs.writeFileSync(output, JSON.stringify({ complete: true, sizes }, null, 2))
  app.exit(0)
}).catch(error => {
  console.error(error)
  fs.writeFileSync(output, JSON.stringify({ complete: false, error: error.message }))
  app.exit(1)
})
