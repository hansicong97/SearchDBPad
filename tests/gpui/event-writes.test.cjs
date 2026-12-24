'use strict'
const {test}=require('node:test')
const assert=require('node:assert/strict')
const {measure,order}=require('./event-writes.cjs')
function fixture(line){
  const sample={label:line?'line':'fragments',queries:[],cancellations:[]}
  const stats=[]
  const events=[]
  for(let i=0;i<60;i++){
    const cancel=i>=30
    const at=100+i
    const row={frameAt:at,sent:at-9,ms:6,driver:14}
    if(cancel)row.closed=at+2
    sample[cancel?'cancellations':'queries'].push(row)
    const text=JSON.stringify({event:cancel?'cancelled':'success',at,example:'北京'})+'\n'
    events.push(text)
    stats.push([at,line?1:4,Buffer.byteLength(text),12000])
  }
  return [sample,[line,stats],Buffer.from(events.join(''))]
}
test('event writer control keeps the two positions balanced and the two forms in one build',()=>{
  const plan=order(false)
  assert.equal(plan.length,8)
  for(const key of ['fragments','line']){
    const positions=plan.flatMap((row,i)=>row.variant===key?[i%2]:[])
    assert.deepEqual(positions.sort(),[0,0,1,1])
  }
  assert.equal(order(true).length,2)
})
test('measure UTF-8 byte length and include the later HTTP close without subtracting an estimated interval',()=>{
  for(const mode of [false,true]){
    const {query,cancel}=measure(...fixture(mode))
    assert.equal(query[0].calls,mode?1:4)
    assert.equal(query[0].write,0.012)
    assert.equal(query[0].wait,5)
    assert.equal(cancel[0].wait,3)
    assert.equal(cancel[0].visible,11)
    assert.equal(cancel[0].driver,14)
  }
})
test('reject mismatched mode, missing writes, divided lines, invalid counters and wrong frame timestamps',()=>{
  for(const change of [
    data=>data[1][0]=false,
    data=>data[1][1].pop(),
    data=>data[1][1][1][1]=2,
    data=>data[1][1][0][2]--,
    data=>data[1][1][0][3]=-1,
    data=>data[0].queries[0].frameAt++,
    data=>data[0].cancellations[0].frameAt=100,
  ]){
    const data=fixture(true)
    change(data)
    assert.throws(()=>measure(...data))
  }
})
