'use strict'
// Postprocess only the current two completed runs. Never publish profiles or logs.
const fs = require('node:fs')
const path = require('node:path')
const assert = require('node:assert/strict')
const { createHash } = require('node:crypto')
const id = process.argv[2]
assert.match(id, /^sdbp-[a-f0-9]{32}$/)
const dir = path.resolve(__dirname, '../../.orca/live', id)
const release = path.resolve(__dirname, '../../release/phase2-preview')

function stats(values) {
  if (values.some(v => !Number.isFinite(v))) return null
  const sorted = [...values].sort((a, b) => a - b)
  return { median: sorted[2], p95: sorted[4] }
}

const out = { id, productionFiles: [] }
for (const line of fs.readFileSync(path.join(release, 'SHA256SUMS.txt'), 'utf8').trim().split(/\r?\n/)) {
  const [, hash, file] = line.match(/^([0-9a-f]{64})  ([-.a-zA-Z0-9/]+)$/)
  const bytes = fs.readFileSync(path.join(release, file))
  assert.equal(createHash('sha256').update(bytes).digest('hex'), hash)
  out.productionFiles.push({ file, bytes: bytes.length, sha256: hash })
}
for (const engine of ['electron', 'tauri']) {
  const data = JSON.parse(fs.readFileSync(path.join(dir, engine + '.json')))
  assert.equal(data.id, id)
  assert.equal(data.smoke, false)
  assert.equal(data.idleMs, 60000)
  assert.equal(data.launch.length, 5)
  assert.equal(data.orders.total, 12)
  assert.equal(data.orders.ids.length, 10)
  for (const arr of Object.values(data.samples)) assert.equal(arr.length, 30)
  assert.equal(data.warm.query.length, 3)
  assert.equal(data.warm.cancel.length, 3)
  const lowerBound = key => stats(data.launch.map(row =>
    row.firstContentfulPaintMs == null ? null : Math.max(row.firstContentfulPaintMs, row[key])))
  const totalsMiB = Object.fromEntries(Object.entries(data.usage.totals)
    .map(([key, value]) => [key.replace('Bytes', ''), value == null ? null : value / 1048576]))
  out[engine] = {
    gpu: [...new Set(data.launch.map(row => row.gpu.glRenderer))],
    gpuCompositing: data.launch.map(row => row.gpu.featureStatus.gpu_compositing),
    measurementsMs: { ...data.summaryMs,
      editorAfterFcpLowerBoundMs: lowerBound('editorMs'), queryableAfterFcpLowerBoundMs: lowerBound('queryableMs') },
    processCount: data.usage.processes.length, totalsMiB
  }
}
const summary = JSON.stringify(out, null, 2) + '\n'
fs.writeFileSync(path.join(dir, 'web-summary.json'), summary)
console.log(summary)
