// node_modules/electron/dist/electron.exe tests/gpui/verify-report.cjs
const {app, BrowserWindow} = require('electron')
const path = require('node:path')
const fs = require('node:fs')
const assert = require('node:assert/strict')
app.commandLine.appendSwitch('disable-backgrounding-occluded-windows')
app.commandLine.appendSwitch('disable-renderer-backgrounding')
const base = path.resolve(__dirname, '../../release/gpui-preview/evidence')
const workspace = path.resolve(__dirname, '../../.orca/gpui')
fs.mkdirSync(workspace, {recursive:true})
app.setPath('userData', fs.mkdtempSync(path.join(workspace,'offline-')))
app.whenReady().then(async()=>{
  const win = new BrowserWindow({width:1220,height:860,frame:false,show:false,useContentSize:true,
    webPreferences:{offscreen:true,sandbox:true,nodeIntegration:false,contextIsolation:true,backgroundThrottling:false}})
  win.webContents.setWindowOpenHandler(()=>({action:'deny'}))
  const js = code => win.webContents.executeJavaScript(code)
  await win.loadFile(path.join(base,'index.html'))
  assert.equal(await js("document.querySelectorAll('.lane').length"),4)
  const count = await js(String.raw`(async()=>{
    const gallery=document.getElementById('gallery')
    const picture=document.getElementById('screen')
    for(let i=0;i<gallery.options.length;i++){
      gallery.value=i
      gallery.dispatchEvent(new Event('change'))
      await picture.decode()
      if(picture.naturalWidth<600)throw Error(picture.src)
    }
    document.getElementById('next').click()
    await picture.decode()
    if(gallery.value!=='0')throw Error('Gallery wrap')
    return gallery.options.length
  })()`)
  console.log('Image count', count)
  assert.ok(count>=19)
  for (const width of [1220,670,390]){
    win.setContentSize(width,860)
    const data = await js(`(async()=>{
      await new Promise(r=>setTimeout(r,100))
      const all=[...document.querySelectorAll('#modes button')], extra=document.getElementById('extra')
      const titles=new Set()
      function check(){
        titles.add(document.querySelector('h2').textContent)
        if(document.documentElement.scrollWidth>innerWidth||document.getElementById('chart').innerText.includes('NaN'))throw Error('Layout or data error at '+innerWidth)
      }
      for(const opt of [...extra.options].slice(1)){extra.value=opt.value;extra.dispatchEvent(new Event('change'));check()}
      for(const b of all.reverse()){b.click();check()}
      return [innerWidth,titles.size]
    })()`)
    console.log('Width and metrics',data)
    assert.ok(Math.abs(data[0]-width)<=2 && data[1]===13)
    await new Promise(resolve=>setTimeout(resolve,150))
    if(width===1220)fs.writeFileSync(path.join(workspace,'report-preview.png'),(await win.webContents.capturePage()).toPNG())
  }
  console.log('PASS 13 metrics, 3 widths, '+count+' decoded images')
  app.exit(0)
}).catch(e=>{console.error(e);app.exit(1)})
