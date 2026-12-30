// Opt-in real Windows UI acceptance. Uses only synthetic data and the PID-bound
// driver. node tests/gpui/v102-browse.cjs [novice mixed ...] after a release build.
// Review the PNGs for layout/focus. Optional offline text checks: v102-screen.cjs.
'use strict'
const assert = require('node:assert/strict')
const { spawnSync } = require('node:child_process')
const { createHash, randomUUID } = require('node:crypto')
const { existsSync, readFileSync, writeFileSync } = require('node:fs')
const { join, resolve, dirname, basename } = require('node:path')
const { orders, search, select } = require('./v8-orders.cjs')

const root = resolve(__dirname, '..', '..')
const scratch = join(root, '.orca')
const bin = join(scratch, 'windows', 'out', 'release')
const exe = join(bin, 'searchdbpad-gpui.exe')
const hash = file => createHash('sha256').update(readFileSync(file)).digest('hex')
const esRoot = '85,185;catalog:es'
const es = esRoot + ';100,251;wait400'
const solrRoot = '85,326;catalog:solr'
const solr = solrRoot + ';85,358;wait400;orders'
// Let GPUI paint the expanded form and register its new text input before
// posting WM_CHAR. Otherwise the previous connection search can get the text.
const field = '560,103;wait350;326,180;wait300;=status;key13;589,183;=failed;key13'
const filtered = es + ';' + field
const independent = ';key27;565,100;729,103;advanced;404,297;key35;'
const draft = filtered + ';erase6;=paid;key13;failure;erase4;=pending;key27;dirty'
const two = filtered + ';766,182;=channel;key13;613,216;=app;key13;and;298,216;or'
const dirtyCell = filtered + ';erase6;=paid;key27;560,103;draft;r804,239;menu'
const exact = '1335,20;859,529;exact;957,705;' + solr
const timeout = { scenario: 'third-timeout' }
const dark = { theme: 'dark' }
const cases = []
function scenario (name, steps, queries, options = {}) {
  cases.push({ name, steps, queries, theme: 'light', width: 1366, scenario: 'normal', ...options })
}

// Each word is one and only one permitted business request, including errors
// and cancelled requests. Captures are named to make manual review repeatable.
scenario('novice', 'home;195,63;=http://127.0.0.1:{port};525,327;=Demo;452,531;test;884,562;' +
  'wait550;connected;100,251;wait400;orders;' + field + ';filtered;303,298;detail;key27;1304,140;reset',
'all failed all', { empty: true })
scenario('opensearch', '85,218;catalog:os;87,282;wait400;all;' + field + ';filtered;299,301;details;key27;1304,140;allagain',
  'all failed all', { ...dark, openSearch: true })
scenario('cross', filtered.replace('=status;key13', 'field-focus;=status;key13;chosen') +
  ';failed;100,348;catalog:os;other;103,320;opened;105,222;back', 'all failed os')
// Keep the edit on the first connection while searching the tree, cancelling
// a new connection and opening the same resource on the two other engines.
scenario('tree', filtered + ';erase6;=paid;key27;draft;560,103;fold;80,103;=orders;query;erase6;reset;' +
  '86,184;collapsed;86,184;expanded;196,62;create;key27;cancel;100,348;catalog:os;other;103,320;opened;' +
  '87,492;catalog:solr;third;95,395;collection;105,222;back;560,141;reopened', 'all failed os solr')
scenario('four', es + ';405,102;wait350;332,181;wait300;=status;key13;545,180;=failed;key13;filtered;646,182;=channel;key13;' +
  '574,217;=app;key27;two;674,181;=status;key13;574,253;=paid;key27;298,253;three;674,181;=channel;key13;' +
  '574,290;=web;key27;four;565,328;applied;408,102;folded;408,102;reopened', 'all failed four', { width: 800 })
scenario('narrow', es + ';orders;405,102;wait350;332,181;wait300;=status;key13;545,180;=failed;key13;filtered;299,300;detail;' +
  'key27;555,182;erase6;=paid;key27;pending;408,102;folded;730,142;confirm;key27;retained;412,103;reopened',
'all failed', { width: 800, ...dark })
scenario('mixed', two + ';609,253;union;781,181;=amount;key13;551,255;ops;521,353;=368;key13;mixed;' +
  '851,181;removed;key27;1314,291;undone', 'all failed and or mixed')
