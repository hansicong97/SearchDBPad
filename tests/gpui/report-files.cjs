'use strict'
// Only files created by the synthetic scenario drivers can enter the
// report. Do not walk a whole output directory or echo a failing value.
const assert = require('node:assert/strict')
const fs = require('node:fs')
const path = require('node:path')
const { createHash } = require('node:crypto')
const digest = bytes => createHash('sha256').update(bytes).digest('hex')
const blocked = /^(?:password|passwd|auth(?:orization)?header|authorization|api[_-]?key|access[_-]?token|refresh[_-]?token|token|secret|credential|userprofile|localappdata|sessionCookie|privateKey)$/i
const badText = [
  /\b[A-Z]:[\\/]/i,
  /(?:^|[\s"'])\\\\[^\\]+\\[^\\]+\\/,
  /(?:proxy-)?authorization\s*:/i,
  /\bBearer\s+[a-z\d._~+/\-=]{6,}/i,
  /\bBasic\s+(?!(?:authentication|allowed|without|reconnect|challenge|password)\b)[a-z\d+/]{6,}={0,2}(?!\w)/i,
  /-----BEGIN [\w ]*PRIVATE KEY/i,
  /\bhttps?:\/\/[^\s/]+@/i,
  /(?:^|[?&])(?:api[_-]?key|access[_-]?token|password)=/i
]
function guard(value) {
  if(typeof value==='string') {
    assert.ok(!badText.some(r=>r.test(value)),'Local path or credential marker in report')
  } else if(value&&typeof value==='object') {
    for(const [key,item] of Object.entries(value)) {
      assert.ok(!blocked.test(key),'Credential field in report')
      guard(key)
      guard(item)
    }
  }
}
function file(name,bytes) {
  assert.ok(/^(?:[\w-]+(?:\.[\w-]+)*\/)*[\w-]+\.(json|html|png)$/.test(name),'Bad report path')
  if(name.endsWith('.png')) {
    assert.equal(bytes.subarray(0,8).toString('hex'),'89504e470d0a1a0a','Invalid screenshot')
    assert.equal(bytes.subarray(-8).toString('hex'),'49454e44ae426082','Incomplete screenshot')
    return
  }
  const text=new TextDecoder('utf-8',{fatal:true}).decode(bytes)
  if(name==='index.html'){
    guard(text)
    assert.ok(text.includes("default-src 'none'")&&text.includes("base-uri 'none'"),'Missing offline policy')
  } else {
    assert.ok(name.endsWith('.json'),'Unexpected page')
    guard(JSON.parse(text))
  }
}
// Check the serialized data before save() can copy any additional material
// from the private work tree into the release folder. The full manifest and
// real paths are checked separately after writing and before making the ZIP.
function preflight(files,report){
  assert.ok(files instanceof Map && !files.has('summary.json'))
  const used=new Set()
  let index=0
  function check(name,data){
    const key=name.toLowerCase()
    assert.ok(!used.has(key),'Duplicate report file')
    used.add(key)
    try{file(name,Buffer.isBuffer(data)?data:Buffer.from(data))}
    catch{throw Error('Report preflight rejected entry '+index)}
    index++
  }
  for(const [name,bytes] of files)check(name,bytes)
  check('summary.json',JSON.stringify(report))
}
function verify(ev) {
  const root=fs.realpathSync(ev)
  const read=name=>{
    const target=path.join(root,name)
    assert.ok(fs.lstatSync(target).isFile()&&fs.realpathSync(target)===target,'Expected a regular local file')
    return fs.readFileSync(target)
  }
  const list = read('SHA256SUMS.txt').toString('utf8').trimEnd().split(/\r?\n/)
  const summary = JSON.parse(read('summary.json').toString('utf8'))
  assert.equal(Object.keys(summary.files).length+1,list.length)
  const manifest = new Set()
  const normalized = new Set()
  for(const line of list) {
    assert.ok(/^[a-f0-9]{64}  (?:[\w-]+(?:\.[\w-]+)*\/)*[\w-]+\.(json|html|png)$/.test(line),'Bad manifest line')
    const [sha,name] = line.split('  ')
    assert.ok(!normalized.has(name.toLowerCase()),'Duplicate report file')
    normalized.add(name.toLowerCase())
    const bytes=read(name)
    assert.equal(digest(bytes),sha,name)
    if(name!=='summary.json')assert.equal(summary.files[name],sha,name)
    try{file(name,bytes)}catch{throw Error('Unexpected or sensitive content in '+name)}
    manifest.add(name)
  }
  assert.ok(manifest.has('summary.json')&&manifest.has('index.html'))
  manifest.add('SHA256SUMS.txt')
  assert.equal([...manifest].filter(n=>n.endsWith('.png')).length,summary.images.length)
  assert.equal(new Set(summary.images.map(img=>img.file)).size,summary.images.length)
  for(const img of summary.images)assert.ok(img.file.endsWith('.png')&&manifest.has(img.file))
  return {summary,manifest}
}
module.exports={verify,file,preflight}
