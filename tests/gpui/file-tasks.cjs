'use strict'
// A loopback gate delays only the first export request or an import batch.
// Never forward a held mutation. Other reads use the lab's ES8 node.
const assert = require('node:assert/strict')
const fs = require('node:fs')
const http = require('node:http')
const path = require('node:path')
const { once } = require('node:events')
const { setTimeout: delay } = require('node:timers/promises')
const { withFixtureWindow } = require('./fixture-window.cjs')

function deadline (promise, stage) {
  return Promise.race([promise, delay(5000, null, { ref: false }).then(() => { throw Error('Gate timeout ' + stage) })])
}
module.exports = async function fileTasks ({ run, base, report, query, index, check }) {
  assert.equal(index, 'sdbp-orders-a')
  assert.match(base, /^http:\/\/127\.0\.0\.1:\d+$/)
  assert.equal(base, process.env.SDBP_FIXTURE_URL)
  assert.equal(report.id, process.env.SDBP_FIXTURE_ID)
  const root = path.join(run, 'gp-1')
  const output = path.join(root, 'tray.json')
  const parts = () => fs.readdirSync(root).filter(f => f.endsWith('.partial'))
  assert.ok(!fs.existsSync(output) && !parts().length)
  const stats = report.fileGate = { simulated: 'HTTP delay only. All bulk writes at this proxy are blocked.',
    cancellations: 0, completions: 0, releasedCursors: 0, blockedBatches: 0, unexpected: 0 }
  let next
  function hold (mode) {
    assert.ok(!next)
    const current = next = { mode, incoming: Promise.withResolvers(), closed: Promise.withResolvers(), allow: Promise.withResolvers() }
    return {
      received: () => deadline(current.incoming.promise, 'arrive ' + mode),
      disconnected: () => deadline(current.closed.promise, 'disconnect ' + mode),
      release () { assert.equal(mode, 'export'); current.allow.resolve(true) }
    }
  }
  const gateway = http.createServer((req, res) => {
    const incoming = async () => {
      const method = req.method
      const url = new URL(req.url, base)
      const { pathname: route } = url
      const search = method === 'POST' && route === '/' + index + '/_search'
      const bulk = method === 'POST' && route === '/_bulk'
      const cursor = ['POST', 'DELETE'].includes(method) && route === '/_search/scroll'
      const catalog = method === 'GET' && ['/', '/_cat/indices', '/' + index + '/_mapping'].includes(route)
      if (!(catalog || cursor || bulk || search) || url.origin !== base || req.headers.authorization ||
          (bulk && next?.mode !== 'import')) {
        stats.unexpected++
        req.resume()
        return res.writeHead(403).end()
      }
      const chunks = []
      for await (const chunk of req) chunks.push(chunk)
      const gate = next
      if (gate && (bulk || (gate.mode === 'export' && search && url.searchParams.has('scroll')))) {
        next = null
        if (bulk) stats.blockedBatches++
        res.once('close', () => {
          if (!res.writableFinished) {
            stats.cancellations++
            gate.closed.resolve()
            gate.allow.resolve(false)
          }
        })
        gate.incoming.resolve()
        if (!await gate.allow.promise) return
      }
      assert.ok(!bulk)
      const headers = method === 'GET' ? {} : { 'content-type': 'application/json' }
      const upstream = await fetch(url, { method, redirect: 'error', headers,
        body: method === 'GET' ? undefined : Buffer.concat(chunks), signal: AbortSignal.timeout(12000) })
      const reply = Buffer.from(await upstream.arrayBuffer())
      if (cursor && method === 'DELETE' && upstream.ok && JSON.parse(reply).succeeded) stats.releasedCursors++
      if (search && url.searchParams.has('scroll') && upstream.ok) stats.completions++
      res.writeHead(upstream.status, { 'content-type': 'application/json' }).end(reply)
    }
    incoming().catch(() => { stats.unexpected++; res.destroy() })
  })
  gateway.listen(0, '127.0.0.1')
  await once(gateway, 'listening')
  const endpoint = 'http://127.0.0.1:' + gateway.address().port
  try {
    await withFixtureWindow({ run, base: endpoint, report, pass: 3 }, async w => {
      const { read, click, key, ui, input, runQuery, shot, settle } = w
      const s = () => read().studio
      const task = () => s().fileTask
      const initial = await runQuery(query)
      assert.equal(initial.total, 23)
      await key('ctrl-k')
      await click('studio-nav-9')
      await input({ file: 'tray' })
      await input({ count: '5' })
      const startExport = async () => {
        const gate = hold('export')
        await click('begin-export', true)
        await gate.received()
        assert.ok(s().busy && parts().length === 1)
        await click('studio-back')
        assert.ok(task().detached && task().transferring && !task().importing)
        return gate
      }
      const stopped = await startExport()
      await ui('closeConnection')
      assert.ok(!read().disconnect && task().transferring)
      await key('ctrl-t')
      assert.equal((await runQuery(query)).total, 23)
      assert.ok(task().transferring && task().fileBusyCount === 1)
      await shot('file-background')
      await click('cancel-transfer')
      await stopped.disconnected()
      await settle(v => !v.fileTask.transferring, 'stopped export')
      assert.ok(!fs.existsSync(output) && !parts().length)
      assert.equal(read().total, 23)
      await click('open-transfer')
      assert.ok(s().error && s().result && !task().detached)
      check('delayed export in background, query another tab, prevent disconnect, stop from status bar and remove partial file')
      const completed = await startExport()
      await key('ctrl-n')
      assert.equal(read().connections.length, 2)
      assert.ok(!task().detached && task().fileBusyCount === 1)
      completed.release()
      await settle(v => v.fileTask.fileDoneCount === 1, 'export delivered to background connection')
      assert.ok(read().form && !task().detached && !s().result)
      await key('ctrl-pageup')
      assert.equal(read().total, 23)
      assert.ok(task().detached && !task().transferring)
      await click('open-transfer')
      assert.ok(!s().error && s().result)
      assert.equal(JSON.parse(fs.readFileSync(output)).length, 5)
      assert.ok(!parts().length && stats.releasedCursors === 1)
      check('retry streamed five real rows, cursor cleared and completion remained on the originating connection')
      await click('direction-1')
      await click('studio-access')
      await input({ typed: new URL(endpoint).host })
      await click('prompt-submit')
      assert.ok(s().write)
      await input({ file: 'import' })
      await click('begin-import')
      await input({ typed: index })
      const batch = hold('import')
      await click('prompt-submit', true)
      await batch.received()
      await click('studio-back')
      assert.ok(task().importing)
      await key('ctrl-pagedown')
      await key('ctrl-n')
      assert.equal(read().connection, 1)
      assert.equal(read().connections.length, 2)
      assert.ok(task().importing && s().write)
      await key('ctrl-tab')
      assert.equal((await runQuery(query)).total, 23)
      await click('open-transfer', true)
      assert.ok(s().busy)
      await click('stop-panel-task')
      await batch.disconnected()
      assert.ok(s().result && s().error && !s().reviewed && !s().busy)
      await click('studio-back')
      await key('ctrl-pagedown')
      await key('ctrl-pageup')
      assert.ok(!s().write && !task().detached)
      assert.equal((await runQuery(query)).total, 23)
      assert.deepEqual([stats.unexpected, stats.blockedBatches, stats.cancellations, stats.completions], [0, 1, 2, 1])
      check('blocked one synthetic bulk request before forwarding, protected connection and permission, stopped in task details')
    })
  } finally {
    gateway.close()
    gateway.closeAllConnections()
  }
}
