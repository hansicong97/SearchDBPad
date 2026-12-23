'use strict'

const assert = require('node:assert/strict')

// The three single-hit ES fixtures used by the probe and benchmark stay intact.
exports.seedOrders = async (url, id, version) => {
  const root = await (await fetch(url, { redirect: 'error' })).json()
  assert.equal(root.cluster_name, id)
  assert.equal(root.version.number, version)
  const index = 'orders'
  const typed = version.startsWith('6.')
  const keyword = { type: 'keyword' }
  const properties = {
    status: keyword, created_at: { type: 'date' }, amount: { type: 'double' },
    channel: keyword, tags: keyword, reason: keyword,
    user: { properties: { id: keyword, profile: { properties: { delivery: { properties: { region: keyword } } } } } }
  }
  const create = await fetch(url + '/' + index, {
    method: 'PUT', redirect: 'error', headers: { 'content-type': 'application/json' },
    body: JSON.stringify({
      settings: { number_of_shards: 1, number_of_replicas: 0 },
      mappings: typed ? { doc: { properties } } : { properties }
    })
  })
  assert.ok(create.ok, 'create orders index ' + create.status)
  const batch = []
  for (let i = 0; i < 14; i++) {
    const order = {
      status: i === 12 ? 'paid' : 'failed',
      created_at: new Date(Date.now() - (i === 13 ? 1510 : 11 + i * 74) * 60000).toISOString(),
      amount: [128.5, 79, 313.8, 560.75, 44.5, 93.9, 319.9][i % 7],
      channel: ['web', 'ios', 'android'][i % 3],
      reason: ['timeout', 'declined', null, undefined][i % 4],
      tags: i % 2 ? ['priority', 'retry'] : ['retry'],
      user: { id: 'U-' + (135 + i), profile: { delivery: { region: ['北京', '广州', '成都'][i % 3] } } }
    }
    const meta = { _id: 'ORD-' + (20716 - i) }
    if (typed) meta._type = 'doc'
    batch.push(JSON.stringify({ index: meta }), JSON.stringify(order))
  }
  const write = await fetch(url + '/' + index + '/_bulk?refresh=true', {
    method: 'POST', redirect: 'error', headers: { 'content-type': 'application/x-ndjson' },
    body: batch.join('\n') + '\n'
  })
  assert.ok(write.ok, 'seed orders ' + write.status)
  assert.equal((await write.json()).errors, false)
  return index
}
