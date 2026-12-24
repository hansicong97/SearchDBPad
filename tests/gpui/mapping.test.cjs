const { test } = require('node:test')
const assert = require('node:assert/strict')
const fs = require('node:fs')
const path = require('node:path')
const rows = require('./operations-v041.json')

test('all 71 former operations retain native implementation points', () => {
  assert.equal(new Set(rows.map(r => r.name)).size, 71)
  for (const {name, file, symbol} of rows) {
    const source = fs.readFileSync(path.join(__dirname, '../..', file), 'utf8')
    assert.ok(source.includes(symbol), name + ' missing in ' + file)
  }
})
