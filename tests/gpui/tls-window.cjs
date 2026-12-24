'use strict'
// HTTPS ends at a disposable loopback proxy. Only named reads are forwarded
// to the launcher-verified fixture. Never touch a machine/user certificate store.
const { withFixtureWindow } = require('./fixture-window.cjs')
const fs = require('node:fs')
const path = require('node:path')
const { once } = require('node:events')
const { spawnSync } = require('node:child_process')
const { generateKeyPairSync, X509Certificate } = require('node:crypto')
const { createServer } = require('node:https')
const assert = require('node:assert/strict')

function certificates() {
  const keys = generateKeyPairSync('rsa', { modulusLength: 2048 })
  const publicKey = keys.publicKey.export({ type: 'spki', format: 'der' }).toString('base64')
  const data = spawnSync('pwsh.exe', ['-NoProfile', '-NonInteractive', '-File', path.join(__dirname, 'public-chain.ps1')],
    { windowsHide: true, input: publicKey, timeout: 25000 })
  assert.equal(data.status, 0, 'Unable to create short-lived test certificates')
  const { authority, primary, other } = JSON.parse(data.stdout)
  const cert = base64 => new X509Certificate(Buffer.from(base64, 'base64'))
  const issuer = cert(authority)
  const valid = cert(primary)
  const wrong = cert(other)
  assert.ok(issuer.ca && valid.verify(issuer.publicKey) && wrong.verify(issuer.publicKey))
  assert.ok(valid.checkIP('127.0.0.1') && !wrong.checkIP('127.0.0.1'))
  return { issuer, valid, wrong, privateKey: keys.privateKey }
}
module.exports = async function tlsWindow({ run, root, report, check, base, index, query }) {
  assert.ok(['elasticsearch', 'opensearch'].includes(report.engine))
  assert.match(base, /^http:\/\/127\.0\.0\.1:\d+$/)
  assert.equal(index, 'sdbp-orders-a')
  const { issuer, valid, wrong, privateKey } = certificates()
  fs.writeFileSync(path.join(root, 'authority.pem'), issuer.toString(), { flag: 'wx' })
  fs.writeFileSync(path.join(root, 'invalid.pem'), issuer.toString().repeat(2), { flag: 'wx' })
  const routes = new Set(['GET /', 'GET /_cat/indices?format=json&h=index',
    'GET /' + index + '/_mapping', 'POST /' + index + '/_search'])
  const sockets = new Set()
  const listeners = []
  const counters = { rejected: 0, other: 0, primary: 0, query: 0, unexpected: 0 }
  async function listen(cert, name) {
    const key = Buffer.from(privateKey.export({ type: 'pkcs8', format: 'pem' }))
    const server = createServer({ key, cert: cert.toString(), minVersion: 'TLSv1.2' })
    key.fill(0)
    server.on('connection', socket => {
      sockets.add(socket)
      socket.on('close', () => sockets.delete(socket))
    })
    server.on('tlsClientError', () => counters.rejected++)
    server.on('request', async (req, res) => {
      try {
        counters[name]++
        if (name !== 'primary' || req.headers.authorization ||
            !routes.has(req.method + ' ' + req.url) || req.socket.remoteAddress !== '127.0.0.1') {
          counters.unexpected++
          res.writeHead(403).end()
          return
        }
        const chunks = []
        for await (const data of req) chunks.push(data)
        if (req.method === 'POST') counters.query++
        const upstream = await fetch(base + req.url, {
          method: req.method, headers: { 'content-type': 'application/json' },
          body: chunks.length ? Buffer.concat(chunks) : undefined,
          redirect: 'error', signal: AbortSignal.timeout(12000)
        })
        const body = Buffer.from(await upstream.arrayBuffer())
        if (req.url === '/') assert.equal(JSON.parse(body).cluster_name, report.id)
        res.writeHead(upstream.status, { 'content-type': 'application/json', 'content-length': body.length }).end(body)
      } catch {
        counters.unexpected++
        res.destroy()
      }
    })
    server.listen(0, '127.0.0.1')
    await once(server, 'listening')
    listeners.push(server)
    assert.equal(server.address().address, '127.0.0.1')
    return String(server.address().port)
  }
  try {
    process.env.SDBP_CERT_PRIMARY = await listen(valid, 'primary')
    process.env.SDBP_CERT_OTHER = await listen(wrong, 'other')
    report.scope = 'Windows HTTPS against local proxy, anonymous reads to verified engine, generated certificates in memory'
    await withFixtureWindow({ run, base, report, pass: 1, form: true }, async w => {
      const { ui, click, input, settle, read, picker, shot, runQuery } = w
      const current = () => read().connections.find(c => c.id === read().connection)
      const status = () => read().studio
      const set = async (text = 'primary') => {
        await ui('fixture-tls', { text })
        await settle(v => !v.authority && 'tls-authority' in v.buttons, 'new authority required')
      }
      const probe = async success => {
        await click('test-connection')
        await settle((v, s) => !s.connections[0].connecting && (s.connections[0].error || v.tested), 'HTTPS test')
        assert.equal(status().tested, success)
        assert.equal(current().error, !success)
        assert.ok(!current().connected && !status().authority && !status().write)
      }
      const attach = async (port, verify = false) => {
        await picker('authority')
        assert.ok(status().prompt)
        if (verify) {
          await shot('certificate')
          await input({ typed: 'different.invalid' })
          await click('prompt-submit')
          assert.ok(status().error && status().prompt && !status().authority)
        }
        await input({ typed: '127.0.0.1:' + port })
        await click('prompt-submit')
        assert.equal(status().authority, issuer.fingerprint256)
        assert.equal(status().page, null)
      }
      await set()
      await probe(false)
      assert.equal(counters.primary, 0)
      await picker('invalid')
      assert.ok(current().error && !status().authority)
      await picker('authority')
      await click('prompt-back')
      assert.ok(!status().authority && !current().connected)
      check('untrusted HTTPS rejected before HTTP, PEM bundle and aborted trust rejected')
      await attach(process.env.SDBP_CERT_PRIMARY, true)
      await set('other')
      await attach(process.env.SDBP_CERT_OTHER)
      await probe(false)
      assert.equal(counters.other, 0)
      check('fingerprint matched, changing URL dropped trust, wrong host rejected before HTTP')
      await set()
      await attach(process.env.SDBP_CERT_PRIMARY)
      await probe(true)
      assert.equal(counters.primary, 2)
      await probe(false)
      assert.equal(counters.primary, 2)
      check('confirmed CA for one test, second attempt without it failed')
      await attach(process.env.SDBP_CERT_PRIMARY)
      await ui('connect')
      const ready = await w.wait('ready')
      assert.ok(ready.schema && ready.target === index)
      await settle((v, s) => !s.connections[0].connecting && s.connections[0].connected && s.target === index, 'trusted HTTPS connection')
      assert.ok(!status().authority)
      const result = await runQuery(query)
      assert.equal(result.total, 20)
      assert.equal(counters.query, 1)
      assert.equal(counters.unexpected, 0)
      await shot('secure')
      check('native HTTPS catalog, schema and twenty hits via loopback proxy to live server')
    })
    report.tls = counters
  } finally {
    delete process.env.SDBP_CERT_PRIMARY
    delete process.env.SDBP_CERT_OTHER
    for (const socket of sockets) socket.destroy()
    await Promise.all(listeners.map(s => new Promise(resolve => s.close(resolve))))
  }
}
