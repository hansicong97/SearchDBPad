//! Protocol contracts for desktop sessions. No configured services or profiles.
#![cfg(feature = "desktop")]

mod support;

use searchdbpad_transport::{
    desktop::{Action::*, Command, Commit, Document, ImportMode, Inspect},
    Session,
};
use serde_json::{json, Value};
use std::sync::Arc;
use support::{reply, request};
use tokio::net::TcpListener;

const ID: &str = "test-window";
struct Fixture {
    session: Arc<Session>,
    listener: TcpListener,
    url: String,
    caps: Value,
}
async fn exchange(listener: &TcpListener, line: &str, response: Value) -> Vec<u8> {
    let (mut client, body) = request(listener, line).await;
    reply(&mut client, 200, response).await;
    body
}
impl Fixture {
    async fn open(engine: &str, version: &str, desktop: bool) -> Self {
        let session = Arc::new(Session::default());
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let solr = engine == "solr";
        let url = format!(
            "http://{}{}",
            listener.local_addr().unwrap(),
            if solr { "/solr" } else { "" }
        );
        let input = json!({"engineType":engine,"connectionId":ID,"url":url}).to_string();
        let mut response = json!({"version":{"number":version}});
        if engine == "opensearch" {
            response["version"]["distribution"] = "opensearch".into();
        }
        if solr {
            response = json!({"mode":"std","lucene":{"solr-spec-version":version}});
        }
        let (result, _) = tokio::join!(
            async {
                if desktop {
                    session.connect_desktop(&input).await
                } else {
                    session.connect(&input).await
                }
            },
            exchange(
                &listener,
                if solr {
                    "GET /solr/admin/info/system?wt=json"
                } else {
                    "GET /"
                },
                response
            )
        );
        let caps = result.unwrap()["payload"]["capabilities"].take();
        Self {
            session,
            listener,
            url,
            caps,
        }
    }
    fn arm(&self) {
        self.session.enable_writes(ID, &self.url).unwrap();
    }
    async fn es() -> Self {
        let f = Self::open("elasticsearch", "8.6.1", true).await;
        f.arm();
        f
    }
    async fn apply(&self, cmd: Command, expected: &str, response: Value) -> Value {
        let preview = self.session.prepare(ID, cmd).unwrap();
        let typed = preview.confirmation().to_owned();
        let (result, bytes) = tokio::join!(
            self.session.apply(preview, &typed),
            exchange(&self.listener, expected, response)
        );
        result.unwrap();
        if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap()
        }
    }
}

#[tokio::test]
async fn n2_read_only_remains_even_when_desktop_feature_is_compiled() {
    let f = Fixture::open("elasticsearch", "8.6.1", false).await;
    let s = &f.session;
    assert_ne!(f.caps["documentWrite"], true);
    assert!(s.schema(ID, "orders-*").await.is_err());
    assert!(s.schema(ID, "a,b").await.is_err());
    assert!(s.enable_writes(ID, &f.url).is_err());
    assert!(s.prepare(ID, Command::new(DeleteIndex, "orders")).is_err());
    assert!(s.inspect(ID, Inspect::Tasks, "", "").await.is_err());
    assert!(s.download(ID, "orders", json!({}), 1).await.is_err());
    assert!(s
        .begin_import(ID, "orders", ImportMode::Append, Commit::Server, "orders")
        .await
        .is_err());
}

#[tokio::test]
async fn requests_bind_to_server_prompt_and_current_permission() {
    let f = Fixture::open("elasticsearch", "8.6.1", true).await;
    let s = &f.session;
    let cmd = || Command::new(DeleteIndex, "orders");
    assert!(s.prepare(ID, cmd()).is_err());
    assert!(s.enable_writes("stale", &f.url).is_err());
    assert!(s.enable_writes(ID, &format!("{}/changed", f.url)).is_err());
    f.arm();
    assert!(s
        .apply(s.prepare(ID, cmd()).unwrap(), "Orders")
        .await
        .is_err());
    let review = s.prepare(ID, cmd()).unwrap();
    let other = Fixture::es().await;
    assert!(other.session.apply(review, "orders").await.is_err());
    let review = s.prepare(ID, cmd()).unwrap();
    s.read_only();
    f.arm();
    assert!(s.apply(review, "orders").await.is_err());
    let review = s.prepare(ID, cmd()).unwrap();
    assert!(s.connect_desktop("{}").await.is_err());
    assert!(s.apply(review, "orders").await.is_err());
}

