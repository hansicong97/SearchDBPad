//! Test-only binary: a fresh random cluster/core identity is mandatory.
//! Not linked into the client or the portable distribution.
use searchdbpad_transport::{
    Reply, Session,
    desktop::{Action, Command, Commit, Document, ImportMode, Inspect},
};
use serde_json::{Value, json};
use std::{
    env, fs,
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};
use zeroize::Zeroizing;

type Test<T> = Result<T, &'static str>;
const ID: &str = "accept";
fn check(ok: bool, why: &'static str) -> Test<()> {
    if ok { Ok(()) } else { Err(why) }
}
fn verified(r: Reply, name: &'static str) -> Test<Value> {
    r.map_err(|v| {
        eprintln!(
            "Step {name} failed [{}]",
            v["payload"]["code"].as_str().unwrap_or("unknown")
        );
        name
    })
}
struct Fixture {
    s: Arc<Session>,
    target: String,
    url: String,
    engine: String,
    version: String,
    mode: String,
    root: PathBuf,
    checks: Vec<String>,
    measures: Value,
}
impl Fixture {
    fn load() -> Test<Self> {
        let var = |name: &str| {
            env::var(format!("SDBP_FIXTURE_{name}")).map_err(|_| "missing fixture environment")
        };
        let target = var("ID")?;
        let root = PathBuf::from(var("DIR")?)
            .canonicalize()
            .map_err(|_| "fixture directory")?;
        check(
            target.len() == 37
                && target.starts_with("sdbp-")
                && target[5..].bytes().all(|c| c.is_ascii_hexdigit()),
            "fixture id",
        )?;
        check(
            root.file_name().and_then(|s| s.to_str()) == Some(&target)
                && root
                    .parent()
                    .is_some_and(|p| p.ends_with(".orca/gpui-rc2/runs")),
            "fixture root",
        )?;
        let url = var("URL")?;
        let engine = var("ENGINE")?;
        let rest = url
            .strip_prefix("http://127.0.0.1:")
            .ok_or("loopback only")?;
        let port = if engine == "solr" {
            rest.strip_suffix("/solr").ok_or("core path")?
        } else {
            rest
        };
        check(
            port.parse::<u16>().is_ok_and(|p| p >= 11000),
            "fixture port",
        )?;
        Ok(Self {
            s: Arc::new(Session::default()),
            target,
            url,
            engine,
            version: var("VERSION")?,
            mode: var("MODE")?,
            root,
            checks: vec![],
            measures: json!({}),
        })
    }
    fn solr(&self) -> bool {
        self.engine == "solr"
    }
    fn cloud(&self) -> bool {
        self.solr() && env::var("SDBP_FIXTURE_TOPOLOGY").as_deref() == Ok("collection")
    }
    fn key(&self) -> &'static str {
        if self.cloud() { "sku" } else { "id" }
    }
    fn modern(&self) -> bool {
        self.engine == "opensearch" || !self.solr() && !self.version.starts_with("6.")
    }
    fn pass(&mut self, step: &str) {
        println!("OK {step}");
        self.checks.push(step.into())
    }
    fn cmd(&self, a: Action) -> Command {
        Command::new(a, &self.target)
    }
    async fn read(&self, a: Inspect, name: &str) -> Test<Value> {
        verified(self.s.inspect(ID, a, &self.target, name).await, a.label())
    }
    async fn change(&self, c: Command) -> Reply {
        let typed = c.confirmation().to_string();
        let request = self.s.prepare(ID, c)?;
        self.s.apply(request, &typed).await
    }
    async fn apply(&self, c: Command) -> Test<Value> {
        let step = c.action.label();
        verified(self.change(c).await, step)
    }
    async fn attach(&mut self) -> Test<()> {
        let mut connect = json!({"connectionId":ID,"url":self.url,"engineType":self.engine});
        if self.mode == "Auth" {
            let r = self.s.connect_desktop(&connect.to_string()).await;
            check(
                r.is_err_and(|e| e["payload"]["code"] == "auth_failed"),
                "missing authorization",
            )?;
            connect["username"] = "sdbp_local".into();
            connect["password"] = "intentionally-wrong".into();
            let r = self.s.connect_desktop(&connect.to_string()).await;
            check(
                r.is_err_and(|e| e["payload"]["code"] == "auth_failed"),
                "wrong authorization",
            )?;
            self.pass("missing and rejected Basic");
            let secret =
                Zeroizing::new(env::var("SDBP_FIXTURE_SECRET").map_err(|_| "no fixture secret")?);
            connect["password"] = Value::from(secret.as_str());
        }
        let result = verified(
            self.s
                .connect_desktop(&Zeroizing::new(connect.to_string()))
                .await,
            "detect",
        )?;
        drop(connect);
        check(
            result["payload"]["version"] == self.version,
            "version guard",
        )?;
        let info = self.read(Inspect::Info, "").await?;
        if self.solr() {
            let list = self.read(Inspect::Resources, "").await?;
            if self.cloud() {
                check(
                    info["mode"] == "solrcloud" && list["collections"] == json!([self.target]),
                    "cloud identity",
                )?;
                self.pass("one disposable SolrCloud collection on two logical shards");
            } else {
                check(
                    info["mode"] != "solrcloud"
                        && list
                            .as_array()
                            .is_some_and(|a| a.len() == 1 && a[0]["name"] == self.target),
                    "core identity",
                )?;
            }
            check(
                info["lucene"]["solr-spec-version"] == self.version,
                "core version",
            )?;
        } else {
            check(info["cluster_name"] == self.target, "cluster identity")?;
        }
        self.pass("version and random identity");
        check(
            self.s
                .prepare(ID, self.cmd(Action::CreateDocument))
                .is_err(),
            "read-only baseline",
        )?;
        check(
            self.s.enable_writes(ID, "http://localhost:1").is_err(),
            "endpoint mismatch",
        )?;
        self.s.enable_writes(ID, &self.url).map_err(|_| "arm")?;
        let pending = self
            .s
            .prepare(ID, self.cmd(Action::CreateDocument).named("denied"))
            .map_err(|_| "prepare")?;
        self.s.read_only();
        self.s.enable_writes(ID, &self.url).map_err(|_| "rearm")?;
        check(
            self.s.apply(pending, &self.target).await.is_err(),
            "expired proposal",
        )?;
        self.pass("read-only, target check and revoke");
        Ok(())
    }
    async fn setup(&mut self) -> Test<()> {
        if self.solr() {
            let schema = self.read(Inspect::Schema, "").await?;
            check(schema["uniqueKey"] == self.key(), "schema key")?;
            self.measures["uniqueKey"] = json!(self.key());
            check(
                self.s.prepare(ID, self.cmd(Action::DeleteIndex)).is_err(),
                "unsupported action",
            )?;
            self.pass("uniqueKey and unsupported index operations");
        } else {
            self.apply(self.cmd(Action::CreateIndex).with(json!({"settings":{"number_of_shards":1,"number_of_replicas":0},"mappings":{"properties":{"city_s":{"type":"keyword"},"sequence_i":{"type":"integer"}}}}))).await?;
            self.pass("create index and mapping");
        }
        Ok(())
    }
    fn search(&self, start: usize, size: usize) -> Value {
        if self.solr() {
            json!({"q":"*:*","fq":["city_s:北京","sequence_i:[0 TO *]"],"sort":"sequence_i asc","start":start,"rows":size})
        } else {
            json!({"query":{"term":{"city_s":"北京"}},"sort":[{"sequence_i":"asc"}],"from":start,"size":size,"track_total_hits":true,"aggs":{"cities":{"terms":{"field":"city_s"}}}})
        }
    }
    fn query(&self, q: Value, seq: u64) -> String {
        json!({"version":1,"kind":"query","payload":{"connectionId":ID,"resourceName":self.target,"requestSeq":seq,"queryLanguage":if self.solr(){"solr"}else{"elasticsearch-dsl"},"query":q}}).to_string()
    }
    async fn find(&self, start: usize, size: usize) -> Test<Value> {
        let mut r = verified(
            self.s.query(&self.query(self.search(start, size), 7)).await,
            "search",
        )?;
        Ok(r["payload"].take())
    }
    async fn fresh(&self) -> Test<()> {
        if !self.solr() {
            self.apply(self.cmd(Action::Refresh)).await?;
        }
        Ok(())
    }
    fn doc(&self, action: Action, id: &str, value: i32) -> Command {
        let cmd = self.cmd(action).named(id).commit(if self.solr() {
            Commit::Hard
        } else {
            Commit::Server
        });
        if action == Action::DeleteDocument {
            cmd
        } else {
            cmd.with(json!({"city_s":"北京","sequence_i":value}))
        }
    }
    async fn auth(&mut self) -> Test<()> {
        self.setup().await?;
        if self.solr() {
            self.find(0, 1).await?;
            check(
                self.change(self.doc(Action::CreateDocument, "withheld", 5))
                    .await
                    .is_err_and(|e| e["payload"]["code"] == "auth_failed"),
                "forbidden create",
            )?;
        } else {
            self.apply(self.doc(Action::CreateDocument, "allowed", 1))
                .await?;
            for _ in 0..50 {
                if self.find(0, 1).await?["total"] == 1 {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            check(self.find(0, 1).await?["total"] == 1, "Basic read")?;
            check(
                self.change(self.cmd(Action::DeleteIndex))
                    .await
                    .is_err_and(|e| e["payload"]["code"] == "auth_failed"),
                "forbidden delete",
            )?;
        }
        self.pass("Basic allowed read and denied mutation");
        Ok(())
    }
    async fn documents(&mut self) -> Test<()> {
        use Action::*;
        self.apply(self.doc(CreateDocument, "city-1", 1)).await?;
        self.fresh().await?;
        check(
            self.find(0, 1).await?["hits"][0]["id"] == "city-1",
            "created document",
        )?;
        check(
            self.change(self.doc(CreateDocument, "city-1", 1))
                .await
                .is_err(),
            "duplicate create",
        )?;
        let original = self
            .s
            .document(ID, &self.target, "city-1")
            .await
            .map_err(|_| "direct read")?;
        check(original.source["sequence_i"] == 1, "read original")?;
        let mut cmd = self
            .doc(ReplaceDocument, "city-1", 2)
            .against(&original.revision);
        if self.solr() {
            cmd.commit = Commit::Soft;
        }
        self.apply(cmd).await?;
        self.fresh().await?;
        check(
            self.find(0, 1).await?["hits"][0]["fields"]["sequence_i"] == 2,
            "replaced document",
        )?;
        for a in [ReplaceDocument, DeleteDocument] {
            check(
                self.change(self.doc(a, "city-1", 99).against(&original.revision))
                    .await
                    .is_err_and(|e| e["payload"]["code"] == "conflict"),
                "stale revision should be rejected",
            )?;
        }
        let current = self
            .s
            .document(ID, &self.target, "city-1")
            .await
            .map_err(|_| "reload revision")?;
        check(
            current.source["sequence_i"] == 2,
            "conflict did not overwrite newer record",
        )?;
        self.pass("stale replacement and stale deletion rejected by server with conflict");
        self.apply(
            self.doc(DeleteDocument, "city-1", 0)
                .against(&current.revision),
        )
        .await?;
        self.fresh().await?;
        check(self.find(0, 1).await?["total"] == 0, "removed document")?;
        self.pass("document CRUD with read-back and duplicate protection");
        if self.solr() {
            check(
                self.change(
                    self.cmd(CreateDocument)
                        .named("one")
                        .with(json!({(self.key()):"two"})),
                )
                .await
                .is_err(),
                "mismatched key",
            )?;
            self.pass("mismatched uniqueKey rejected, soft and hard commits");
        }
        Ok(())
    }
    async fn batches(&mut self) -> Test<()> {
        let commit = if self.solr() {
            Commit::Hard
        } else {
            Commit::Server
        };
        for (mode, count) in [(ImportMode::Append, 3), (ImportMode::Replace, 260)] {
            let mut i = self
                .s
                .begin_import(ID, &self.target, mode, commit, &self.target)
                .await
                .map_err(|_| "begin import")?;
            let rows = (0..count)
                .map(|n| Document {
                    id: Some(format!("row-{n}")),
                    source: json!({"city_s":"北京","sequence_i":n}),
                })
                .collect();
            let r = i.send(rows).await.map_err(|_| "bulk write")?;
            check(
                r.success == count
                    && r.failed.is_empty()
                    && i.cleared() == (mode == ImportMode::Replace),
                "batch result",
            )?;
            i.finish().await.map_err(|_| "commit batch")?;
        }
        self.pass("append and replace with refresh or commit");
        let observed = self
            .s
            .query_with_response(&self.query(self.search(0, 5), 7))
            .await
            .map_err(|_| "query with original response")?;
        let mut envelope = observed.envelope;
        let a = envelope["payload"].take();
        let original =
            searchdbpad_desktop::query::response::Original::new(observed.original, self.solr());
        let raw: Value = serde_json::from_str(original.text()).map_err(|_| "original JSON")?;
        let hit: Value = serde_json::from_str(original.record(4).ok_or("original result row")?)
            .map_err(|_| "original row JSON")?;
        if self.solr() {
            check(
                raw["responseHeader"].is_object()
                    && hit[self.key()] == "row-4"
                    && hit["city_s"] == "北京",
                "Solr original docs and header",
            )?;
        } else {
            check(
                raw["_shards"]["successful"].is_number()
                    && raw["aggregations"] == a["aggregations"]
                    && hit["_id"] == "row-4"
                    && hit["_source"]["city_s"] == "北京",
                "original hit and aggregation",
            )?;
        }
        check(
            original.record(5).is_none() && a.get("original").is_none(),
            "original kept separate",
        )?;
        self.pass("original server JSON and fifth row preserved off the V1 wire");
        let b = self.find(5, 5).await?;
        check(
            a["total"] == 260 && a["hits"][4]["id"] == "row-4" && b["hits"][0]["id"] == "row-5",
            "ordered second page",
        )?;
        if !self.solr() {
            check(
                a["aggregations"]["cities"]["buckets"][0]["doc_count"] == 260,
                "aggregations",
            )?;
        }
        self.pass("Beijing query, total and distinct second page");
        if self.modern() {
            let query = self.query(
                json!({"size":3, "track_total_hits":false, "stored_fields":"_none_"}),
                8,
            );
            let result = self
                .s
                .query_with_response(&query)
                .await
                .map_err(|_| "untracked totals")?;
            let p = &result.envelope["payload"];
            let raw: Value =
                serde_json::from_str(&result.original).map_err(|_| "untracked JSON")?;
            check(
                raw["hits"]["total"].is_null()
                    && p["hits"].as_array().is_some_and(|a| a.len() == 3)
                    && p["total"] == 3
                    && p["totalRelation"] == "gte",
                "untracked lower bound",
            )?;
            self.pass("three hits without stored ID or exact total, conservative lower bound");
        }
        let mut d = self
            .s
            .download(ID, &self.target, self.search(0, 20), 10000)
            .await
            .map_err(|_| "begin scroll")?;
        let mut count = 0;
        loop {
            let page = d.page().await.map_err(|_| "stream page")?;
            if page.is_empty() {
                break;
            }
            for row in page {
                check(row.source["sequence_i"] == count, "stream order")?;
                count += 1;
            }
        }
        check(count == 260, "export count")?;
        d.close().await.map_err(|_| "release scroll")?;
        self.pass("ordered streaming export and cursor cleanup");
        let message = self.query(self.search(0, 260), 43);
        let cancel=json!({"version":1,"kind":"cancel","payload":{"connectionId":ID,"resourceName":self.target,"requestSeq":43}}).to_string();
        let session = self.s.clone();
        let mut future = std::pin::pin!(session.query(&message));
        tokio::select! {
            biased;
            _=&mut future=>return Err("unexpected synchronous query"),
            _=std::future::ready(())=>{}
        };
        check(
            verified(self.s.cancel(&cancel), "cancel")?["payload"]["cancelled"] == true,
            "cancel acknowledgement",
        )?;
        check(
            future
                .await
                .is_err_and(|e| e["payload"]["code"] == "cancelled"),
            "cancel result",
        )?;
        check(self.find(0, 1).await?["total"] == 260, "rerun")?;
        self.pass("client cancellation after first poll and rerun");
        Ok(())
    }
    async fn run(&mut self) -> Test<()> {
        self.attach().await?;
        if self.mode == "Auth" {
            return self.auth().await;
        }
        self.setup().await?;
        if self.mode == "Shards" {
            return self.shards().await;
        }
        if self.mode == "Transfer" {
            return self.files().await;
        }
        self.documents().await?;
        self.batches().await?;
        if !self.solr() {
            self.admin().await?;
        }
        Ok(())
    }
}

include!("accept/admin.rs");
include!("accept/files.rs");
include!("accept/shards.rs");

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let start = Instant::now();
    let mut f = Fixture::load().expect("fixture guard");
    let r = f.run().await;
    f.s.read_only();
    let report = json!({"engine":f.engine,"version":f.version,"mode":f.mode,"isolated":true,"identity":f.target,"checks":f.checks,"ok":r.is_ok(),"measures":f.measures,"durationMs":start.elapsed().as_millis(),"failed":r.err()});
    fs::write(
        f.root.join("report.json"),
        serde_json::to_vec_pretty(&report).unwrap(),
    )
    .unwrap();
    if let Err(step) = r {
        eprintln!("Failed step {step}");
        std::process::exit(1)
    }
}
