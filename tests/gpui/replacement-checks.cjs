'use strict'
// Summarize the logged checks without copying profiles, routes or process logs
// into release evidence. Only fixed test labels and verified digests survive.
const fs = require('node:fs')
const path = require('node:path')
const assert = require('node:assert/strict')
const { hash } = require('./cancel-report.cjs')
const root = path.resolve(__dirname, '../..')
const work = path.join(root, '.orca/gpui-rc2')
const ev = path.join(root, 'release/gpui-rc2/evidence')
const read = source => fs.readFileSync(source,'utf8').replace(/^\uFEFF/, '')
const json = source => JSON.parse(read(source))
const digest = source => hash(fs.readFileSync(source))
const version = read(path.join(root, 'native/gpui-preview/Cargo.toml')).match(/^version\s*=\s*"([^"]+)"/m)[1]
module.exports={version,work,root,ev,read,json,digest}