#[tokio::test]
async fn illegal_targets_cross_cluster_source_and_ambiguous_options_are_rejected_locally() {
    let f = Fixture::es().await;
    for target in [
        "",
        ".",
        "..",
        "*",
        "a,b",
        "_all",
        "foo/_search",
        "foo%2Fdoc",
        "x?y",
    ] {
        assert!(f
            .session
            .prepare(ID, Command::new(DeleteIndex, target))
            .is_err());
        assert!(f
            .session
            .prepare(ID, Command::new(AddAlias, "safe").named(target))
            .is_err());
    }
    for cmd in [
        Command::new(CancelTask, "").named("N:12/other"),
        Command::new(DeleteByQuery, "safe").with(json!({})),
        Command::new(MoveShard, "safe").with(json!({"from_node":"n","to_node":"n","shard":0})),
        Command::new(CancelAllocation, "safe")
            .with(json!({"index":"elsewhere","shard":2,"node":"n"})),
        Command::new(Reindex, "safe").with(
            json!({"source":{"remote":{"host":"https://invalid.test"}},"dest":{"index":"copy"}}),
        ),
        Command::new(Reindex, "safe")
            .with(json!({"source":{"index":"wrong"},"dest":{"index":"copy"}})),
        Command::new(Merge, "safe").with(json!({"max_num_segments":-1})),
        Command::new(ClearCache, "safe").with(json!({"request":"false"})),
        Command::new(DeleteDocument, "safe").named(".."),
        Command::new(OpenIndex, "safe").commit(Commit::Hard),
        Command::new(DeleteIndex, "safe").with(json!({"unexpected":true})),
        Command::new(Refresh, "safe").with(json!([])),
    ] {
        assert!(f.session.prepare(ID, cmd).is_err());
    }
}

#[tokio::test]
async fn templates_and_mapping_use_explicit_version_routes() {
    for (engine, version, typed, modern) in [
        ("elasticsearch", "6.2.4", true, false),
        ("elasticsearch", "7.7.0", false, false),
        ("elasticsearch", "7.17.29", false, true),
        ("elasticsearch", "8.6.1", false, true),
        ("elasticsearch", "9.2.0", false, true),
        ("opensearch", "1.3.20", false, true),
        ("opensearch", "2.19.3", false, true),
    ] {
        let f = Fixture::open(engine, version, true).await;
        f.arm();
        let body = json!({"index_patterns":["orders-*"],"mappings":{"properties":{"sku":{"type":"keyword"}}}});
        let ack = json!({"acknowledged":true});
        let new = Command::new(PutTemplate, "").named("t").with(body.clone());
        if modern {
            let v = f.apply(new, "PUT /_index_template/t", ack.clone()).await;
            assert_eq!(v["template"]["mappings"], body["mappings"]);
        } else {
            assert!(f.session.prepare(ID, new).is_err());
        }
        let v = f
            .apply(
                Command::new(PutLegacyTemplate, "")
                    .named("t")
                    .with(body.clone()),
                "PUT /_template/t",
                ack.clone(),
            )
            .await;
        assert_eq!(
            if typed {
                &v["mappings"]["_doc"]
            } else {
                &v["mappings"]
            },
            &body["mappings"]
        );
        let cmd = Command::new(Mapping, "orders").with(body["mappings"].clone());
        let review = f.session.prepare(ID, cmd).unwrap();
        let (r, sent) = tokio::join!(f.session.apply(review, "orders"), async {
            if typed {
                exchange(
                    &f.listener,
                    "GET /orders/_mapping",
                    json!({"orders":{"mappings":{"record":{}}}}),
                )
                .await;
            }
            exchange(
                &f.listener,
                if typed {
                    "PUT /orders/_mapping/record"
                } else {
                    "PUT /orders/_mapping"
                },
                ack,
            )
            .await
        });
        r.unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&sent).unwrap(),
            body["mappings"]
        );
    }
}

