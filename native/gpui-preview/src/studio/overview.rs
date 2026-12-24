//! Compact projections of read responses. The complete sanitized response
//! remains available underneath. Actions use the original keys, never clipped
//! table captions or the contents of a later edit to the target control.
use super::*;
const MAX_ROWS: usize = 20_000;
pub(super) const PER_PAGE: usize = 8;

#[derive(Clone)]
pub(super) enum Link {
    Query(String),
    Alias(String, String),
    InspectTemplate(bool, String),
    EditTemplate(bool, String, String),
    Shard(String, u64, String),
}
impl Link {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Query(_) => "新建查询",
            Self::Alias(..) => "移除…",
            Self::InspectTemplate(..) => "查看",
            Self::EditTemplate(..) => "编辑副本",
            Self::Shard(..) => "填入迁移",
        }
    }
}
pub(super) struct Row {
    pub values: Vec<String>,
    pub key: String,
    pub link: Option<Link>,
}
#[derive(Default)]
pub(super) struct Overview {
    pub metrics: Vec<(&'static str, String)>,
    pub columns: &'static [&'static str],
    pub rows: Vec<Row>,
    pub page: usize,
    pub truncated: bool,
}
fn text(v: &Value) -> String {
    match v {
        Value::String(s) if !s.is_empty() => s.chars().take(512).collect(),
        Value::Number(n) => n.to_string(),
        Value::Bool(true) => "是".into(),
        Value::Bool(false) => "否".into(),
        Value::Object(o) => format!("{{ {} 项 }}", o.len()),
        Value::Array(a) => format!("[ {} 项 ]", a.len()),
        _ => "—".into(),
    }
}
fn list(v: &Value) -> String {
    v.as_array()
        .map(|a| a.iter().take(8).map(text).collect::<Vec<_>>().join("、"))
        .unwrap_or_else(|| text(v))
}
fn status(v: &Value) -> String {
    match v.as_str() {
        Some("green") => "健康".into(),
        Some("yellow") => "副本未就绪".into(),
        Some("red") => "主分片异常".into(),
        Some("open") => "已打开".into(),
        Some("close" | "closed") => "已关闭".into(),
        Some("STARTED") => "已启动".into(),
        Some("UNASSIGNED") => "未分配".into(),
        Some("INITIALIZING") => "初始化".into(),
        Some("RELOCATING") => "迁移中".into(),
        _ => text(v),
    }
}
fn bytes(v: &Value) -> String {
    let Ok(n) = text(v).parse::<u64>() else {
        return text(v);
    };
    if n < 1024 {
        format!("{n} B")
    } else if n < 1024 * 1024 {
        format!("{:.1} KiB", n as f64 / 1024.)
    } else if n < 1024 * 1024 * 1024 {
        format!("{:.1} MiB", n as f64 / 1048576.)
    } else {
        format!("{:.2} GiB", n as f64 / 1073741824.)
    }
}

