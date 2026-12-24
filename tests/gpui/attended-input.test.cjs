'use strict'
const {test}=require('node:test')
const assert=require('node:assert/strict')
const {classify}=require('./attended-input.cjs')
const id='sdbp-'+ '1'.repeat(32)
const sha='a'.repeat(64)
function sample(){
  return {id,mode:'input',variant:'input',complete:true,sha256:sha,
    app:'searchdbpad-gpui-probe.exe',engine:'Elasticsearch 8.6.1',searchCount:1,
    input:{status:'incomplete',reason:'marked-text-not-observed',
      attempts:1,searches:1,extraUndos:0,firstCommit:true,returnedToEmpty:true,
      secondCommit:true,fiveExpectedHits:true,firstMarked:false,secondMarked:false,
      noQueryDuringComposition:null}}
}
test('attestation does not upgrade incomplete probe status or copy arbitrary data',()=>{
  const raw=sample()
  const expected={...raw.input}
  raw.input.text='not for the report'
  raw.input.observer='not probe data'
  assert.deepEqual(classify(raw,id,sha),expected)
})
test('reject other runs, simulated input, changed sequences, missing results and unsupported claims',()=>{
  const raw=sample()
  for(const item of [{id:'different'},{mode:'inputcheck'},{variant:'inputcheck'},{sha256:'other'},{complete:false},{searchCount:2}]){
    assert.throws(()=>classify({...raw,...item},id,sha))
  }
  for(const item of [{firstCommit:false},{secondCommit:false},{returnedToEmpty:false},{extraUndos:1},
    {searches:2},{attempts:2},{fiveExpectedHits:false},{status:'passed'},{noQueryDuringComposition:true}]){
    assert.throws(()=>classify({...raw,input:{...raw.input,...item}},id,sha))
  }
})
test('require both marks and a matching probe verdict for a complete observation',()=>{
  const raw=sample()
  Object.assign(raw.input,{status:'passed',reason:'editor-sequence-and-one-query',
    firstMarked:true,secondMarked:true,noQueryDuringComposition:true})
  assert.deepEqual(classify(raw,id,sha),raw.input)
  raw.input.secondMarked=false
  assert.throws(()=>classify(raw,id,sha))
})
