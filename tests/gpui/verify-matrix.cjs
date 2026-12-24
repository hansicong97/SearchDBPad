'use strict'
// Independent of matrix.ps1. Recompute required cases, pinned versions,
// identity uniqueness, binary and image digests and critical observations.
// Only evidence from the final driver/probe pair can contribute to a pass.
const fs = require('node:fs')
const path = require('node:path')
const crypto = require('node:crypto')
const assert = require('node:assert/strict')
const root = path.resolve(__dirname, '../..')
const work = path.join(root, '.orca/gpui-rc2')
const ev = path.join(root, 'release/gpui-rc2/evidence')
const digest = file => crypto.createHash('sha256').update(fs.readFileSync(file)).digest('hex')
const read = file => JSON.parse(fs.readFileSync(file, 'utf8').replace(/^\uFEFF/, ''))
const versions = {
  es62: '6.2.4', es63: '6.3.2', es66: '6.6.1', es68: '6.8.23',
  es7: '7.17.29', es8: '8.6.1', es9: '9.2.0',
  os1: '1.3.20', os2: '2.19.3', solr8: '8.11.4', solr9: '9.9.0'
}
const service = ['Verify', 'Auth', 'Transfer', 'Shards']
const ui = ['Workbench', 'Operations', 'Credentials', 'Tls']
function planned() {
  const rows = []
  for (const [alias, version] of Object.entries(versions)) {
    const engine = alias.startsWith('solr') ? 'solr' : alias.startsWith('os') ? 'opensearch' : 'elasticsearch'
    for (const cloud of engine === 'solr' ? [false, true] : [false]) {
      const modes = ['Verify', 'Transfer', 'Workbench']
      if (engine !== 'solr') modes.push('Shards', 'Operations')
      if (!cloud && !['es62', 'es63', 'es66'].includes(alias)) modes.push('Auth', 'Credentials')
      if (['es8', 'os2'].includes(alias)) modes.push('Tls')
      rows.push({ key: alias + (cloud ? '-cloud' : ''), engine, version, cloud, modes })
    }
  }
  return rows
}
function checkScreens(folder, screens) {
  const names = new Set()
  for (const shot of screens) {
    assert.match(shot.name, /^[a-z0-9-]+$/i)
    assert.ok(!names.has(shot.name), 'Duplicate capture ' + shot.name)
    names.add(shot.name)
    const file = path.join(ev, folder, shot.name + '.png')
    assert.equal(digest(file), shot.sha256, file)
    const header = fs.readFileSync(file).subarray(0, 24)
    assert.equal(header.toString('hex', 0, 8), '89504e470d0a1a0a')
    assert.ok(shot.width === header.readUInt32BE(16) && shot.height === header.readUInt32BE(20) && shot.scale > 0)
  }
  return names
}
function observations(row, d) {
  const { checks, measures: m, mode } = d
  const has = (...terms) => {
    for (const term of terms) assert.ok(checks.some(c => c.includes(term)), row.key + ' ' + mode + ' missing ' + term)
  }
  if (row.engine === 'solr') {
    assert.equal(d.uniqueKey, row.cloud ? 'sku' : 'id')
    if (row.cloud) assert.equal(d.logicalShards, 2)
  }
  if (service.includes(mode)) {
    assert.ok(d.isolated && d.failed === null && m.driverPeakWorkingSetBytes > 0)
    has('version and random identity', 'read-only, target check and revoke')
  } else {
    assert.ok(d.clicks > 0)
    const folder = mode.toLowerCase() + '/' + row.engine + '-' + row.version + (row.cloud ? '-cloud' : '')
    const names = checkScreens(folder, d.screens)
    if (mode === 'Tls') assert.ok(names.has('secure') && names.has('certificate'))
    if (row.key === 'es8' && mode === 'Workbench') {
      for (const file of ['query', 'raw-hit', 'raw-json', 'compare', 'menu', 'confirm', 'compact', 'conflict', 'history', 'copy-preview', 'file-background']) assert.ok(names.has(file), file)
      has('native Save As', 'native Windows Open', 'explicit four-file', 'encrypted archive', 'offline HTTP policy')
      const g = d.fileGate
      assert.ok(g.unexpected === 0 && g.cancellations === 2 && g.completions === 1 && g.blockedBatches === 1 && g.releasedCursors >= 1)
    }
    if (row.key === 'es8' && mode === 'Operations') {
      for (const file of ['task-running', 'task-stopped', 'multi-target', 'locate-target', 'pair']) assert.ok(names.has(file), file)
    }
  }
  switch (mode) {
    case 'Verify':
      has('original server JSON and fifth row preserved')
      if (['es7', 'es8', 'es9', 'os1', 'os2'].includes(row.key)) has('without stored ID or exact total, conservative lower bound')
      has('document CRUD', 'stale replacement', 'distinct second page', 'cursor cleanup', 'client cancellation after first poll and rerun')
      if (row.engine === 'solr') has('mismatched uniqueKey rejected, soft and hard commits')
      else {
        const job = m.taskCancellation
        assert.ok(job.cancelled && job.completed && job.batches > 0 && job.total > 0 && job.msUntilObserved >= 0)
        has('throttled reindex', 'asynchronous reindex')
      }
      break
    case 'Transfer':
      for (const k of ['inputBytes', 'outputBytes']) assert.ok(m[k] >= 100 * 1024 * 1024)
      assert.equal(m.written, 10000)
      assert.equal(m.exported, 10000)
      for (const k of ['completedBeforeImportCancel', 'fetchedBeforeExportCancel']) assert.ok(m[k] > 0 && m[k] < 10000)
      assert.equal(m.residualParts, 0)
      has('cancelled import', 'cancelled CSV', 'no partial files')
      break
    case 'Shards': {
      const sh = m.shards
      assert.ok(sh.nodes === 2 && sh.primaryBefore !== sh.primaryAfter && sh.acknowledged && sh.startedAfter === 2)
      has('engine refused cancellation of the primary', 'replica cancellation acknowledged')
      break
    }
    case 'Auth':
      has('missing and rejected Basic', 'Basic allowed read and denied mutation')
      break
    case 'Workbench':
      has('original server JSON in the first record and full response')
      has('default read only', 'Beijing 5 results', 'pin and compare', 'manual connect and query',
        'capability-filtered', 'concurrent update protected', 'no overwrite', 'connection switching revokes',
        'selected fixture markers absent', 'parameterized favorite')
      break
    case 'Credentials':
      has('without opening a session', 'new process received no password', 'after forgetting', 'absent from persisted bytes')
      break
    case 'Operations':
      has('real primary shard move', 'desktop replica cancellation', 'confirmed server cancellation',
        'Ctrl+L reveals full', 'alias lifecycle', 'cancelled delete confirmation')
      break
    case 'Tls':
      assert.ok(d.tls.query === 1 && d.tls.other === 0 && d.tls.unexpected === 0 && d.tls.primary > 2)
      has('untrusted HTTPS rejected', 'changing URL dropped trust', 'wrong host rejected', 'second attempt without it failed')
      break
    default: assert.fail('Unknown mode')
  }
}

