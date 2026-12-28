const http=require('node:http'),fs=require('node:fs')
const path=process.env.SDBP_TEST_PATH
const { orders, properties, search, select } = require('./v8-orders.cjs')
const rows = orders()
const server=http.createServer(async(req,res)=>{
 let data=''
 for await(const part of req)data+=part
 fs.appendFileSync(path+'/requests',req.method+' '+req.url+' '+data+'\n')
 const json=x=>{res.setHeader('Content-Type','application/json');res.end(JSON.stringify(x))}
 const url = new URL(req.url, 'http://127.0.0.1')
 if (url.pathname === '/products/') return json({ version: { distribution: 'opensearch', number: '2.14.0' } })
 if (url.pathname === '/solr/admin/info/system') return json({ mode: 'std', lucene: { 'solr-spec-version': '9.3.0' } })
 if (url.pathname === '/solr/admin/cores') return json({ status: { orders: { name: 'orders' } } })
 if (url.pathname === '/solr/orders/schema') {
   const fields = Object.keys(rows[0]._source).filter(key => key !== 'user')
     .map(name => ({ name, type: ({ amount: 'pdouble', created_at: 'pdate', verified: 'boolean', note: 'text_general' })[name] || 'string' }))
   fields.push({ name: 'id', type: 'string' }, { name: 'user_id', type: 'string' })
   return json({ schema: { uniqueKey: 'id', fields } })
 }
 if (url.pathname === '/solr/orders/select') {
   try { return json(select(rows, url.searchParams)) } catch { res.statusCode = 400; return json({}) }
 }
 if(req.url.startsWith('/offline')){res.statusCode=503;return json({})}
 if(req.url.startsWith('/limited/_cat/indices')){res.statusCode=403;return json({})}
 if(req.url.includes('_cat/indices'))return json(['orders','order-items','refunds','users'].map(index=>({index})))
 if(req.url.endsWith('_mapping'))return json({orders:{mappings:{properties}}})
 if(req.url.includes('_search')){
 if(req.url.includes('refunds')){res.statusCode=403;return json({})}
 try {
   const result = search(req.url.includes('users') ? [] : rows, JSON.parse(data || '{}'))
   return setTimeout(() => json(result), req.url.includes('order-items') ? 5000 : 80)
 } catch {
   res.statusCode = 400
   return json({})
 }
 }
 json({name:'fixture',cluster_name:'fixture',version:{number:'8.6.1'}})
})
server.listen(0,'127.0.0.1',()=>fs.writeFileSync(path+'/port',String(server.address().port)))
