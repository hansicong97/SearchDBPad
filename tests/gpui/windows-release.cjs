'use strict'
// Verify the production ZIP separately from the RC.2 measurement build.
// Only the private script copies already compared by windows-release.ps1
// execute during the explicit --write step. The report only reads receipts.
const fs=require('node:fs')
const assert=require('node:assert/strict')
const path=require('node:path')
const {root,version,digest,json}=require('./replacement-checks.cjs')
const {file:guard}=require('./report-files.cjs')
const {planned}=require('./verify-matrix.cjs')
const checks=path.join(root,'release/windows-check')
const sha=file=>digest(file).toLowerCase()
const k='win-unpacked/searchdbpad-gpui.exe'
const names=[k,'SearchDBPad-GPUI-'+version+'-x64.zip','SearchDBPad-Native-'+version+'-x64-Setup.exe']
const kit='SearchDBPad-Check-'+version+'-x64.zip'
function paths(id){
  assert.match(id,/^[a-f0-9]{32}$/)
  const base=path.join(checks,id)
  return {base,ev:path.join(base,'evidence'),tools:path.join(root,'.orca/win-'+id)}
}
function packageFiles(id){
  const {base}=paths(id)
  const data=json(path.join(base,'distribution.json'))
  assert.equal(data.product,'SearchDBPad Native')
  assert.equal(data.version,version)
  assert.equal(data.action,'Dist')
  assert.match(data.directory,/^\d+\.\d+\.\d+-rc\.\d+-\d{8}-\d{6}-[0-9a-f]{8}$/)
  assert.ok(data.directory.startsWith(version+'-'))
  assert.deepEqual(Object.keys(data.files),names)
  const output=path.join(root,'release/windows',data.directory)
  const packages=names.map(name=>{
    const file=path.join(output,name)
    assert.equal(sha(file),data.files[name])
    assert.equal(sha(path.join(base,path.basename(name))),data.files[name])
    return {name,sha256:data.files[name],bytes:fs.statSync(file).size}
  })
  const manifest=fs.readFileSync(path.join(output,'SHA256SUMS.txt'),'utf8').trimEnd().split(/\r?\n/)
  assert.deepEqual(manifest,packages.map(p=>p.sha256+'  '+p.name))
  const archive=path.join(base,kit)
  const hash=sha(archive)
  assert.equal(fs.readFileSync(path.join(base,'CHECK-KIT-SHA256.txt'),'ascii').trim().toLowerCase(),(hash+'  '+kit).toLowerCase())
  packages.push({name:kit,sha256:hash,bytes:fs.statSync(archive).size})
  return {directory:data.directory,packages}
}

