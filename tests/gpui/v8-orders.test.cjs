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

test('orders union counts overlapping records once and mixed groups retain order', () => {
  const app = { term: { channel: 'app' } }
  const expensive = { range: { amount: { gt: 368 } } }
  const result = query => search(rows, { query, size: 50 }).hits.hits
  const both = { bool: { must: [failed, app] } }
  const any = { bool: { should: [failed, app], minimum_should_match: 1 } }
  const mixed = { bool: { should: [failed, { bool: { must: [app, expensive] } }], minimum_should_match: 1 } }
  assert.equal(result(failed)[0]._id, 'ORD-20715')
  assert.equal(result(both).length, 9)
  assert.equal(result(any).length, 33)
  assert.equal(result(mixed).length, 20)
  assert.equal(result({ bool: { ...any.bool, minimum_should_match: 2 } }).length, 9)
  assert.deepEqual(result(mixed), rows.filter(({ _source: s }) => s.status === 'failed' || (s.channel === 'app' && s.amount > 368)))
})

test('repeated Solr fq and one OR expression have independent q semantics', () => {
  const { select } = require('./v8-orders.cjs')
  const count = (q, ...fq) => {
    const params = new URLSearchParams({ q, rows: 50 })
    for (const f of fq) params.append('fq', f)
    return select(rows, params).response.numFound
  }
  assert.equal(count('*:*', 'status:failed', 'channel:app'), 9)
  assert.equal(count('*:*', 'status:failed OR channel:app'), 33)
  assert.equal(count('status:paid', 'status:failed OR channel:app'), 8)
  assert.equal(count('*:*', 'status:pending OR (status:failed AND channel:app)'), 25)
  assert.throws(() => count('*:*', '{!terms}status:failed OR channel:app'))
})
