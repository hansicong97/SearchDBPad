// Use the repository's Electron runtime only to verify the offline evidence viewer.
const { app, BrowserWindow } = require('electron')
const fs = require('node:fs')
const path = require('node:path')
const assert = require('node:assert/strict')
const out = path.resolve(__dirname, '../../release/gpui-latency/evidence')
const work = path.resolve(__dirname,'../../.orca/gpui-next')
const log = path.join(work,'viewer-check.json')
const sizes=[]
fs.writeFileSync(log, JSON.stringify({complete:false}))
app.setPath('userData',fs.mkdtempSync(path.join(work,'viewer-')))
app.whenReady().then(async()=>{
  const window = new BrowserWindow({width:1220,height:890,frame:false,show:false,useContentSize:true,
    webPreferences:{offscreen:true,sandbox:true,contextIsolation:true,nodeIntegration:false,backgroundThrottling:false}})
  const contents = window.webContents
  contents.setWindowOpenHandler(()=>({action:'deny'}))
  await window.loadFile(path.join(out, 'index.html'))
  const execute = code => contents.executeJavaScript(code)
  const count = await execute(`(async()=>{
    const gallery = document.getElementById('gallery')
    const screen = document.getElementById('screen')
    for(let i=0;i<gallery.options.length;i++){
      gallery.value=i
      gallery.dispatchEvent(new Event('change'))
      await screen.decode()
      if(screen.naturalWidth<600 || screen.naturalHeight<400)throw Error(screen.src)
    }
    document.getElementById('next').click()
    if(gallery.value!=='0')throw Error('Gallery wrap')
    document.getElementById('prev').click()
    if(+gallery.value!==gallery.options.length-1)throw Error('Reverse wrap')
    return gallery.options.length
  })()`)
  assert.ok(count>=19)
  for(const width of [1220,670,390]){
    window.setContentSize(width,890)
    const result=await execute(`(async()=>{
      await new Promise(r=>setTimeout(r,140))
      const $=q=>document.querySelector(q)
      const all=q=>[...document.querySelectorAll(q)]
      if(all('#goals tr').length!==4 || all('#variants tbody tr').length!==3)throw Error('Missing rows')
      let checks=0
      for(const i of [2,1,0]){
        $('#round').value=i
        $('#round').dispatchEvent(new Event('change'))
        for(const b of all('#modes button').reverse()){
          b.click()
          if(b.getAttribute('aria-pressed')!=='true')throw Error('Mode '+b.value)
          if(b.value==='query'||b.value==='cancel'){
            const bars=all('.bars button')
            if(bars.length!==30)throw Error('Samples')
            for(const [j,bar] of bars.entries()){
              bar.click()
              if(!$('#readout').textContent.includes('第 '+(j+1)+' 次'))throw Error('Sample '+j)
            }
          }
          $('#raw summary').click()
          if(!$('#raw').open || !$('#samples tbody tr') ||
            document.documentElement.scrollWidth>innerWidth || /NaN|undefined/.test(document.body.innerText))
            throw Error('Layout or data issue at '+innerWidth+' '+b.value)
          $('#raw summary').click()
          checks++
        }
      }
      return [innerWidth,checks]
    })()`)
    assert.ok(Math.abs(width-result[0])<=2 && result[1]===12)
    sizes.push({width:result[0],views:result[1]})
    console.log('PASS',result[0],'px, 3 batches x 4 views')
    if(width===1220){
      await new Promise(resolve=>setTimeout(resolve,180))
      fs.writeFileSync(path.join(work,'viewer.png'),(await contents.capturePage()).toPNG())
    }
  }
  console.log('PASS',count,'images')
  fs.writeFileSync(log,JSON.stringify({complete:true,images:count,sizes},null,2))
  app.exit(0)
}).catch(error=>{
  fs.writeFileSync(log,JSON.stringify({complete:false,error:error.message},null,2))
  console.error(error)
  app.exit(1)
})