#[tokio::test]
async fn solr_both_versions_require_unique_key_and_disallow_es_management() {
    for version in ["8.11.4", "9.9.0"] {
        let f = Fixture::open("solr", version, true).await;
        assert_eq!(f.caps["documentWrite"], true);
        assert_ne!(f.caps["indexManagement"], true);
        f.arm();
        assert!(f
            .session
            .prepare(ID, Command::new(DeleteIndex, "orders"))
            .is_err());
        assert!(f
            .session
            .inspect(ID, Inspect::Mapping, "orders", "")
            .await
            .is_err());
        let schema =
            json!({"schema":{"uniqueKey":"sku","fields":[{"name":"sku","type":"string"}]}});
        let review = f
            .session
            .prepare(
                ID,
                Command::new(CreateDocument, "orders")
                    .named("001")
                    .commit(Commit::Soft)
                    .with(json!({"sku":"001","_version_":"ignored","city_s":"北京"})),
            )
            .unwrap();
        let (value, body) = tokio::join!(f.session.apply(review, "orders"), async {
            exchange(
                &f.listener,
                "GET /solr/orders/schema?wt=json",
                schema.clone(),
            )
            .await;
            exchange(
                &f.listener,
                "POST /solr/orders/update?wt=json&softCommit=true",
                json!({"responseHeader":{"status":0}}),
            )
            .await
        });
        assert_eq!(value.unwrap()["uniqueKey"], "sku");
        let body: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(
            body["add"]["doc"],
            json!({"sku":"001","_version_":-1,"city_s":"北京"})
        );
        let review = f
            .session
            .prepare(
                ID,
                Command::new(CreateDocument, "orders")
                    .named("002")
                    .with(json!({"sku":"wrong"})),
            )
            .unwrap();
        let (r, _) = tokio::join!(
            f.session.apply(review, "orders"),
            exchange(&f.listener, "GET /solr/orders/schema?wt=json", schema)
        );
        assert!(r.is_err());
    }
}

#[tokio::test]
async fn revoked_grant_blocks_second_step_after_schema_read() {
    let f = Fixture::open("elasticsearch", "6.6.1", true).await;
    f.arm();
    let review = f
        .session
        .prepare(
            ID,
            Command::new(Mapping, "orders").with(json!({"properties":{"type":{"type":"keyword"}}})),
        )
        .unwrap();
    let (r, _) = tokio::join!(f.session.apply(review, "orders"), async {
        let (mut stream, _) = request(&f.listener, "GET /orders/_mapping").await;
        f.session.read_only();
        reply(
            &mut stream,
            200,
            json!({"orders":{"mappings":{"record":{}}}}),
        )
        .await;
    });
    assert_eq!(r.unwrap_err()["payload"]["code"], "conflict");
}

#[tokio::test]
async fn shard_commands_and_task_routes_are_fixed_and_status_is_redacted() {
    let f = Fixture::es().await;
    for (action, op, params) in [
        (
            MoveShard,
            "move",
            json!({"shard":1,"from_node":"n0","to_node":"n1"}),
        ),
        (
            CancelAllocation,
            "cancel",
            json!({"shard":1,"node":"n1","allow_primary":false}),
        ),
    ] {
        let mut expected = params.clone();
        expected["index"] = "orders".into();
        let b = f
            .apply(
                Command::new(action, "orders").with(params),
                "POST /_cluster/reroute?filter_path=acknowledged",
                json!({"acknowledged":true}),
            )
            .await;
        assert_eq!(b, json!({"commands":[{(op):expected}]}));
    }
    let b = f
        .apply(
            Command::new(Reindex, "orders").with(json!({"source":{},"dest":{"index":"copy"}})),
            "POST /_reindex?wait_for_completion=false&refresh=false",
            json!({"task":"nX:8"}),
        )
        .await;
    assert_eq!(b["source"]["index"], "orders");
    let response = json!({"completed":true,"task":{"id":8,"node":"nX","headers":{"authorization":"private-marker"},"description":"private-marker"},"response":{"created":4,"failures":[{"reason":"private-marker"}]}});
    let (status, _) = tokio::join!(
        f.session.inspect(ID, Inspect::Task, "", "nX:8"),
        exchange(&f.listener, "GET /_tasks/nX:8", response)
    );
    let status = status.unwrap();
    assert_eq!(status["failureCount"], 1);
    assert_eq!(status["counts"]["created"], 4);
    assert!(!status.to_string().contains("private-marker"));
    f.apply(
        Command::new(CancelTask, "").named("nX:8"),
        "POST /_tasks/nX:8/_cancel",
        json!({"nodes":{}}),
    )
    .await;
}

