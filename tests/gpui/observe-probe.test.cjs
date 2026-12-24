'use strict'

const {test}=require('node:test')
const assert=require('node:assert/strict')
const {match}=require('./observe-probe.cjs')

const sample={
  clock:{utcMs:10000,qpcMs:200},
  queries:[{sent:10010,frameAt:10020,driver:23}],
  cancellations:[{sent:10100,frameAt:10109,closed:10113,driver:21}]
}
const all=[
  {event:'success',at:10020,ticks:221},
  {event:'cancelled',at:10109,ticks:310}
]

test('aligns by frame timestamp and uses the later of the observed event and socket close',()=>{
  const {query,cancel}=match([...all].reverse(),sample)
  assert.deepEqual(query,[{notified:11,polled:23,difference:12,readAfterFrame:1}])
  assert.deepEqual(cancel,[{notified:13,polled:21,difference:8,readAfterFrame:1}])
})

test('keeps a slower notification and excludes unrelated warmups from the paired comparison',()=>{
  const late={...all[0],ticks:235}
  const data=match([{event:'success',at:9999,ticks:201},late,all[1]],sample)
  assert.equal(data.query.length,1)
  assert.equal(data.query[0].difference,-2)
})

test('rejects missing, duplicated or misclassified observations instead of using the poll sample',()=>{
  assert.throws(()=>match(all.slice(1),sample),/Missing/)
  assert.throws(()=>match(all.concat(all[0]),sample),/Ambiguous/)
  assert.throws(()=>match([all[0],{...all[1],event:'success'}],sample),/Missing/)
  assert.throws(()=>match([{...all[0],ticks:200},all[1]],sample),/clock/)
})
