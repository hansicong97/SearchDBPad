// Small deterministic model for exercising the native browse UI over loopback.
// Fail on an unsupported clause, never infer a match by scanning request text.
const properties = {
  status: { type: 'keyword' }, amount: { type: 'double' }, city: { type: 'keyword' },
  channel: { type: 'keyword' }, created_at: { type: 'date' }, reason: { type: 'keyword' },
  user: { properties: { id: { type: 'keyword' } } }, verified: { type: 'boolean' }, note: { type: 'text' }
}
function orders(now = Date.now()) {
  return Array.from({ length: 50 }, (_, i) => ({
    _index: 'orders', _id: 'ORD-' + (20716 - i),
    _source: {
      status: ['paid', 'failed', 'pending'][i % 3], amount: 329 + i,
      city: ['上海', '杭州', '北京'][i % 3], channel: i % 2 ? 'app' : 'web',
      created_at: new Date(now - i * 1800000).toISOString().replace(/\.\d+Z$/, 'Z'),
      reason: i % 3 === 1 ? 'timeout' : null, user: { id: 'U-' + (1024 + i) },
      verified: i % 2 === 0, note: i % 3 === 1 ? '支付请求超时。\n请核对订单与支付状态。' : '订单状态已更新。'
    }
  }))
}
const field = (hit, key) => key === '_id' ? hit._id : key.split('.').reduce((a, k) =>
  a && Object.hasOwn(a, k) ? a[k] : undefined, hit._source)
const many = (value) => Array.isArray(value) ? value : [value]
function matches(hit, predicate) {
  if (!predicate || predicate.match_all) return true
  if (predicate.bool) {
    const { must = [], filter = [], must_not = [], should = [], minimum_should_match } = predicate.bool
    const required = [...many(must), ...many(filter)]
    const min = minimum_should_match ?? (required.length === 0 && many(should).length ? 1 : 0)
    return required.every(q => matches(hit, q)) && !many(must_not).some(q => matches(hit, q)) &&
      many(should).filter(q => matches(hit, q)).length >= min
  }
  if (predicate.exists) return field(hit, predicate.exists.field) != null
  const [op, args] = Object.entries(predicate)[0]
  const [key, target] = Object.entries(args)[0]
  const actual = field(hit, key)
  if (op === 'term') return actual === target
  if (op === 'match') return String(actual).includes(target)
  if (op !== 'range') throw Error('Unsupported fixture query')
  const normalize = value => properties[key]?.type === 'date' ? Date.parse(value) : value
  return actual != null && Object.entries(target).every(([name, value]) => {
    const a = normalize(actual), b = normalize(value)
    return ({ gte: a >= b, gt: a > b, lte: a <= b, lt: a < b })[name] === true
  })
}
function search(rows, { query, sort, from = 0, size = 10 }) {
  const list = rows.filter(row => matches(row, query))
  if (sort?.length) {
    const [key, order] = Object.entries(sort[0])[0]
    list.sort((a, b) => {
      const one = field(a, key), two = field(b, key)
      if (one == null || two == null) return Number(one == null) - Number(two == null)
      return (one < two ? -1 : one > two ? 1 : 0) * (order === 'desc' ? -1 : 1)
    })
  }
  return { took: 6, hits: { total: { value: list.length, relation: 'eq' }, hits: list.slice(from, from + size) } }
}
// A deliberately small Solr fixture. Only exercise the q, fq, sort and
// paging conventions used in the native window scenarios.
function solrPredicate (text) {
  if (text === '*:*') return () => true
  const groups = text.split(' OR ').map(group => {
    if (group.startsWith('(') && group.endsWith(')')) group = group.slice(1, -1)
    return group.split(' AND ').map(term => {
      const pair = /^(status|channel|city|reason):([\p{L}\p{N}_]+)$/u.exec(term)
      if (!pair) throw Error('Unsupported Solr fixture query')
      return hit => field(hit, pair[1]) === pair[2]
    })
  })
  return hit => groups.some(group => group.every(matches => matches(hit)))
}
function select (rows, params) {
  const must = [params.get('q'), ...params.getAll('fq')].filter(Boolean).map(solrPredicate)
  const order = params.get('sort')?.match(/^(\w+) (asc|desc)$/)
  if (params.has('sort') && !order) throw Error('Unsupported Solr sort')
  const { hits } = search(rows.filter(row => must.every(matches => matches(row))), {
    sort: order && [{ [order[1]]: order[2] }],
    size: Number(params.get('rows') || '10'), from: Number(params.get('start') || '0')
  })
  const docs = hits.hits.map(({ _id, _source: { user, ...fields } }) => ({
    id: _id, ...fields, user_id: user.id
  }))
  return { responseHeader: { status: 0, QTime: 6 }, response: { numFound: hits.total.value, docs } }
}
module.exports = { orders, properties, search, select }