#[tokio::test]
async fn bulk_positions_and_revoke_between_batches() {
    let f = Fixture::es().await;
    let s = &f.session;
    assert!(s
        .begin_import(ID, "orders", ImportMode::Replace, Commit::Server, "wrong")
        .await
        .is_err());
    let mut job = s
        .begin_import(ID, "orders", ImportMode::Append, Commit::Server, "orders")
        .await
        .unwrap();
    let records = || {
        vec![
            Document {
                id: Some("1".into()),
                source: json!({"field":"one"}),
            },
            Document {
                id: None,
                source: json!({"field":"two"}),
            },
        ]
    };
    let (r, bytes) = tokio::join!(
        job.send(records()),
        exchange(
            &f.listener,
            "POST /_bulk",
            json!({"errors":true,"items":[{"index":{"status":201}},{"index":{"status":409,"error":{"reason":"private-marker"}}}]})
        )
    );
    let r = r.unwrap();
    assert_eq!((r.success, r.failed), (1, vec![1]));
    let lines = std::str::from_utf8(&bytes)
        .unwrap()
        .lines()
        .map(|v| serde_json::from_str::<Value>(v).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(lines[0], json!({"index":{"_index":"orders","_id":"1"}}));
    assert_eq!(lines[2], json!({"index":{"_index":"orders"}}));
    f.session.read_only();
    assert!(job.send(records()).await.is_err());
}

#[tokio::test]
async fn partial_scroll_is_rejected_and_last_context_is_released() {
    let f = Fixture::es().await;
    let mut download = f
        .session
        .download(ID, "orders", json!({"size":5,"from":7}), 20)
        .await
        .unwrap();
    let (res, body) = tokio::join!(
        download.page(),
        exchange(
            &f.listener,
            "POST /orders/_search?scroll=1m",
            json!({"_scroll_id":"x","_shards":{"failed":1},"hits":{"total":{"value":1},"hits":[]}})
        )
    );
    assert!(res.is_err());
    let input: Value = serde_json::from_slice(&body).unwrap();
    assert!(input.get("from").is_none());
    assert_eq!(input["track_total_hits"], true);
    let (closed, bytes) = tokio::join!(
        download.close(),
        exchange(
            &f.listener,
            "DELETE /_search/scroll",
            json!({"succeeded":true})
        )
    );
    closed.unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&bytes).unwrap(),
        json!({"scroll_id":["x"]})
    );
}

#[tokio::test]
async fn revision_must_come_from_the_same_resource_id_and_live_server() {
    for (kind, version) in [
        ("elasticsearch", "6.2.4"),
        ("elasticsearch", "7.17.29"),
        ("elasticsearch", "8.6.1"),
        ("elasticsearch", "9.2.0"),
        ("opensearch", "1.3.20"),
        ("opensearch", "2.19.3"),
    ] {
        let f = Fixture::open(kind, version, true).await;
        let legacy = version.starts_with("6.");
        let path = if legacy {
            "/orders/record/ab%2Fc"
        } else {
            "/orders/_doc/ab%2Fc"
        };
        let (read, _) = tokio::join!(f.session.document(ID, "orders", "ab/c"), async {
            if legacy {
                exchange(
                    &f.listener,
                    "GET /orders/_mapping",
                    json!({"orders":{"mappings":{"record":{"properties":{}}}}}),
                )
                .await;
            }
            exchange(
                &f.listener,
                &format!("GET {path}"),
                json!({
                    "_id":"ab/c","_index":"orders","found":true,"_version":42,
                    "_seq_no":0,"_primary_term":11,"_source":{"city":"北京","extra":"retain"}
                }),
            )
            .await
        });
        let current = read.unwrap();
        assert_eq!(current.source["extra"], "retain");
        let revision = &current.revision;
        f.arm();
        let other = Fixture::es().await;
        let base = || {
            Command::new(ReplaceDocument, "orders")
                .named("ab/c")
                .with(json!({"city":"上海"}))
        };
        assert!(f.session.prepare(ID, base()).is_err());
        assert!(other.session.prepare(ID, base().against(revision)).is_err());
        assert!(f
            .session
            .prepare(ID, base().named("other").against(revision))
            .is_err());
        assert!(f
            .session
            .prepare(
                ID,
                Command::new(DeleteDocument, "elsewhere")
                    .named("ab/c")
                    .against(revision)
            )
            .is_err());
        let cond = if legacy {
            "version=42"
        } else {
            "if_seq_no=0&if_primary_term=11"
        };
        let body = f
            .apply(
                base().against(revision),
                &format!("PUT {path}?{cond}"),
                json!({"_id":"ab/c","result":"updated"}),
            )
            .await;
        assert_eq!(body, json!({"city":"上海"}));
        let preview = f
            .session
            .prepare(
                ID,
                Command::new(DeleteDocument, "orders")
                    .named("ab/c")
                    .against(revision),
            )
            .unwrap();
        let (outcome, _) = tokio::join!(f.session.apply(preview, "orders"), async {
            let (mut client, body) = request(&f.listener, &format!("DELETE {path}?{cond}")).await;
            assert!(body.is_empty());
            reply(
                &mut client,
                409,
                json!({"error":{"reason":"fixture-private-detail"}}),
            )
            .await
        });
        let error = outcome.unwrap_err();
        assert_eq!(error["payload"]["code"], "conflict");
        assert!(!error.to_string().contains("fixture-private-detail"));
    }
}

