'use strict'
const {test}=require('node:test')
const assert=require('node:assert/strict')
const {file,preflight}=require('./report-files.cjs')
const inspect=(value,path='checks/fixture.json')=>file(path,Buffer.from(JSON.stringify({checks:[value]})))

test('allows descriptive fixture checks and source references',()=>{
  for(const v of ['Basic authentication','Basic allowed','Basic without a stored password',
    'native/transport/src/lib.rs','https://artifacts.opensearch.org/','sdbp-1234','OPEN field'])
    assert.doesNotThrow(()=>inspect(v))
})

test('rejects credential fields at any depth without printing their content',()=>{
  for(const name of ['apiKey','AUTHORIZATION','Password','refresh_token','secret','privateKey']){
    assert.throws(()=>inspect({auth:{[name]:'forbidden fixture'}}),e=>
      e.message.includes('Credential field')&&!e.message.includes('forbidden fixture'))
  }
})
test('rejects local and credential-bearing references',()=>{
  for(const text of ['file:///D:/sample/a.jpg','C:\\sample\\test','\\\\host\\test\\x','Bearer sample.placeholder',
    'Basic AAAAAAAAAAAA','Authorization: [example]','https://sample@example.invalid','-----BEGIN PRIVATE KEY-----','?api_key=example'])
    assert.throws(()=>inspect(text),/Local path or credential marker/)
})
test('rejects archives, logs, alternate pages, traversal and invalid image data',()=>{
  for(const name of ['../private.json','raw/./unrelated.json','/raw.json','other.html',
    'checks/test.txt','workbench/process.log','backup.sdbpad','library.secure','old.zip','body.exe','image.png'])
    assert.throws(()=>inspect({},name))
  assert.throws(()=>file('index.html',Buffer.from('<p>empty</p>')),/Missing offline policy/)
})

test('inspects buffers and generated strings before save without printing rejected data',()=>{
  const files=new Map([['raw/test.json',Buffer.from('{"active":true}')],['checks/test.json','{"done":true}']])
  assert.doesNotThrow(()=>preflight(files,{n:2}))
  const privateValue={nested:[{password:'forbidden fixture'}]}
  const hidden=error=>/^Report preflight rejected entry 2$/.test(error.message)
  assert.throws(()=>preflight(files,privateValue),hidden)
  files.set('raw/extra.json',JSON.stringify(privateValue))
  assert.throws(()=>preflight(files,{n:3}),hidden)
})
test('rejects two generated names that would collide on Windows before save',()=>{
  const files=new Map([['raw/File.json','{}'],['raw/file.json','{}']])
  assert.throws(()=>preflight(files,{}),/Duplicate report file/)
  assert.throws(()=>preflight(new Map([['SUMMARY.json','{}']]),{}),/Duplicate report file/)
})
