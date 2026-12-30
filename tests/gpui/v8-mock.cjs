const http=require('node:http'),fs=require('node:fs')
const path=process.env.SDBP_TEST_PATH
const { orders, properties, search, select } = require('./v8-orders.cjs')
const rows = orders()
// Explicitly selected window checks. These responses never need a real
// engine, a user's profile or any management/write capability.
const scenario = process.env.SDBP_BROWSE_SCENARIO
let sequence = 0
const server=http.createServer(async(req,res)=>{
 let data=''
 for await(const part of req)data+=part
 fs.appendFileSync(path+'/requests',req.method+' '+req.url+' '+data+'\n')
 const json=x=>{res.setHeader('Content-Type','application/json');res.end(JSON.stringify(x))}
 const url = new URL(req.url, 'http://127.0.0.1')
 if (url.pathname === '/products/') return json({ version: { distribution: 'opensearch', number: '2.14.0' } })
 if (url.pathname === '/solr/admin/info/system') return json({ mode: 'std', lucene: { 'solr-spec-version': scenario === 'solr8' ? '8.11.3' : '9.3.0' } })
 if (url.pathname === '/solr/admin/cores') return json({ status: { orders: { name: 'orders' } } })
 if (req.method === 'GET' && url.pathname === '/solr/orders/get') {
   const doc = select(rows, new URLSearchParams({ q: '*:*', rows: 50 })).response.docs
     .find(d => d.id === url.searchParams.get('id'))
   return json({ doc: doc ? { ...doc, _version_: 13 } : null })
 }
 if (url.pathname === '/solr/orders/schema') {
   const fields = Object.keys(rows[0]._source).filter(key => key !== 'user')
     .map(name => ({ name, type: ({ amount: 'pdouble', created_at: 'pdate', verified: 'boolean', note: 'text_general' })[name] || 'string' }))
   fields.push({ name: 'id', type: 'string' }, { name: 'user_id', type: 'string' })
   const schema = { schema: { uniqueKey: 'id', fields } }
   if (scenario === 'late-schema') return setTimeout(() => json(schema), 1700)
   return json(schema)
 }
 if (url.pathname === '/solr/orders/select') {
   try {
     const result = select(rows, url.searchParams)
     if (scenario === 'solr-lower') result.response.numFoundExact = false
     if (scenario === 'solr-partial') {
       result.response.numFoundExact = true
       result.responseHeader.partialResults = true
     }
     if (scenario === 'solr-omitted') {
       result.response = { numFound: 0, docs: [], numFoundExact: true }
       result.responseHeader.partialResults = 'omitted'
     }
     return json(result)
   } catch { res.statusCode = 400; return json({}) }
 }
 if(req.url.startsWith('/offline')){res.statusCode=503;return json({})}
 if(req.url.startsWith('/limited/_cat/indices')){res.statusCode=403;return json({})}
 if(req.url.includes('_cat/indices'))return json(['orders','order-items','refunds','users'].map(index=>({index})))
 if(req.url.endsWith('_mapping')){
   const schema = {orders:{mappings:{properties}}}
   // Return the mapping between the first and second captures even with the
   // focus and redraw waits before entering the filter.
   if (scenario === 'late-mapping') return setTimeout(() => json(schema), 5000)
   return json(schema)
 }
 if(req.url.includes('_search')){
 if(req.url.includes('refunds')){res.statusCode=403;return json({})}
 try {
   const body = JSON.parse(data || '{}')
   const result = search(req.url.includes('users') ? [] : rows, body)
   if (body.track_total_hits === false) delete result.hits.total
   // Explicit read-only response shapes for the independent-query checks.
   if (body.profile === true) result.profile = { shards: [{ id: 'fixture', searches: [] }] }
   if (body.suggest?.spell) result.suggest = { spell: [{ text: 'failed', offset: 0, length: 6, options: [] }] }
   if (body.search_after?.[0] === 1000 && body.sort?.[0]?.amount === 'asc') {
     result.hits.hits = result.hits.hits.filter(hit => hit._source.amount > 1000)
   }
   sequence++
   if (scenario === 'panel-denied' && req.url.includes('order-items')) {
     return setTimeout(() => {
       res.statusCode = 403
       json({ error: 'fixture-private-do-not-show' })
     }, 3500)
   }
   if (scenario === 'queue-denied' && sequence === 1) {
     return setTimeout(() => {
       res.statusCode = 401
       json({ error: 'fixture-private-do-not-show' })
     }, 2200)
   }
   if (scenario === 'second-missing' && sequence === 2) {
     res.statusCode = 404
     return json({ error: 'fixture-private-do-not-show' })
   }
   if ((scenario === 'third-timeout' && sequence === 3) ||
       (scenario === 'first-timeout' && sequence === 1)) result.timed_out = true
   if (scenario === 'early') result.terminated_early = true
   if (scenario === 'shard-failure') result._shards = { failed: 1 }
   if (scenario === 'second-denied' && sequence === 2) {
     res.statusCode = 403
     return json({ error: 'fixture-private-do-not-show' })
   }
   if (scenario === 'overflow' && body.from > 0) result.hits = { hits: [], total: { relation: 'eq', value: 0 } }
   if (scenario === 'empty-stats') {
     result.hits = { hits: [], total: { relation: 'eq', value: 0 } }
     result.aggregations = { statuses: { buckets: [] } }
   }
   if (scenario === 'missing-source') {
     for (const hit of result.hits.hits) {
       hit.fields = { order_state: [hit._source.status] }
       delete hit._source
     }
   }
   const slow = req.url.includes('order-items') || (scenario === 'slow' && sequence === 2)
   return setTimeout(() => json(result), slow ? 5000 : 80)
 } catch {
   res.statusCode = 400
   return json({})
 }
 }
 json({name:'fixture',cluster_name:'fixture',version:{number:'8.6.1'}})
})
server.listen(0,'127.0.0.1',()=>fs.writeFileSync(path+'/port',String(server.address().port)))
