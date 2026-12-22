'use strict'
const assert = require('node:assert/strict')
const path = require('node:path')

// The driver owns only the test profile and window automation. Use the
// production main, preload and renderer as a unit, including packaged files.
if (process.argv.includes('--preview-asar')) {
  const archive = path.resolve(__dirname, '../../release/phase1-preview/win-unpacked/resources/app.asar')
  const metadata = require(path.join(archive, 'package.json'))
  assert.equal(metadata.name, 'searchdbpad-preview')
  assert.equal(metadata.main, 'dist/main/index.js')
  console.log('Testing packaged ASAR', metadata.productName, metadata.version)
  require(path.join(archive, metadata.main))
} else {
  require('../../dist/main/index.js')
}