scenario('relation', two + ';569,101;folded;285,102;refreshed;571,103;again;609,253;union',
  'all failed and and or')
scenario('keyboard', filtered + ';766,182;=channel;key13;613,216;=app;key13;and;260,216;key9;focus;key32;selected;609,253;union',
  'all failed and or')
// Use the nested user object, so activation opens JSON rather than copying a value.
scenario('detail-key', es + ';299,244;detail;key9;fields;key9;json;' + 'key9;'.repeat(8) +
  'object;key13;raw;key27;table', 'all')
scenario('exit', filtered + ';erase6;=paid;key27;560,103;fold;request-close;prompt;key27;back;560,103;reopened;' +
  '485,61;close;key27;cancel', 'all failed')
scenario('late-mapping', filtered + ';first;wait2100;late;485,61;closed', 'all failed', { scenario: 'late-mapping' })
scenario('late-schema', solrRoot + ';85,358;early;wait2000;late;297,245;detail;1255,172;loading;wait2100;document;' +
  'key27;1340,727;compare;1282,110;pin;key27;560,103;324,185;=status:failed;key13;second;1340,727;rank',
  'solr qfailed', { ...dark, scenario: 'late-schema', reads: ['/solr/orders/get?id=ORD-20715&fl=*%2C_version_&wt=json'] })
scenario('es-manage', filtered + ';erase6;=paid;key13;failed;1299,102;resources;57,434;doc;key27;back',
  'all failed paid', { ...timeout, reads: ['/_cat/indices?format=json&bytes=b&h=health,status,index,uuid,pri,rep,docs.count,docs.deleted,store.size,pri.store.size&s=index'] })
scenario('running', filtered + ';running;erase6;=paid;key13;busy;wait4200;settled;key13;applied', 'all failed paid',
  { scenario: 'slow' })
scenario('close-queue', esRoot + ';98,219;waiting;97,250;queued;641,61;closed;wait4600;settled', 'items')
scenario('count', filtered + ';key27;565,100;729,103;advanced;404,297;erase2;=0;edited;285,102;count;' +
  '419,297;key35;=,"track_total_hits":false;untracked;285,103;nohits', 'all failed count untracked')
scenario('extras', filtered + independent + 'erase2;=0,"profile":true,"suggest":{"spell":{"text":"failed","term":{"field":"status"}}};' +
  'edited;285,102;extras;808,598;raw', 'all failed extras')
scenario('after', filtered + independent + '=,"sort":[{"amount":"asc"}],"search_after":[1000];edited;285,102;end',
  'all failed after')
scenario('collapse', filtered.replace('=failed', '=FAILED') + independent + '=,"collapse":{"field":"channel"};edited;285,102;end',
  'all upper collapse')
scenario('rows', exact + ';706,102;copied;402,252;erase2;=0;edited;285,102;count', 'exact rows', dark)
scenario('validation', filtered + ';766,182;608,254;error;564,103;fold;564,103;open;1319,292;undo;' +
  '660,181;erase6;=FAILED;key13;empty;1304,140;clear', 'all failed upper all')
scenario('sort', filtered + ';erase6;=paid;key27;706,292;asc;706,292;desc;706,292;off;567,100;fold;729,103;advanced',
  'all failed asc desc failed')
scenario('shortcut', dirtyCell + ';901,398;ask;895,292;cancel;560,102;retained;560,102;r804,239;915,398;' +
  '908,261;replaced;560,102;r804,239;menu2;903,428;excluded', 'all failed web notweb')
scenario('append', dirtyCell + ';908,457;appended;key27;629,251;applied', 'all failed paidweb')
scenario('date', es + ';560,103;326,180;=created_at;key13;date;569,179;calendar;erase19;=2001-01-01 00:00:00;' +
  '852,254;erase19;=2001-01-02 23:59:59;edited;key13;confirmed;574,220;applied', 'all date')
scenario('date-invalid', es + ';560,103;326,180;=created_at;key13;date;569,179;calendar;erase19;=2001-02-30 00:00:00;' +
  'key13;invalid;key27;cancel;567,103;fold;566,103;reopened', 'all')
scenario('paging', es + ';1178,725;1232,624;twenty;1291,726;next;796,440;first', 'all page second page',
  { ...dark, scenario: 'overflow' })
scenario('queue', esRoot + ';98,219;waiting;97,250;queued;560,102;324,180;=status;key13;586,181;=failed;draft;' +
  'wait2300;settled;key13;applied', 'items all failed')