impl Overview {
    fn add(&mut self, values: Vec<String>, link: Option<Link>) {
        if self.rows.len() >= MAX_ROWS {
            self.truncated = true;
            return;
        }
        let key = values.join(" ").to_lowercase();
        self.rows.push(Row { values, key, link })
    }
    fn fields(&mut self, path: &str, props: &Value) {
        let Some(items) = props.as_object() else {
            return;
        };
        for (key, v) in items {
            if self.rows.len() >= MAX_ROWS || path.len() > 2048 {
                self.truncated = true;
                return;
            }
            let name = if path.is_empty() {
                key.clone()
            } else {
                format!("{path}.{key}")
            };
            let kind = if v.get("type").is_some() {
                text(&v["type"])
            } else {
                "object".into()
            };
            self.add(
                vec![name.clone(), kind, text(&v["analyzer"]), text(&v["index"])],
                None,
            );
            self.fields(&name, &v["properties"]);
            self.fields(&name, &v["fields"]);
        }
    }
    fn settings(&mut self, path: &str, settings: &Value) {
        if self.rows.len() >= MAX_ROWS || path.len() > 2048 {
            self.truncated = true;
            return;
        }
        if let Some(items) = settings.as_object() {
            for (key, v) in items {
                self.settings(&format!("{path}.{key}"), v)
            }
        } else {
            self.add(vec![path.to_string(), list(settings)], None)
        }
    }
    pub fn read(action: Inspect, value: &Value, solr: bool, name: &str) -> Option<Self> {
        let mut out = Self::default();
        let rows = value.as_array().map_or(&[][..], Vec::as_slice);
        match action {
            Inspect::Info if solr => {
                out.metrics = vec![
                    ("部署方式", text(&value["mode"])),
                    ("Solr 版本", text(&value["lucene"]["solr-spec-version"])),
                    ("Lucene 版本", text(&value["lucene"]["lucene-spec-version"])),
                ]
            }
            Inspect::Info => {
                out.metrics = vec![
                    ("集群", text(&value["cluster_name"])),
                    ("当前节点", text(&value["name"])),
                    ("服务版本", text(&value["version"]["number"])),
                    ("Lucene 版本", text(&value["version"]["lucene_version"])),
                ]
            }
            Inspect::Health => {
                out.metrics = vec![
                    ("集群状态", status(&value["status"])),
                    ("节点", text(&value["number_of_nodes"])),
                    ("数据节点", text(&value["number_of_data_nodes"])),
                    ("活跃分片", text(&value["active_shards"])),
                    ("未分配", text(&value["unassigned_shards"])),
                    ("迁移中", text(&value["relocating_shards"])),
                ]
            }
            Inspect::Resources if solr => {
                if let Some(names) = value["collections"].as_array() {
                    out.columns = &["集合"];
                    for n in names {
                        out.add(vec![text(n)], Some(Link::Query(text(n))))
                    }
                } else {
                    out.columns = &["核心", "文档", "已删除", "索引大小", "启动时间"];
                    for row in rows {
                        let key = text(&row["name"]);
                        let v = &row["index"];
                        out.add(
                            vec![
                                key.clone(),
                                text(&v["numDocs"]),
                                text(&v["deletedDocs"]),
                                text(&v["size"]),
                                text(&row["startTime"]),
                            ],
                            Some(Link::Query(key)),
                        )
                    }
                }
            }
            Inspect::Resources => {
                out.columns = &["索引", "健康", "状态", "主 / 副", "文档数", "总大小"];
                for row in rows {
                    let name = text(&row["index"]);
                    let open = row["status"] == "open";
                    out.add(
                        vec![
                            name.clone(),
                            status(&row["health"]),
                            status(&row["status"]),
                            format!("{} / {}", text(&row["pri"]), text(&row["rep"])),
                            text(&row["docs.count"]),
                            bytes(&row["store.size"]),
                        ],
                        open.then_some(Link::Query(name)),
                    )
                }
            }
            Inspect::Schema => {
                out.columns = &["字段", "类型"];
                if solr {
                    out.metrics.push(("唯一键", text(&value["uniqueKey"])))
                }
                for row in value["fields"].as_array()? {
                    out.add(vec![text(&row["name"]), text(&row["type"])], None)
                }
            }
            Inspect::Mapping => {
                out.columns = &["字段路径", "类型", "分词器", "索引配置"];
                for index in value.as_object()?.values() {
                    let mapping = &index["mappings"];
                    if mapping.get("properties").is_some() {
                        out.fields("", &mapping["properties"])
                    } else if let Some(types) = mapping.as_object() {
                        for t in types.values() {
                            out.fields("", &t["properties"])
                        }
                    }
                }
            }
            Inspect::Settings => {
                out.columns = &["设置项", "当前值"];
                for index in value.as_object()?.values() {
                    out.settings("index", &index["settings"]["index"])
                }
            }
            Inspect::Nodes => {
                out.columns = &["节点", "角色", "主节点", "CPU %", "堆 %", "可用磁盘"];
                for row in rows {
                    out.add(
                        [
                            "name",
                            "role",
                            "master",
                            "cpu",
                            "heap.percent",
                            "disk.avail",
                        ]
                        .iter()
                        .map(|k| text(&row[*k]))
                        .collect(),
                        None,
                    )
                }
            }
            Inspect::Shards => {
                out.columns = &["节点", "分片", "角色", "状态", "文档数", "大小"];
                for row in rows {
                    let node = text(&row["node"]);
                    let num = text(&row["shard"]);
                    let link = if row["state"] == "STARTED" && row["node"].is_string() {
                        num.parse::<u64>()
                            .ok()
                            .map(|i| Link::Shard(text(&row["index"]), i, node.clone()))
                    } else {
                        None
                    };
                    let role = if row["prirep"] == "p" {
                        "主分片"
                    } else {
                        "副本"
                    };
                    out.add(
                        vec![
                            node,
                            num,
                            role.into(),
                            status(&row["state"]),
                            text(&row["docs"]),
                            bytes(&row["store"]),
                        ],
                        link,
                    )
                }
            }
            Inspect::Aliases => {
                out.columns = &["别名", "索引", "过滤", "写入路由", "查询路由"];
                for row in rows {
                    out.add(
                        [
                            "alias",
                            "index",
                            "filter",
                            "routing.index",
                            "routing.search",
                        ]
                        .iter()
                        .map(|k| text(&row[*k]))
                        .collect(),
                        Some(Link::Alias(text(&row["index"]), text(&row["alias"]))),
                    )
                }
            }
            Inspect::Templates => {
                out.columns = &["模板", "类型", "匹配规则", "优先级 / 顺序"];
                if let Some(entries) = value["composable"].as_array() {
                    for row in entries {
                        let name = text(&row["name"]);
                        let body = &row["index_template"];
                        out.add(
                            vec![
                                name.clone(),
                                "组合".into(),
                                list(&body["index_patterns"]),
                                text(&body["priority"]),
                            ],
                            Some(Link::InspectTemplate(true, name)),
                        )
                    }
                }
                if let Some(entries) = value["legacy"].as_object() {
                    for (name, body) in entries {
                        out.add(
                            vec![
                                name.clone(),
                                "旧版".into(),
                                list(&body["index_patterns"]),
                                text(&body["order"]),
                            ],
                            Some(Link::InspectTemplate(false, name.clone())),
                        )
                    }
                }
            }
            Inspect::Template | Inspect::LegacyTemplate => {
                let modern = action == Inspect::Template;
                out.columns = &["模板", "匹配规则", "优先级 / 顺序"];
                let key = if modern { "priority" } else { "order" };
                let body = query::pretty(value);
                let link = (value.is_object() && body.len() <= 2 * 1024 * 1024)
                    .then(|| Link::EditTemplate(modern, name.to_owned(), body));
                out.add(
                    vec![
                        name.to_owned(),
                        list(&value["index_patterns"]),
                        text(&value[key]),
                    ],
                    link,
                )
            }
            Inspect::Task | Inspect::Tasks => return None,
        }
        Some(out)
    }
}