function verify(id,run,files){
  const {ev,tools}=paths(id)
  const {directory,packages}=packageFiles(id)
  const exe=packages[0].sha256
  const evidence={}
  function grab(name,expected){
    assert.match(name,/^(?:[\w-]+(?:\.[\w-]+)*\/)*[\w-]+\.(?:json|png)$/)
    const abs=path.join(ev,name)
    assert.equal(fs.realpathSync.native(abs).toLowerCase(),abs.toLowerCase())
    const content=fs.readFileSync(abs)
    guard(name,content)
    const got=sha(abs)
    if(expected)assert.equal(got,expected.toLowerCase())
    evidence[name]=got
    if(files)files.set('default/'+name,content)
    return name.endsWith('.json')?JSON.parse(content.toString().replace(/^\uFEFF/,'')):content
  }
  const old=run?null:json(path.join(ev,'default.json'))
  const image=(name,hash,w,h)=>{
    const png=grab(name,hash)
    assert.equal(png.readUInt32BE(16),w)
    assert.equal(png.readUInt32BE(20),h)
  }
  const inputs=grab('entry/result.json')
  assert.equal(inputs.version,version)
  assert.equal(inputs.scripts,sha(path.join(root,'package.json')))
  assert.equal(inputs.launcher,sha(path.join(root,'SearchDBPad.ps1')))
  assert.equal(inputs.harness,sha(path.join(__dirname,'windows-entry.ps1')))
  assert.deepEqual(inputs.windows.map(c=>c.command),['start','dev'])
  for(const [i,r] of inputs.windows.entries()){
    assert.ok(r.exit===0&&r.responsive&&r.profileVerified&&r.untouched&&r.dpi>=72)
    assert.equal(r.exe,'searchdbpad-gpui.exe')
    assert.equal(r.sha256,exe)
    assert.equal(r.file,['start.png','dev.png'][i])
    image('entry/'+r.file,r.image,r.width,r.height)
  }
  const live=run?require(path.join(tools,'production.cjs')).verify():old.live
  assert.deepEqual(live.map(r=>r.key),planned().map(r=>r.key))
  for(const s of live){
    assert.equal(s.file,'live/'+s.key+'/Production.json')
    const r=grab(s.file,s.sha256)
    assert.equal(r.id,s.id)
    assert.ok(r.ok&&r.loopbackVerified&&r.terminatedOwnedProcesses&&r.exitCode===0)
    assert.equal(r.executableSha256,exe)
    assert.equal(r.version,s.version)
    assert.equal(r.checks.length,7)
    assert.equal(r.comparison.checks.length,5)
    assert.deepEqual(r.screens.map(p=>p.name),['results','tabs','connections'])
    for(const p of r.screens)image('production/'+s.key+'/'+p.name+'.png',p.sha256,p.width,p.height)
  }
  const editor=run?require(path.join(tools,'release-editor.cjs')).verify('stock'):old.editor
  const task=run?require(path.join(tools,'search-task.cjs')).verify('stock'):old.task
  assert.equal(editor.checks,10)
  assert.equal(task.stopped,3)
  assert.equal(task.completed,3)
  for(const [sample,file] of [[editor,editor.reportName],[task,task.file]]){
    const r=grab(file)
    assert.ok(r.ok&&r.variant==='stock'&&r.id===sample.id)
    assert.equal(r.sha256,exe)
    for(const p of r.screens)image(path.posix.dirname(file)+'/'+p.name+'.png',p.sha256,p.width,p.height)
  }
  assert.equal(new Set([...live,editor,task].map(r=>r.id)).size,15)
  const proof=grab('checks/receipt.json')
  assert.ok(proof.positive)
  assert.deepEqual(proof.rejected,['missing','extra','duplicate','incomplete','reordered','version','hash','observer','modifiedProfile',
    'differentDpi','inconsistent','wrongDigest','truncated','wrongDisplay'])
  const labels=json(path.join(__dirname,'lifecycle-checks.json'))
  const lifecycle=['installer-empty.json','installer.json'].map((file,i)=>{
    const r=grab(file)
    assert.ok(r.ok&&r.unchangedProfiles&&r.mode==='isolated'&&r.version===version)
    assert.equal(r.processCount,29)
    assert.equal(r.windows.length,4)
    assert.deepEqual(r.checks,labels)
    assert.equal(r.observerSha256.toLowerCase(),sha(path.join(__dirname,'observe-windows.ps1')))
    for(const [n,key] of ['sha256','portableSha256','installerSha256','kitSha256'].entries()){
      assert.equal(r[key].toLowerCase(),packages[n].sha256)
    }
    if(i===0)assert.equal(r.receiptSha256,proof.receiptSha256)
    else assert.ok(r.mixedPath)
    for(const shot of r.windows){
      assert.match(shot.file,/^(portable|installed)(-large)?(-empty)?\.png$/)
      image(shot.file,shot.sha256,...shot.pixels)
    }
    return {file,run:r.run,dpi:r.windows[0].dpi,checks:labels.length,processes:r.processCount,powershell:r.powershell}
  })
  assert.notEqual(lifecycle[0].run,lifecycle[1].run)
  const entries=inputs.windows
  const totalScreens=Object.keys(evidence).filter(n=>n.endsWith('.png')).length
  assert.equal(totalScreens,60)
  const result={version,id,directory,packages,entries,live,editor,task,lifecycle,negativeTests:proof.rejected.length,
    totalScreens,evidence,updated:inputs.checkedAt,scope:'Local Windows x64, isolated installation, fresh profiles, synthetic fixtures'}
  if(old){
    assert.deepEqual(result,old)
    if(files){
      const bytes=fs.readFileSync(path.join(ev,'default.json'))
      guard('default.json',bytes)
      files.set('default/default.json',bytes)
    }
  }
  return result
}
function current(files){
  const selected=json(path.join(checks,'verified.json'))
  const {ev}=paths(selected.id)
  assert.equal(sha(path.join(ev,'default.json')),selected.sha256)
  const result=verify(selected.id,false,files)
  assert.equal(result.directory,selected.directory)
  return result
}
module.exports={current,packageFiles}
if(require.main===module){
  const id=process.argv[2]
  const {ev}=paths(id)
  const dest=path.join(ev,'default.json')
  const result=verify(id,true)
  const serialized=JSON.stringify(result,null,2)+'\n'
  guard('default.json',Buffer.from(serialized))
  if(!fs.existsSync(dest))fs.writeFileSync(dest,serialized,{flag:'wx'})
  assert.deepEqual(json(dest),result)
  const selected={id,directory:result.directory,sha256:sha(dest)}
  const source=path.join(checks,'verified.json')
  fs.writeFileSync(source+'.'+id+'.tmp',JSON.stringify(selected,null,2)+'\n',{flag:'wx'})
  fs.renameSync(source+'.'+id+'.tmp',source)
  assert.deepEqual(current(),result)
  console.log('PASS default',result.directory,result.live.length,'live windows,',result.entries.length,'launch commands,',
    result.lifecycle.length,'lifecycle suites,',result.totalScreens,'verified screenshots')
}