#[tokio::test]
async fn projections_routing_aliases_and_missing_stamps_fail_closed() {
    let f = Fixture::es().await;
    for changed in [
        json!({"_source":null}),
        json!({"_index":"another"}),
        json!({"_routing":"north"}),
        json!({"_id":"other"}),
        json!({"_primary_term":0}),
        json!({"_seq_no":null}),
        json!({"found":false}),
    ] {
        let mut source = json!({"found":true,"_source":{},"_id":"1","_index":"orders","_seq_no":0,"_primary_term":1});
        source
            .as_object_mut()
            .unwrap()
            .extend(changed.as_object().unwrap().clone());
        let (result, _) = tokio::join!(
            f.session.document(ID, "orders", "1"),
            exchange(&f.listener, "GET /orders/_doc/1", source)
        );
        assert!(result.is_err());
    }
}

#[tokio::test]
async fn solr_updates_round_trip_the_opaque_version_as_an_integer() {
    const STAMP: i64 = 1_876_654_987_000_123_456;
    for version in ["8.11.4", "9.9.0"] {
        let f = Fixture::open("solr", version, true).await;
        let (doc, _) = tokio::join!(f.session.document(ID, "orders", "001"), async {
            exchange(
                &f.listener,
                "GET /solr/orders/schema?wt=json",
                json!({"schema":{"uniqueKey":"sku","fields":[{"name":"sku","type":"string"}]}}),
            )
            .await;
            exchange(
                &f.listener,
                "GET /solr/orders/get?id=001&fl=*%2C_version_&wt=json",
                json!({"doc":{"sku":"001","_version_":STAMP,"city_s":"北京"}}),
            )
            .await
        });
        let current = doc.unwrap();
        assert!(current.source.get("_version_").is_none());
        f.arm();
        for action in [ReplaceDocument, DeleteDocument] {
            let mut cmd = Command::new(action, "orders")
                .named("001")
                .commit(Commit::Hard)
                .against(&current.revision);
            if action == ReplaceDocument {
                cmd = cmd.with(json!({"city_s":"上海","_version_":-1}));
            }
            let body = f
                .apply(
                    cmd,
                    "POST /solr/orders/update?wt=json&commit=true",
                    json!({"responseHeader":{"status":0}}),
                )
                .await;
            if action == ReplaceDocument {
                assert_eq!(
                    body["add"]["doc"],
                    json!({"city_s":"上海","sku":"001","_version_":STAMP})
                );
            } else {
                assert_eq!(body["delete"], json!({"id":"001","_version_":STAMP}));
            }
        }
    }
}