scenario('stop', es + ';285,103;pending;key27;cancel;284,103;rerun;wait4200;late', 'all all all', { ...dark, scenario: 'slow' })
scenario('retry', draft + ';286,102;retry', 'all failed paid paid', timeout)
scenario('apply', draft + ';578,219;applied', 'all failed paid pending', timeout)
scenario('previous', draft + ';717,553;previous;1303,140;confirm;key27;cancelled;1303,140;1310,65;cleared',
  'all failed paid failed all', { ...dark, ...timeout })
scenario('local', filtered + ';413,298;key113;=local;1327,689;saved;1349,528;300,299;details;' +
  '570,181;erase6;=paid;key13;timedout;716,532;restored;412,298;key113;f2', 'all failed paid failed', timeout)
scenario('first', es + ';failure;286,103;retried', 'all all', { width: 1024, ...dark, scenario: 'first-timeout' })
scenario('denied', es + ';orders;' + field + ';denied;282,103;again;485,61;closed', 'all failed', { scenario: 'second-denied' })
scenario('queue-denied', esRoot + ';98,219;waiting;97,250;queued;wait2550;denied;285,103;blocked', 'items',
  { scenario: 'queue-denied' })
scenario('panel-denied', es + ';1338,727;panel;1289,110;pin;key27;' + field + ';filtered;100,219;second;411,61;back;' +
  '1339,726;compare;wait3200;revoked;282,103;749,436;settings;926,531;wait500;connected;100,250;new',
  'all failed items all', { scenario: 'panel-denied', handshakes: [0, 3] })
scenario('temp-denied', 'home;195,63;=http://127.0.0.1:{port};525,327;=Demo;452,531;test;792,561;wait650;connected;' +
  '100,251;wait400;orders;' + field + ';denied;485,61;closed;99,185;tree;key27;back;1310,102;toolbar;925,532;' +
  'wait450;again;100,250;new', 'all failed all', { empty: true, scenario: 'second-denied', handshakes: [0, 0, 2] })
scenario('draft-denied', filtered + ';erase6;=paid;key27;560,103;fold;100,219;411,61;back;wait3500;revoked;485,61;' +
  'close;key27;keep;749,437;settings;924,531;prompt;key27;retained;485,61;confirm;key27;cancel;749,437;924,531;' +
  '917,530;wait500;connected;100,251;new', 'all failed items all', { ...dark, scenario: 'panel-denied', handshakes: [0, 3] })
scenario('narrow-denied', es + ';405,102;wait350;332,181;wait300;=status;key13;545,180;=failed;key13;revoked;485,61;closed;755,104;reconnect',
  'all failed', { width: 800, scenario: 'second-denied', handshakes: [0] })
// A delayed 403 belongs only to the background ES connection. The foreground
// OpenSearch table must survive it and still support an explicit refresh.
scenario('bar-denied', filtered + ';failed;100,219;pending;100,348;catalog:os;other;103,320;opened;wait3300;revoked;' +
  '286,141;refreshed;101,18;blocked;285,141;guard;348,18;back', 'all failed items os os',
  { scenario: 'panel-denied', handshakes: [0] })
scenario('gone', filtered + ';gone;284,102;blocked;98,250;reopened', 'all failed all', { scenario: 'second-missing' })
scenario('stats', es + ';stats;810,471;raw', 'all', { scenario: 'empty-stats' })
scenario('missing', es + ';303,245;missing;1009,206;raw', 'all', { scenario: 'missing-source' })
scenario('shard', es + ';failure;847,478;code', 'all', { scenario: 'shard-failure' })
scenario('early', es + ';orders;298,278;detail;412,243;key113;f2;r412,243;menu', 'all', { scenario: 'early' })
scenario('history', es + ';partial;706,102;copied;531,103;off;252,316;on;key27;back;285,102;result;531,103;' +
  '299,424;history', 'all all', { scenario: 'early' })
scenario('solr-partial', solr + ';299,270;detail;key27;300,105;rerun', 'solr solr', { scenario: 'solr-partial' })
scenario('solr-omitted', solr + ';286,103;rerun', 'solr solr', { scenario: 'solr-omitted', ...dark })
scenario('solr8', exact, 'solr', { scenario: 'solr8' })
scenario('solr-blanks', solr + ';560,103;318,180;=*:*;q;548,181;=status:failed;key13;=channel:app;584,297;and;' +
  '573,207;key35;key13;blank;484,61;closed', 'solr plainfq')
