const http=require('node:http'),fs=require('node:fs')
const path=process.env.SDBP_TEST_PATH
const server=http.createServer(async(req,res)=>{
 let data=''
 for await(const part of req)data+=part
 fs.appendFileSync(path+'/requests',req.method+' '+req.url+' '+data+'\n')
 const json=x=>{res.setHeader('Content-Type','application/json');res.end(JSON.stringify(x))}
 if(req.url.includes('_cat/indices'))return json(['orders','order-items','refunds','users'].map(index=>({index})))
 if(req.url.endsWith('_mapping'))return json({orders:{mappings:{properties:{status:{type:'keyword'},amount:{type:'double'},city:{type:'keyword'}}}}})
 if(req.url.includes('_search')){
 const rows=Array.from({length:50},(_,i)=>({_index:'orders',_id:'ORD-'+(20716-i),_source:{status:['paid','failed','pending'][i%3],amount:329+i,city:['上海','杭州','北京'][i%3],channel:'web',created_at:'2026-12-24 16:46:32',reason:i%3===1?'timeout':null,user:{id:'U-'+(1024+i)}}}))
 if(req.url.includes('refunds')){res.statusCode=403;return json({})}
 const hits=req.url.includes('users')?[]:data.includes('failed')?rows.filter(x=>x._source.status==='failed').reverse():rows
 return setTimeout(()=>json({took:6,hits:{total:{value:hits.length,relation:'eq'},hits}}),req.url.includes('order-items')?5000:80)
 }
 json({name:'fixture',cluster_name:'fixture',version:{number:'8.6.1'}})
})
server.listen(0,'127.0.0.1',()=>fs.writeFileSync(path+'/port',String(server.address().port)))