impl Workbench {
    pub(super) fn overview_link(&mut self, link: Link, w: &mut Window, cx: &mut Context<Self>) {
        if self.panel().busy() || self.panel().prompt.is_some() || self.composing(w, cx) {
            return;
        }
        match link {
            Link::Query(name) => {
                if !self.active().catalog.contains(&name) {
                    self.panel_error("请先刷新左侧目录，确认此资源仍然可用", cx);
                    return;
                }
                self.close_panel(w, cx);
                self.add_tab(w, cx);
                self.select(name, w, cx);
            }
            Link::Alias(index, name) => {
                self.choose_work(Work::Write(Action::RemoveAlias), w, cx);
                set(&self.panel().principal, name, w, cx);
                set(&self.panel().target, index, w, cx);
                self.message("请核对别名和对应索引，确认后才会移除。", cx);
            }
            Link::InspectTemplate(modern, name) => {
                self.choose_work(
                    Work::Read(if modern {
                        Inspect::Template
                    } else {
                        Inspect::LegacyTemplate
                    }),
                    w,
                    cx,
                );
                set(&self.panel().principal, name, w, cx);
                self.inspect(w, cx);
            }
            Link::EditTemplate(modern, name, body) => {
                self.choose_work(
                    Work::Write(if modern {
                        Action::PutTemplate
                    } else {
                        Action::PutLegacyTemplate
                    }),
                    w,
                    cx,
                );
                set(&self.panel().principal, format!("{name}-copy"), w, cx);
                self.panel()
                    .editor
                    .update(cx, |e, cx| e.set_value(body, w, cx));
                self.panel_mut().modified = true;
                self.message(
                    "已打开本地副本。请检查名称、优先级和索引匹配规则，避免覆盖现有模板。",
                    cx,
                );
            }
            Link::Shard(index, n, node) => {
                self.panel_mut().page = Indices;
                self.choose_work(Work::Write(Action::MoveShard), w, cx);
                set(&self.panel().target, index, w, cx);
                let data = json!({"shard":n,"from_node":node,"to_node":""});
                self.panel()
                    .editor
                    .update(cx, |e, cx| e.set_value(query::pretty(&data), w, cx));
                self.message("请补全迁入节点名称，再核对最新分片位置。", cx);
            }
        }
        cx.notify();
    }
}
#[cfg(test)]
mod tests {
    use super::{Inspect, Link, Overview};
    use serde_json::json;
    #[test]
    fn mappings_have_dotted_names_and_solr_has_its_own_columns() {
        let legacy = json!({"orders":{"mappings":{"record":{"properties":{
            "city":{"type":"text","fields":{"exact":{"type":"keyword"}}},
            "address":{"properties":{"unit":{"type":"long"}}}
        }}}}});
        let table = Overview::read(Inspect::Mapping, &legacy, false, "").unwrap();
        assert!(
            table
                .rows
                .iter()
                .any(|r| r.values[0] == "address.unit" && r.values[1] == "long")
        );
        assert!(
            table
                .rows
                .iter()
                .any(|r| r.values[0] == "city.exact" && r.values[1] == "keyword")
        );
        let table = Overview::read(
            Inspect::Resources,
            &json!({"collections":["catalog"]}),
            true,
            "",
        )
        .unwrap();
        assert_eq!(table.columns, ["集合"]);
        assert!(matches!(&table.rows[0].link,Some(Link::Query(v)) if v=="catalog"));
        let rows = json!([{"state":"UNASSIGNED","shard":"0"},{"state":"STARTED","index":"orders","node":"n","shard":"2"}]);
        let table = Overview::read(Inspect::Shards, &rows, false, "").unwrap();
        assert!(table.rows[0].link.is_none());
        assert!(
            matches!(&table.rows[1].link,Some(Link::Shard(target,2,n)) if target=="orders" && n=="n")
        );
    }
}
