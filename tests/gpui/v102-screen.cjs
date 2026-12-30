// Optional Windows-only checks of existing captures. No network, new app
// process, user profile or desktop capture. Requires Windows OCR zh-Hans-CN.
// node tests/gpui/v102-screen.cjs .orca/v102-windows-<uuid>.json
'use strict'
const assert = require('node:assert/strict')
const { spawnSync } = require('node:child_process')
const { basename, dirname, join, resolve } = require('node:path')
const { readFileSync } = require('node:fs')

const scratch = resolve(__dirname, '..', '..', '.orca')
const file = resolve(process.argv[2] || '')
assert.equal(dirname(file), scratch, 'Supply a local v102-browse manifest')
assert.match(basename(file), /^v102-windows-[0-9a-f-]{36}\.json$/)
const { version, results, planned } = JSON.parse(readFileSync(file, 'utf8'))
assert.equal(version, '1.0.2')
assert.equal(results.length, planned, 'Incomplete real-window run')

// Prefer stable anchors over full OCR transcripts. Negative checks for
// stale content are always paired with a positive check on the same PNG.
const cases = []
const footer = [249, 706, 515, 41]
const detail = [898, 154, 465, 490]
const count = [615, 490, 390, 170]
function screen (name, required, forbidden, region, probe) {
  const [test, shot] = name.split('/')
  const entry = results.find(r => r.name === test)
  if (!entry) return // a selected subset of the real-window run
  assert.ok(entry.shots.includes(shot), name)
  assert.equal(dirname(entry.dir), scratch)
  assert.match(basename(entry.dir), /^v8-[a-f0-9]{32}-evidence$/)
  assert.ok([800, 1024, 1366].includes(entry.width))
  assert.ok(['light', 'dark'].includes(entry.theme))
  const path = join(entry.dir, ['v8', entry.theme, entry.width, shot].join('-') + '.png')
  cases.push({ name, path, required, forbidden, region, probe })
}