function verify({ serviceOnly = false, windowOnly = false } = {}) {
  assert.ok(!(serviceOnly && windowOnly), 'Select only one matrix subset')
  const identities = new Set()
  const driverSha256 = windowOnly ? undefined : digest(path.join(work, 'out/release/examples/accept.exe'))
  const harnessSha256 = digest(path.join(__dirname, 'servers.ps1'))
  const probeSha256 = serviceOnly ? undefined : digest(path.join(work, 'searchdbpad-gpui-probe.exe'))
  const tests = []
  for (const row of planned()) {
    for (const mode of row.modes) {
      const desktop = ui.includes(mode)
      if ((serviceOnly && desktop) || (windowOnly && !desktop)) continue
      const name = 'live/' + row.key + '/' + mode + '.json'
      const file = path.join(ev, name)
      const r = read(file)
      const id = desktop ? r.id : r.identity
      assert.match(id, /^sdbp-[0-9a-f]{32}$/)
      assert.ok(!identities.has(id), 'Reused fixture ' + name)
      identities.add(id)
      assert.ok(r.ok === true && r.loopbackVerified === true && r.terminatedOwnedProcesses === true, name)
      assert.equal(r.mode, mode, name)
      assert.equal(r.version, row.version, name)
      assert.equal(r.engine, row.engine, name)
      assert.equal(r.topology, row.cloud ? 'collection' : row.engine === 'solr' ? 'core' : ['Shards', 'Operations'].includes(mode) ? 'pair' : 'node', name)
      assert.ok(Date.parse(r.startedAt) < Date.parse(r.verifiedAt), name)
      assert.equal(r.harnessSha256, harnessSha256, name + ' launcher changed')
      assert.equal(desktop ? r.probeSha256 : r.driverSha256, desktop ? probeSha256 : driverSha256, name + ' binary changed')
      observations(row, r)
      tests.push({ key: row.key, engine: row.engine, version: row.version, topology: r.topology,
        mode, desktop, file: name, sha256: digest(file), id, checks: r.checks.length, verifiedAt: r.verifiedAt,
        screenshots: r.screens?.length || 0, clicks: r.clicks || 0, measures: r.measures, tls: r.tls })
    }
  }
  assert.equal(tests.filter(t => !t.desktop).length, windowOnly ? 0 : 43)
  assert.equal(tests.filter(t => t.desktop).length, serviceOnly ? 0 : 32)
  return { verifiedAt: new Date().toISOString(), driverSha256, probeSha256, harnessSha256, tests }
}
if (require.main === module) {
  const serviceOnly = process.argv.includes('--service')
  const windowOnly = process.argv.includes('--window')
  const report = verify({ serviceOnly, windowOnly })
  if (process.argv.includes('--write')) {
    assert.ok(!serviceOnly && !windowOnly, 'Only write a complete matrix')
    fs.writeFileSync(path.join(ev, 'matrix.json'), JSON.stringify(report, null, 2) + '\n')
  }
  console.log('PASS %d cases, %d recorded checks, %d verified screenshots', report.tests.length,
    report.tests.reduce((n, t) => n + t.checks, 0), report.tests.reduce((n, t) => n + t.screenshots, 0))
}
module.exports = { planned, verify, checkScreens }
