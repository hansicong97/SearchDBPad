'use strict'

// The probe cannot see the candidate window or identify physical keys. Keep
// the observer's separate, explicit confirmation tied to the exact local run.
const fs = require('node:fs')
const path = require('node:path')
const assert = require('node:assert/strict')
const {root,work,json,digest} = require('./replacement-checks.cjs')
const file = path.join(work, 'attended-input.json')
const original = id => {
  assert.match(id,/^sdbp-[a-f0-9]{32}$/)
  return path.join(root,'.orca/live',id,'gp-input.json')
}
function confirmed(id,sourceSha256) {
  return {id,sourceSha256,observer:{
    method:'Sogou',bothCandidatesAtCaret:true,bothUnobscured:true,
    undo:'Ctrl+Z',execute:'Ctrl+Enter',source:'participant-confirmed'
  }}
}
function classify(raw,id,probeSha256) {
  const r=raw.input
  assert.ok(raw.id===id && raw.mode==='input' && raw.variant==='input' && raw.complete===true)
  assert.ok(raw.app==='searchdbpad-gpui-probe.exe' && raw.engine==='Elasticsearch 8.6.1' && raw.sha256===probeSha256)
  assert.ok(raw.searchCount===1 && r.searches===1 && r.attempts===1 && r.extraUndos===0)
  assert.ok(r.firstCommit===true && r.returnedToEmpty===true && r.secondCommit===true && r.fiveExpectedHits===true)
  assert.ok(typeof r.firstMarked==='boolean' && typeof r.secondMarked==='boolean')
  const marks=r.firstMarked && r.secondMarked
  assert.ok(r.status===(marks?'passed':'incomplete'))
  assert.ok(r.reason===(marks?'editor-sequence-and-one-query':'marked-text-not-observed'))
  assert.ok(r.noQueryDuringComposition===(marks?true:null))
  // Return only classification fields, never the window data or typed text.
  return {status:r.status,reason:r.reason,firstMarked:r.firstMarked,firstCommit:r.firstCommit,
    returnedToEmpty:r.returnedToEmpty,secondMarked:r.secondMarked,secondCommit:r.secondCommit,
    attempts:r.attempts,extraUndos:r.extraUndos,searches:r.searches,fiveExpectedHits:r.fiveExpectedHits,
    noQueryDuringComposition:r.noQueryDuringComposition}
}
function verify(probeSha256,record) {
  const source=original(record.id)
  const expected=confirmed(record.id,digest(source))
  assert.ok(require('node:util').isDeepStrictEqual(record,expected),'Unmatched input confirmation')
  const probe=classify(json(source),record.id,probeSha256)
  return {...expected,probeSha256,probe}
}
function read(probeSha256) {
  if(!fs.existsSync(file))return null
  const record=json(file)
  if(json(original(record.id)).sha256!==probeSha256)return null
  return verify(probeSha256,record)
}
if(require.main===module) {
  const [action,id,...other]=process.argv.slice(2)
  assert.ok(action==='--confirm-sogou' && !other.length,
    'Only after the participant confirms both candidates followed the caret without obstruction, Ctrl+Z once and Ctrl+Enter once')
  const record=confirmed(id,digest(original(id)))
  verify(digest(path.join(work,'searchdbpad-gpui-probe.exe')),record)
  fs.writeFileSync(file,JSON.stringify(record,null,2)+'\n',{flag:'wx'})
  console.log('Recorded the participant confirmation separately from the probe result',id)
}
module.exports={read,classify}
