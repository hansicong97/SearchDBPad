'use strict'

const path = require('node:path')
const fs = require('node:fs')
const { createHash } = require('node:crypto')
const assert = require('node:assert/strict')
const root = path.resolve(__dirname, '../..')
const cache = path.join(root, '.orca/gpui-rc2')
const program = variant => path.join(cache, variant === 'parallel' ? 'parallel' : '', 'searchdbpad-gpui-probe.exe')
const fingerprint = file => createHash('sha256').update(fs.readFileSync(file)).digest('hex')

function order(pilot = false) {
  const names = ['stock','parallel']
  const rotation = [[0,1],[1,0]]
  return Array.from({ length: pilot ? 1 : 8 }, (_, i) => {
    const round = i + 1
    return rotation[i % 2].map(j => {
      const variant = names[j]
      const native = true
      return { variant, native, round, idle: round === 8, name: variant + '-side-' + round }
    })
  }).flat()
}

function versions() {
  const result = { stock: fingerprint(program('stock')), parallel: fingerprint(program('parallel')),
    gp:fingerprint(path.join(__dirname,"gp.cjs")),design:fingerprint(__filename) }
  assert.notEqual(result.stock, result.parallel)
  return result
}

function writeManifest(dir, data) {
  fs.writeFileSync(path.join(dir, 'crossover.json'), JSON.stringify(data, null, 2) + '\n', { flag: 'wx' })
}
module.exports = { order, program, versions, writeManifest }