#[tokio::test]
async fn index_expressions_apply_only_to_desktop_search_metadata_and_export() {
    let f = Fixture::es().await;
    for name in ["orders-*", "订单-2026,订单-2025", "jobs,logs-*"] {
        assert!(f.session.valid_read_target(ID, name));
        assert!(!f.session.valid_resource(ID, name));
        for action in [
            DeleteIndex,
            CreateIndex,
            Refresh,
            DeleteByQuery,
            CreateDocument,
        ] {
            assert!(f.session.prepare(ID, Command::new(action, name)).is_err());
        }
    }
    for name in [
        "*",
        "orders,*",
        "a,,b",
        "a,b,",
        "x*,_all",
        "_cat*",
        "a%b",
        "a/b",
        "x?y",
        "remote:logs-*",
        "a,-b",
        "a**",
        "a*b",
        ".*,b",
        "a,../c",
    ] {
        assert!(!f.session.valid_read_target(ID, name), "accepted {name}");
    }
    assert!(!f.session.valid_read_target(ID, &["orders"; 17].join(",")));
    assert!(!f.session.valid_read_target(ID, &"a".repeat(256)));
    let solr = Fixture::open("solr", "9.6.1", true).await;
    assert!(!solr.session.valid_read_target(ID, "a,b"));
    assert!(!solr.session.valid_read_target(ID, "a-*"));
}
#[tokio::test]
async fn catalog_denied_after_detection_locks_down_writes_until_reconnect() {
    let f = Fixture::es().await;
    let before = f
        .session
        .prepare(ID, Command::new(DeleteIndex, "orders"))
        .unwrap();
    let (result, _) = tokio::join!(f.session.desktop_catalog(ID), async {
        let (mut client, _) = request(&f.listener, "GET /_cat/indices?format=json&h=index").await;
        reply(
            &mut client,
            403,
            json!({"error":{"reason":"blocked catalog"}}),
        )
        .await
    });
    assert_eq!(result.unwrap(), None);
    for denied in ["*", "orders-*", "_all", "a,b", "a/b", "a%2fb", "..", "x?y"] {
        assert!(!f.session.valid_resource(ID, denied));
        assert!(!f.session.valid_read_target(ID, denied));
    }
    assert!(f.session.valid_resource(ID, "订单-2026"));
    assert!(f.session.apply(before, "orders").await.is_err());
    assert!(f.session.enable_writes(ID, &f.url).is_err());
    let (result, _) = tokio::join!(
        f.session.desktop_catalog(ID),
        exchange(
            &f.listener,
            "GET /_cat/indices?format=json&h=index",
            json!([{"index":"orders"}])
        )
    );
    assert_eq!(result.unwrap(), Some(vec!["orders".to_owned()]));
    assert!(f.session.enable_writes(ID, &f.url).is_err());
    let (result, _) = tokio::join!(f.session.desktop_catalog(ID), async {
        let (mut client, _) = request(&f.listener, "GET /_cat/indices?format=json&h=index").await;
        reply(&mut client, 500, json!({})).await
    });
    assert!(result.is_err());
}

#[tokio::test]
async fn original_response_is_opt_in_bounded_and_only_for_successful_desktop_reads() {
    use tokio::io::AsyncWriteExt;
    let input = json!({"version":1,"kind":"query","payload":{"connectionId":ID,
        "resourceName":"orders","requestSeq":1,"queryLanguage":"elasticsearch-dsl",
        "query":{"size":1,"query":{"match_all":{}}}}})
    .to_string();
    let n2 = Fixture::open("elasticsearch", "8.6.1", false).await;
    let refused = n2.session.query_with_response(&input).await.err().unwrap();
    assert_eq!(refused["payload"]["code"], "unsupported_capability");

    let f = Fixture::open("elasticsearch", "8.6.1", true).await;
    let route = "POST /orders/_search";
    let literal = r#"{"_shards":{"failed":0},"took":4,"hits":{"total":1,"hits":[{"_id":"012","_index":"orders","_score":4.700e-1,"_source":{"city":"\u5317京"}}]}}"#;
    let (out, _) = tokio::join!(f.session.query_with_response(&input), async {
        let (mut socket, _) = request(&f.listener, route).await;
        socket.write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nX-Private: hidden\r\nConnection: close\r\n\r\n{literal}",literal.len()).as_bytes()).await.unwrap();
    });
    let response = out.unwrap();
    assert_eq!(response.original, literal);
    let payload = &response.envelope["payload"];
    assert_eq!(payload["hits"][0]["fields"]["city"], "北京");
    assert!(payload.get("original").is_none() && payload.get("_shards").is_none());
    for (code, response) in [
        (
            "auth_failed",
            "403 Denied\r\nContent-Length: 7\r\n\r\nprivate",
        ),
        (
            "payload_too_large",
            "200 OK\r\nContent-Length: 900000000\r\n\r\nprivate",
        ),
        ("parse_error", "200 OK\r\nContent-Length: 7\r\n\r\nprivate"),
    ] {
        let (denied, _) = tokio::join!(f.session.query_with_response(&input), async {
            let (mut socket, _) = request(&f.listener, route).await;
            socket
                .write_all(format!("HTTP/1.1 {response}").as_bytes())
                .await
                .unwrap();
        });
        let error = denied.err().unwrap();
        assert_eq!(error["payload"]["code"], code);
        assert!(!error.to_string().contains("private"));
    }
}

