'use strict'
const assert = require('node:assert/strict')
const { setTimeout: delay } = require('node:timers/promises')

// Only called from Operations on the verified, disposable two-node cluster.
// Observe every effect from a separate HTTP client. A response alone does
// not establish the post-reroute placement or availability of a document.
async function shardWindow({ index, readEngine, choose, change, click, input, state, capture, check }) {
  const expected = ['fixture-one', 'fixture-two']
  const nodes = await readEngine('/_cat/nodes?format=json&h=name')
  assert.deepEqual(nodes.map(v => v.name).sort(), expected)
  const current = async (copies, primary) => {
    const until = Date.now() + 40000
    do {
      const rows = await readEngine('/_cat/shards/' + index + '?format=json&h=index,shard,prirep,state,node')
      if (rows.length === copies && rows.every(v => v.index === index && v.shard === '0' &&
          v.state === 'STARTED' && expected.includes(v.node))) {
        const p = rows.find(v => v.prirep === 'p')?.node
        const r = rows.find(v => v.prirep === 'r')?.node
        if (p && (!primary || p === primary) && (copies === 1 || (r && r !== p))) return { p, r }
      }
      await delay(170)
    } while (Date.now() < until)
    throw Error('Allocation failed to converge on the expected test nodes')
  }
  const verify = async () => assert.equal((await readEngine('/' + index + '/_count')).count, 20)
  const { p } = await current(1)
  const dest = expected.find(n => n !== p)
  await change(13, index, { shard: 0, from_node: p, to_node: dest })
  await current(1, dest)
  await verify()
  check('desktop confirmed a real primary shard move and all twenty documents remained readable')
  await change(7, index, { index: { number_of_replicas: 1 } })
  const { r } = await current(2, dest)
  await choose(2, { target: index })
  await capture('pair')
  const command = node => ({ shard: 0, node, allow_primary: false })
  await choose(14, { target: index, editor: JSON.stringify(command(dest), null, 2) })
  await click('prepare')
  assert.ok(state().prompt)
  await input({ typed: index })
  await click('prompt-submit')
  assert.ok(state().error && !state().prompt)
  await current(2, dest)
  check('primary allocation cancellation with allow_primary false was rejected in the window')
  await input({ target: index, editor: JSON.stringify(command(r), null, 2) })
  await click('prepare')
  assert.ok(state().prompt)
  await input({ typed: index })
  await click('prompt-submit')
  assert.ok(!state().error && !state().prompt && state().result)
  await current(2, dest)
  await verify()
  check('desktop replica cancellation acknowledged, both copies started, count verified')
  await change(7, index, { index: { number_of_replicas: 0 } })
  await current(1, dest)
}
module.exports = { shardWindow }
