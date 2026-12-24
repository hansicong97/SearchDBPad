use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Inspect {
    Info,
    Health,
    Resources,
    Mapping,
    Settings,
    Shards,
    Nodes,
    Aliases,
    Templates,
    Template,
    LegacyTemplate,
    Schema,
    Tasks,
    Task,
}
impl Inspect {
    pub fn label(self) -> &'static str {
        use Inspect::*;
        match self {
            Info => "服务信息",
            Health => "集群健康",
            Resources => "资源详情",
            Mapping => "映射",
            Settings => "设置",
            Shards => "分片",
            Nodes => "节点",
            Aliases => "别名",
            Templates => "模板",
            Template => "查看模板",
            LegacyTemplate => "查看旧版模板",
            Schema => "字段结构",
            Tasks => "服务端任务",
            Task => "任务状态",
        }
    }
    pub fn needs_resource(self) -> bool {
        matches!(
            self,
            Self::Mapping | Self::Settings | Self::Shards | Self::Schema
        )
    }
    pub fn needs_name(self) -> bool {
        matches!(self, Self::Template | Self::LegacyTemplate | Self::Task)
    }
    pub fn solr(self) -> bool {
        matches!(self, Self::Info | Self::Resources | Self::Schema)
    }
}

pub(super) fn select(v: &Value, names: &[&str]) -> Value {
    let mut out = json!({});
    for name in names {
        if let Some(f) = v.get(*name) {
            out[*name] = f.clone();
        }
    }
    out
}

impl Session {
    pub async fn inspect(&self, id: &str, action: Inspect, target: &str, name: &str) -> Reply {
        use Inspect::*;
        let s = self.desk(id)?;
        if action.needs_resource() {
            s.resource(target)?;
        }
        if s.solr() && !action.solr() {
            return Err(unsupported());
        }
        let read = |path: String| {
            let req = s.get(&path);
            s.send(req, Op::Capabilities)
        };
        let out=match action{
            Info if s.solr()=>{
                let r=read("/admin/info/system?wt=json".into()).await?;
                json!({"mode":r["mode"],"lucene":select(&r["lucene"],&["solr-spec-version","lucene-spec-version"])})
            }
            Info=>select(&read("/".into()).await?,&["name","cluster_name","cluster_uuid","version"]),
            Health=>read("/_cluster/health".into()).await?,
            Resources if s.kind=="collection"=>json!({"collections":s.resources().await?}),
            Resources if s.solr()=>{
                let r=read("/admin/cores?action=STATUS&indexInfo=true&wt=json".into()).await?;
                let mut rows=vec![];
                for (name,entry) in r["status"].as_object().ok_or_else(malformed)? {
                    rows.push(json!({"name":name,"startTime":entry["startTime"],"index":select(&entry["index"],&["numDocs","maxDoc","deletedDocs","version","size"])}));
                }
                rows.into()
            }
            Resources=>read("/_cat/indices?format=json&bytes=b&h=health,status,index,uuid,pri,rep,docs.count,docs.deleted,store.size,pri.store.size&s=index".into()).await?,
            Mapping=>read(format!("/{target}/_mapping")).await?,
            Settings=>read(format!("/{target}/_settings")).await?,
            Schema=>s.schema(target).await?["payload"].take(),
            Nodes=>read("/_cat/nodes?format=json&h=id,name,role,master,cpu,heap.percent,ram.percent,disk.avail".into()).await?,
            Shards=>read(format!("/_cat/shards/{target}?format=json&bytes=b&h=index,shard,prirep,state,docs,store,node,unassigned.reason")).await?,
            Aliases=>read("/_cat/aliases?format=json&h=alias,index,filter,routing.index,routing.search".into()).await?,
            Templates=>{
                let mut result=json!({"legacy":read("/_template".into()).await?});
                if s.modern(){result["composable"]=read("/_index_template".into()).await?["index_templates"].take();}
                result
            }
            Template|LegacyTemplate=>{
                s.resource(name)?;
                if action==Template && !s.modern(){return Err(unsupported())}
                if action==LegacyTemplate{read(format!("/_template/{name}")).await?[name].take()}
                else{read(format!("/_index_template/{name}")).await?["index_templates"][0]["index_template"].take()}
            }
            Task=>{
                validate_task(name)?;
                tasks::status(&read(format!("/_tasks/{name}")).await?)
            }
            Tasks=>{
                let r=read("/_tasks?detailed=true&group_by=none&actions=*reindex,*byquery".into()).await?;
                let mut rows=vec![];
                for t in r["tasks"].as_array().ok_or_else(malformed)?{
                    let Some(node)=t["node"].as_str() else {continue};
                    let Some(id)=t["id"].as_u64() else {continue};
                    let task=format!("{node}:{id}");
                    validate_task(&task)?;
                    rows.push(json!({"task":task,"status":tasks::summary(t)}));
                }
                rows.into()
            }
        };
        self.current(&s, out)
    }
}