scenario('solr-exact', exact + ';1335,20;755,526;955,703;282,103;existing;706,102;copied;284,102;raw',
  'exact exact solr')
scenario('solr-count', '1335,20;940,532;519,594;erase5;=0;invalid;957,705;blocked;erase1;=37;valid;' +
  'move410,517;away;move957,705;hover;957,705;' +
  solr + ';1335,20;review;420,701;957,705;281,101;existing;486,63;85,358;new', 'custom custom solr')
// Let the first layout and the expanded filter both paint. A header occupies
// the same coordinates as fq while the panel is still closed.
scenario('solr-logic', '1335,20;940,532;pref;957,705;' + solr + ';wait450;560,103;wait550;form;551,181;=status:failed;key13;' +
  '=channel:app;draft;584,297;and;343,267;580,298;union;319,194;=status:paid;key13;paid;' +
  '562,205;erase11;mismatch;582,297;invalid', 'fast fq either constrained', { scenario: 'solr-lower' })

const status = value => ({ term: { status: value } })
const failed = status('failed')
const app = { term: { channel: 'app' } }
const web = { term: { channel: 'web' } }
const all = { match_all: {} }
const must = (...must) => ({ bool: { must } })
const or = (...should) => ({ bool: { should, minimum_should_match: 1 } })
const body = (query, size = 50, from = 0) => ({ query, size, from })
const sorted = amount => ({ ...body(failed), sort: [{ amount }] })
const utc = local => new Date(local).toISOString().replace('.000Z', 'Z')
const dsl = {
  all: body(all), os: body(all), items: body(all), page: body(all, 20), second: body(all, 20, 20),
  failed: body(failed), pending: body(status('pending')), paid: body(status('paid')), upper: body(status('FAILED')),
  web: body(web), notweb: body({ bool: { must_not: web } }), paidweb: body(must(status('paid'), web)),
  count: body(failed, 0), untracked: { ...body(failed, 0), track_total_hits: false },
  extras: { ...body(failed, 0), profile: true, suggest: { spell: { text: 'failed', term: { field: 'status' } } } },
  after: { ...sorted('asc'), search_after: [1000] },
  collapse: { ...body(status('FAILED')), collapse: { field: 'channel' } },
  date: body({ range: { created_at: { gte: utc('2001-01-01T00:00:00'), lte: utc('2001-01-02T23:59:59') } } }),
  asc: sorted('asc'), desc: sorted('desc'), and: body(must(failed, app)), or: body(or(failed, app)),
  mixed: body(or(failed, must(app, { range: { amount: { gt: 368 } } }))),
  four: body(or(must(failed, app), must(status('paid'), web)))
}
function params (threshold, filters = [], q = '*:*', rows = 50) {
  const p = new URLSearchParams({ wt: 'json' })
  for (const filter of filters) p.append('fq', filter)
  p.set('q', q)
  p.set('rows', rows)
  p.set('start', '0')
  if (threshold) p.set('minExactCount', threshold)
  return p
}
const either = ['status:failed OR channel:app']
const selectParams = {
  qfailed: params(undefined, [], 'status:failed'), plainfq: params(undefined, ['status:failed', 'channel:app']),
  rows: params(undefined, [], '*:*', 0),
  solr: params(), exact: params(2147483647), custom: params(37), fast: params(10000),
  fq: params(10000, ['status:failed', 'channel:app']), either: params(10000, either),
  constrained: params(10000, either, 'status:paid')
}
const totals = { failed: 17, pending: 16, paid: 17, upper: 0, asc: 17, desc: 17, and: 9, or: 33, mixed: 20,
  web: 25, notweb: 25, paidweb: 9, four: 18,
  date: 0, extras: 17, after: 17, collapse: 0,
  qfailed: 17, plainfq: 9, fq: 9, either: 33, constrained: 8, count: 17, untracked: 17 }
const metadata = new Set(['/', '/_cat/indices?format=json&h=index', '/orders/_mapping', '/order-items/_mapping',
  '/products/', '/products/_cat/indices?format=json&h=index', '/products/orders/_mapping',
  '/solr/admin/info/system?wt=json', '/solr/admin/cores?action=STATUS&indexInfo=false&wt=json', '/solr/orders/schema?wt=json'])