#[tokio::test]
async fn untracked_totals_and_64_bit_fields_do_not_become_false_zero_or_rounded_ids() {
    let f = Fixture::open("elasticsearch", "8.6.1", true).await;
    let input = json!({"version":1,"kind":"query","payload":{"connectionId":ID,
        "resourceName":"orders","requestSeq":1,"queryLanguage":"elasticsearch-dsl",
        "query":{"size":2,"track_total_hits":false,"stored_fields":"_none_"}}})
    .to_string();
    let rows = json!({"took":6,"hits":{"hits":[
        {"_index":"orders","_source":{"ids":[1,9007199254740993u64,i64::MIN],"raw":u64::MAX}},
        {"_index":"orders","_source":{"status":"ok"}}
    ]}});
    let (q, sent) = tokio::join!(
        f.session.query_with_response(&input),
        exchange(&f.listener, "POST /orders/_search", rows.clone())
    );
    let r = q.unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&sent).unwrap()["track_total_hits"],
        false
    );
    assert_eq!(serde_json::from_str::<Value>(&r.original).unwrap(), rows);
    assert!(r.facts.untracked && !r.facts.terminated_early);
    let p = &r.envelope["payload"];
    assert_eq!(p["integerText"], true);
    assert_eq!(p["totalRelation"], "gte");
    assert_eq!(p["total"], 2);
    let fields = &p["hits"][0]["fields"];
    assert_eq!(
        fields["ids"],
        json!([1, "9007199254740993", "-9223372036854775808"])
    );
    assert_eq!(fields["raw"], "18446744073709551615");
    assert!(p["hits"][0].get("id").is_none());
}

#[tokio::test]
async fn browse_count_is_typed_solr_nine_only_and_not_a_shared_json_parameter() {
    let mut request = json!({"version":1,"kind":"query","payload":{"connectionId":ID,
        "resourceName":"orders","requestSeq":1,"queryLanguage":"solr","query":{"q":"*:*","rows":20}}});
    let input = request.to_string();
    let f = Fixture::open("solr", "9.6.0", true).await;
    let route = "GET /solr/orders/select?wt=json&q=*%3A*&rows=20&start=0";
    for (threshold, lower, partial) in [
        (None, false, false),
        (Some(1), false, false),
        (Some(10_000), true, false),
        (Some(2147483647), true, true),
        (None, false, true),
    ] {
        let path = threshold.map_or_else(
            || route.to_owned(),
            |n| format!("{route}&minExactCount={n}"),
        );
        let rows = json!({"responseHeader":{"partialResults":partial},"response":{"docs":[],"numFound":0,"numFoundExact":!lower}});
        let (result, _) = tokio::join!(
            f.session.browse_with_response(&input, threshold),
            exchange(&f.listener, &path, rows)
        );
        let r = result.unwrap();
        assert_eq!(r.facts.partial_results, partial);
        assert!(!r.facts.untracked && !r.facts.terminated_early);
        assert_eq!(
            r.envelope["payload"]["totalRelation"],
            if lower || partial { "gte" } else { "eq" }
        );
        assert!(r.envelope["payload"].get("partialResults").is_none());
    }
    let omitted = json!({"responseHeader":{"partialResults":"omitted"},
        "response":{"docs":[],"numFound":0,"numFoundExact":true}});
    let (result, _) = tokio::join!(
        f.session.browse_with_response(&input, None),
        exchange(&f.listener, route, omitted)
    );
    let r = result.unwrap();
    assert!(r.facts.partial_results);
    assert_eq!(r.envelope["payload"]["totalRelation"], "gte");
    for n in [0, 2147483648] {
        let error = f
            .session
            .browse_with_response(&input, Some(n))
            .await
            .err()
            .unwrap();
        assert_eq!(error["payload"]["code"], "invalid_request");
    }
    request["payload"]["query"]["minExactCount"] = 10.into();
    let error = f
        .session
        .query_with_response(&request.to_string())
        .await
        .err()
        .unwrap();
    assert_eq!(error["payload"]["code"], "unsupported_capability");
    let f = Fixture::open("solr", "8.11.1", true).await;
    let error = f
        .session
        .browse_with_response(&input, Some(10))
        .await
        .err()
        .unwrap();
    assert_eq!(error["payload"]["code"], "unsupported_capability");
}

