'use strict'

const assert = require('node:assert/strict')
const fs = require('node:fs')
const path = require('node:path')
const { checkRows } = require('./package-driver.cjs')
const { checkScreens } = require('./verify-matrix.cjs')
const { work, root, ev, digest, read, json } = require('./replacement-checks.cjs')
const layout = path.join(work,'layout')
const binary = path.join(layout,'searchdbpad-gpui.exe')
const receipt = path.join(layout,'built.json')
const prefix = engine => engine==='elasticsearch'?'package':engine
const engines = ['elasticsearch','opensearch','solr']
const names = ['results','connections','tabs']
const drivers = () => Object.fromEntries(['package-window.ps1','package-driver.cjs','package-smoke.cjs','scale.cjs']
  .map(name=>[name,digest(path.join(__dirname,name))]))

function build() {
  const exe = fs.readFileSync(binary)
  assert.ok(exe.includes('SDBP_TEST_LAYOUT_DPI') && !exe.includes('SDBP_GP_DIR'))
  const native = path.join(root,'native/gpui-preview')
  const files = ['Cargo.toml','Cargo.lock','build.rs','parallel.ps1',...fs.readdirSync(path.join(native,'src'),{recursive:true})
    .filter(name=>name.endsWith('.rs')).map(name=>'src/'+name.replaceAll('\\','/')).sort()]
  const sources = Object.fromEntries(files.map(name=>[name,digest(path.join(native,name))]))
  return { executableSha256:digest(binary),sources,adapter:digest(path.join(__dirname,'scale.ps1')),
    simulated:true, note:'Test override of initial GPUI DPI and maximum window tracking dimensions. Real Windows DPI unchanged. Mock HTTP.' }
}

function capture(log) {
  assert.equal(path.dirname(log),layout)
  const [,dpi,width,group] = /^(96|144)x(1366|1920)-(ES|Engines)-[a-f0-9]{32}\.log$/.exec(path.basename(log))
  const directory = /^Package smoke directory (.+?)\r?$/m.exec(read(log))[1]
  assert.equal(path.dirname(directory),work)
  assert.match(path.basename(directory),/^package-[a-zA-Z0-9]+$/)
  assert.equal(fs.realpathSync.native(directory),directory)
  const smoke = [json(path.join(directory, group==='ES'?'package-smoke.json':'package-engines.json'))].flat()
  assert.deepEqual(smoke.map(r=>r.engine),group==='ES'?engines.slice(0,1):engines.slice(1))
  const built = json(receipt)
  assert.deepEqual(built,build())
  for(const data of smoke) {
    const label = dpi+'x'+width+'-'+data.engine
    const folder = path.join(ev,'scale',label)
    const result = { ...data,simulated:true,drivers:drivers(),screens:[] }
    fs.mkdirSync(folder,{recursive:true})
    for (const name of names) {
      const pic = path.join(directory,prefix(data.engine)+'-'+name+'.png')
      const screen = data.native.at(-1)
      const info = {name,sha256:digest(pic),width:screen.width,height:screen.height,scale:screen.scale}
      result.screens.push(info)
      fs.copyFileSync(pic,path.join(folder,name+'.png'))
    }
    validate(result,label,built)
    fs.writeFileSync(path.join(folder,'report.json'),JSON.stringify(result,null,2)+'\n')
  }
}
function validate(r,label,built) {
  assert.equal(r.simulated,true)
  assert.deepEqual(r.drivers,drivers())
  assert.equal(r.sha256,built.executableSha256)
  assert.equal(r.layout.dpi+'x'+r.layout.width+'-'+r.engine,label)
  assert.equal(r.layout.height,r.layout.width===1366?768:1080)
  assert.equal(r.requests.length,4)
  assert.equal(r.exitCode,0)
  assert.deepEqual(r.native.map(s=>s.step),['Connect','Select','Run','Results'])
  for(const screen of r.native) {
    assert.equal(screen.scale,r.layout.dpi/96)
    assert.equal(screen.width,screen.scale*r.layout.width)
    assert.equal(screen.height,screen.scale*r.layout.height)
    assert.ok(screen.monitorDpi>0 && screen.monitorDpi===r.native[0].monitorDpi)
  }
  const rows = r.returnedIds.map((id,i)=>({id,status:i%2?'paid':'failed'}))
  checkRows(r.native.at(-1),rows,{checkKeys:r.engine==='solr'})
  assert.deepEqual([...checkScreens('scale/'+label,r.screens)],names)
}

function verify() {
  const built = json(receipt)
  assert.deepEqual(built,build())
  const tests = []
  for(const dpi of [96,144]) for(const width of [1366,1920]) for(const engine of engines) {
    const label=dpi+'x'+width+'-'+engine
    const folder='scale/'+label
    const file=folder+'/report.json'
    const r=json(path.join(ev,file))
    validate(r,label,built)
    tests.push({ engine, ...r.layout, file, sha256:digest(path.join(ev,file)), monitorDpi:r.native[0].monitorDpi,
      screenshots:names.map(n=>folder+'/'+n+'.png') })
  }
  return { built,tests }
}
if(require.main===module) {
  switch (process.argv[2]) {
    case '--built': fs.writeFileSync(receipt,JSON.stringify(build(),null,2)+'\n'); break
    case '--capture': capture(process.argv[3]); break
    case '--verify': console.log('PASS',verify().tests.length,'GPUI scale simulations'); break
    default: throw Error('Use scale.ps1')
  }
}
module.exports = { verify }