function verify (test, log) {
  const expected = test.queries.split(' ')
  const rows = orders(0)
  const matched = []
  const reads = []
  const handshakes = []
  for (const line of log.trim().split(/\r?\n/)) {
    const [, method, path, data] = /^(\w+) (\S+)\s*(.*)$/.exec(line)
    if (method === 'GET' && path === '/') handshakes.push(matched.length)
    if (method === 'GET' && !data && metadata.has(path)) continue
    if (method === 'GET' && !data && test.reads?.includes(path)) {
      reads.push(path)
      continue
    }
    const key = expected[matched.length]
    assert.ok(key, 'Unexpected request ' + line)
    let count
    if (Object.hasOwn(selectParams, key)) {
      assert.equal(method, 'GET')
      assert.equal(data, '')
      const [endpoint, query] = path.split('?')
      assert.equal(endpoint, '/solr/orders/select')
      const params = new URLSearchParams(query)
      assert.deepEqual([...params], [...selectParams[key]])
      count = select(rows, params).response.numFound
    } else {
      assert.equal(method, 'POST')
      const base = test.openSearch || key === 'os' ? '/products' : ''
      assert.equal(path, base + (key === 'items' ? '/order-items' : '/orders') + '/_search')
      const input = JSON.parse(data)
      assert.deepEqual(input, dsl[key])
      count = search(rows, input).hits.total.value
    }
    // These are query matches before any simulated server error or override.
    assert.equal(count, totals[key] ?? 50)
    matched.push(count)
  }
  assert.equal(matched.length, expected.length, 'Missing request')
  assert.deepEqual(reads, test.reads || [], 'Unexpected document or catalog read')
  if (test.handshakes) assert.deepEqual(handshakes, test.handshakes, 'Unexpected reconnection')
  return matched
}

function main () {
  assert.equal(process.platform, 'win32')
  const names = process.argv.slice(2)
  const selected = names.length ? cases.filter(test => names.includes(test.name)) : cases
  assert.equal(selected.length, names.length || cases.length, 'Unknown or duplicate case')
  const receipt = JSON.parse(readFileSync(join(scratch, 'windows', 'build.json'), 'utf8').replace(/^\uFEFF/, ''))
  assert.equal(receipt.version, '1.0.2')
  assert.equal(receipt.sha256, hash(exe))
  assert.ok(existsSync(join(bin, 'examples', 'v8-fixture.exe')), 'Build the v8-fixture example first')
  const manifest = join(scratch, 'v102-windows-' + randomUUID() + '.json')
  const results = []
  console.log(manifest)
  for (const test of selected) {
    const { name, width, theme, scenario, steps } = test
    assert.equal(hash(exe), receipt.sha256, 'Build changed during acceptance')
    const p = spawnSync('pwsh', ['-NoProfile', '-File', join(__dirname, 'v8-window.ps1'), '-IsolatedOutput',
      '-Width', String(width), '-Theme', theme, '-Scenario', scenario, '-Steps', steps, ...(test.empty ? ['-Empty'] : [])],
    { cwd: root, encoding: 'utf8', windowsHide: true })
    if (p.error) throw p.error
    assert.equal(p.status, 0, name + '\n' + p.stdout + p.stderr)
    const dir = /^V8 evidence (.+)$/m.exec(p.stdout)?.[1]
    assert.ok(dir && dirname(dir) === scratch && /^v8-[a-f0-9]{32}-evidence$/.test(basename(dir)))
    console.log(name, dir)
    const prefix = join(dir, 'v8-' + theme + '-' + width + '-')
    const matched = verify(test, readFileSync(prefix + 'requests.log', 'utf8'))
    const shots = steps.split(';').filter(v => /^[a-z][\w-]*$/.test(v) && v !== 'request-close' && !/^(key|erase|wait)\d+$/.test(v))
    for (const shot of shots) {
      const png = readFileSync(prefix + shot + '.png')
      assert.equal(png.readUInt32BE(16), width)
      assert.equal(png.readUInt32BE(20), 768)
      assert.ok(png.length > 5000)
    }
    results.push({ name, width, theme, scenario, dir, shots, queries: test.queries, matched, reads: test.reads })
    writeFileSync(manifest, JSON.stringify({ ...receipt, planned: selected.length, results }, null, 2) + '\n')
  }
  assert.equal(hash(exe), receipt.sha256)
  console.log('Passed', results.length, 'cases,', results.reduce((sum, x) => sum + x.shots.length, 0), 'screenshots')
}
main()