#[tokio::test]
async fn browse_read_contract_after_handshake_for_each_supported_major() {
    for (engine, version) in [
        ("elasticsearch", "6.8.23"),
        ("elasticsearch", "7.17.15"),
        ("elasticsearch", "8.15.0"),
        ("elasticsearch", "9.0.1"),
        ("opensearch", "1.3.20"),
        ("opensearch", "2.18.0"),
        ("solr", "8.11.3"),
        ("solr", "9.6.0"),
    ] {
        let f = Fixture::open(engine, version, true).await;
        let solr = engine == "solr";
        let (language, query, route, rows) = if solr {
            ("solr", json!({"q":"*:*","fq":["status:failed","channel:app"],"rows":20,"start":0}),
             "GET /solr/orders/select?wt=json&fq=status%3Afailed&fq=channel%3Aapp&q=*%3A*&rows=20&start=0",
             json!({"responseHeader":{"status":0},"response":{"numFound":0,"docs":[]}}))
        } else {
            let total = if version.starts_with("6.") {
                json!(0)
            } else {
                json!({"value":0,"relation":"eq"})
            };
            (
                "elasticsearch-dsl",
                json!({"query":{"bool":{"should":[{"term":{"status":"failed"}},
                {"term":{"channel":"app"}}],"minimum_should_match":1}},"from":0,"size":20}),
                "POST /orders/_search",
                json!({"took":2,"hits":{"total":total,"hits":[]}}),
            )
        };
        let input = json!({"version":1,"kind":"query","payload":{"connectionId":ID,
            "resourceName":"orders","requestSeq":1,"queryLanguage":language,"query":query}})
        .to_string();
        let (result, sent) = tokio::join!(
            f.session.browse_with_response(&input, None),
            exchange(&f.listener, route, rows)
        );
        let r = result.unwrap();
        assert_eq!(
            r.envelope["payload"]["totalRelation"], "eq",
            "{engine} {version}"
        );
        assert_eq!(r.envelope["payload"]["total"], 0);
        assert!(!r.facts.terminated_early && !r.facts.untracked && !r.facts.partial_results);
        if solr {
            assert!(sent.is_empty());
        } else {
            assert_eq!(serde_json::from_slice::<Value>(&sent).unwrap(), query);
        }
    }
}

#[tokio::test]
async fn early_termination_is_distinct_from_lower_bound_and_es6_removes_tracking() {
    for (engine, version, early) in [
        ("elasticsearch", "6.8.23", false),
        ("elasticsearch", "8.6.1", true),
        ("opensearch", "2.9.0", false),
    ] {
        let f = Fixture::open(engine, version, true).await;
        let input = json!({"version":1,"kind":"query","payload":{"connectionId":ID,
            "resourceName":"orders","requestSeq":1,"queryLanguage":"elasticsearch-dsl","query":{"track_total_hits":false}}}).to_string();
        let error = f
            .session
            .browse_with_response(&input, Some(10))
            .await
            .err()
            .unwrap();
        assert_eq!(error["payload"]["code"], "unsupported_capability");
        let total = if version.starts_with('6') {
            json!(0)
        } else {
            json!({"relation":"gte","value":12})
        };
        let rows = json!({"took":1,"terminated_early":early,"hits":{"total":total,"hits":[]}});
        let (result, sent) = tokio::join!(
            f.session.query_with_response(&input),
            exchange(&f.listener, "POST /orders/_search", rows)
        );
        let r = result.unwrap();
        assert_eq!(r.facts.terminated_early, early);
        assert!(!r.facts.untracked && !r.facts.partial_results);
        assert_eq!(
            serde_json::from_slice::<Value>(&sent)
                .unwrap()
                .get("track_total_hits")
                .is_none(),
            version.starts_with('6')
        );
    }
}
