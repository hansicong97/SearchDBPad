const assert = require('node:assert/strict')
const { test } = require('node:test')
const { orders, search } = require('./v8-orders.cjs')

const rows = orders(Date.parse('2026-12-27T12:00:00Z'))
const failed = { term: { status: 'failed' } }
test('orders fixture matches the field and literal, including case', () => {
  const results = query => search(rows, { query, size: 50 }).hits
  assert.equal(results({ match_all: {} }).hits.length, 50)
  assert.equal(results(failed).total.value, 17)
  assert.ok(results(failed).hits.every(row => row._source.reason === 'timeout'))
  assert.equal(results({ term: { status: 'FAILED' } }).total.value, 0)
  assert.equal(results({ term: { reason: 'failed' } }).total.value, 0)
  assert.equal(results({ bool: { must_not: failed } }).total.value, 33)
  assert.equal(results({ term: { verified: true } }).total.value, 25)
  assert.equal(results({ term: { verified: 'true' } }).total.value, 0)
})
test('filter, sort, and page are applied in order and leave source rows intact', () => {
  const query = { bool: { must: [failed, { range: { amount: { gte: 336, lte: 351 } } }] } }
  const page = order => search(rows, { query, sort: [{ amount: order }], size: 3, from: 1 }).hits
  assert.equal(page('asc').total.value, 6)
  assert.deepEqual(page('asc').hits.map(row => row._source.amount), [339, 342, 345])
  assert.deepEqual(page('desc').hits.map(row => row._source.amount), [348, 345, 342])
  assert.equal(search(rows, { query: { range: { created_at: { gte: '2026-12-27T11:00:00Z' } } } }).hits.total.value, 3)
  assert.equal(rows[0]._source.amount, 329)
})

test('Solr keeps q, fq, sort, start and rows independent', () => {
  const { select } = require('./v8-orders.cjs')
  const res = select(rows, new URLSearchParams('q=*:*&fq=status:failed&sort=amount+desc&start=1&rows=2'))
  assert.equal(res.response.numFound, 17)
  assert.deepEqual(res.response.docs.map(d => d.amount), [375, 372])
  assert.ok(res.response.docs.every(d => d.status === 'failed' && d.reason === 'timeout'))
  assert.equal(select(rows, new URLSearchParams('q=status:FAILED')).response.numFound, 0)
  assert.throws(() => select(rows, new URLSearchParams('q=unknown:failed')))
})