screen('novice/orders', [/共匹配50条/], undefined, footer)
screen('novice/filtered', [/共匹配17条/, /failed/i])
screen('novice/detail', [/记录详情/, /timeout/i, /reason/i], undefined, detail)
screen('novice/reset', [/共匹配50条/], undefined, footer)
screen('opensearch/filtered', [/共匹配17条/])
screen('narrow/folded', [/status=failed/i], /未应用|paid/i)
screen('narrow/folded', [/本页17条/], undefined, footer)
screen('narrow/reopened', [/paid/i, /failed/i])
screen('cross/chosen', [/status/i], /_id/i, [288, 162, 167, 37])
screen('cross/opened', [/共匹配50条/], undefined, footer)
screen('cross/back', [/共匹配17条/, /failed/i])
screen('tree/query', [/orders/i, /status=failed/i], /未应用|paid/i)
screen('tree/create', [/新建连接/, /Elasticsearch/i, /OpenSearch/i, /Solr/i])
screen('tree/reopened', [/未应用/, /paid/i, /failed/i])
screen('four/applied', [/共匹配18条/], undefined, [332, 714, 93, 27])
screen('four/folded', [/本页18条/], undefined, footer)
screen('mixed/and', [/共匹配9条/], undefined, footer)
screen('mixed/union', [/共匹配33条/], undefined, footer)
screen('mixed/mixed', [/共匹配20条/], undefined, footer)
screen('keyboard/union', [/共匹配33条/], undefined, footer)
screen('detail-key/raw', [/原始JSON/i, /"note"/i, /\\n/], undefined, detail)
screen('exit/prompt', [/退出SearchDBPad/i])
screen('exit/reopened', [/paid/i, /failed/i])
screen('late-mapping/late', [/共匹配17条/], /未应用/)
screen('late-schema/document', [/ORD[-一]20715/i, /已载入文档/])
screen('late-schema/rank', [/共匹配50条/, /共匹配17条/, /名变化17/])
screen('es-manage/doc', [/目标索引/, /没有可带入/], /ORD[-一]20|timeout/i)
screen('count/count', [/统计数量/, /匹配17条/], undefined, count)
screen('count/nohits', [/未统计总数/], /匹配0条|没有符合条件/)
screen('rows/count', [/计数量/], undefined, count)
screen('rows/count', [/匹配50条/], undefined, footer)
screen('validation/empty', [/没有符合条件/, /修改筛选/, /共匹配0条/])
screen('previous/failure', [/超时/, /paid/i, /上次成功/, /共匹配17条/], /ORD[-一]20/i)
screen('previous/previous', [/共匹配17条/, /pending/i])
screen('denied/orders', [/共匹配50条/], undefined, footer)
screen('denied/again', [/重新连接/], /ORD[-一]20|fixture-private/i)
screen('queue-denied/denied', [/重新连接/], /ORD[-一]20|fixture-private/i)
screen('panel-denied/compare', [/共匹配50条/, /共匹配17条/])
screen('panel-denied/revoked', [/重新连接/], /ORD[-一]20|共匹配|fixture-private|timeout|failed/i)
screen('panel-denied/new', [/共匹配50条/], undefined, footer)
screen('temp-denied/closed', [/重新连接/], /只读|127[.．]0/, [1110, 79, 256, 53])
screen('temp-denied/new', [/共匹配50条/], undefined, footer)
screen('narrow-denied/closed', [/重新连接/], /只读/, [522, 79, 278, 53])
screen('draft-denied/new', [/共匹配50条/], undefined, footer)
// The top bar is present only with multiple connections. Keep the checks
// inside the first slot. The other connection still displays its own host.
screen('bar-denied/revoked', [/已失效/], /127[.．]0/, [7, 1, 260, 36])
screen('bar-denied/blocked', [/已失效/], /127[.．]0/, [7, 1, 260, 36])
screen('bar-denied/refreshed', [/共匹配50条/], undefined, footer)
screen('bar-denied/back', [/共匹配50条/], undefined, footer)
screen('append/applied', [/共匹配9条/], undefined, footer)
screen('shortcut/excluded', [/共匹配25条/], undefined, footer)
screen('after/end', [/没有返回记录/], /没有符合条件/, count)
screen('collapse/end', [/没有返回记录/], /没有符合条件/, count)
// Read the history title separately from the timestamp and elapsed time.
screen('history/history', [/中断/, /orders/i], undefined, [215, 534, 144, 25])
screen('history/history', [/仅摘要/], undefined, [334, 554, 99, 33])
screen('solr-blanks/blank', [/共匹配9条/], /未应用/)
// The limit is present as help text even for valid input. Compare the
// same solid background point of the Done button before and after editing.
const doneButton = [933, 704]
screen('solr-count/blocked', [/整数/], undefined, [590, 565, 315, 58], doneButton)
screen('solr-count/valid', [/整数/], undefined, [590, 565, 315, 58], doneButton)
screen('solr-count/away', [/整数/], undefined, [590, 565, 315, 58], doneButton)
screen('solr-count/hover', [/整数/], undefined, [590, 565, 315, 58], doneButton)
screen('solr-logic/paid', [/至少匹配8条/], /共匹配8条/)
screen('solr-omitted/orders', [/不完整/, /总数不确定/], /共匹配0条|没有符合条件/)
assert.ok(cases.length, 'No matching OCR checks for these scenarios')

const result = spawnSync('powershell.exe', ['-NoProfile', '-NonInteractive', '-File', join(__dirname, 'v102-ocr.ps1')], {
  windowsHide: true,
  encoding: 'utf8',
  input: JSON.stringify(cases.map(({ name, path, region, probe }) => ({ name, path, region, probe })))
})
if (result.error) throw result.error
assert.equal(result.status, 0, result.stderr)
const output = result.stdout.trim().split(/\r?\n/).map(line => JSON.parse(line))
assert.deepEqual(output.map(x => x.name), cases.map(x => x.name))
const buttons = output.filter(x => x.rgb)
if (cases.some(x => x.probe)) {
  assert.equal(buttons.length, 4)
  const contrast = ({ rgb: [r, , b] }) => b - r
  for (const button of buttons.slice(1)) {
    assert.ok(contrast(buttons[0]) > 30 && contrast(button) > contrast(buttons[0]) + 50,
      'The Solr Done button should be dimmed at 0 and active at 37')
    assert.ok(button.lightPixels > 15, button.name + ' must show a light label on the active blue button')
  }
}
let errors = 0
for (const [index, { name, required, forbidden }] of cases.entries()) {
  const { text } = output[index]
  const missing = required.filter(pattern => !pattern.test(text))
  if (missing.length || forbidden?.test(text)) {
    errors++
    console.error(name, 'Review the original PNG. Missing', missing, 'unexpected', forbidden?.exec(text)?.[0])
  } else {
    console.log('PASS', name)
  }
}
assert.equal(errors, 0, 'Review mismatches against the original synthetic captures')
console.log('Passed', cases.length, 'screen checks')
