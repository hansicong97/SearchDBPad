//! Loopback protocol fixtures. No saved profiles or existing engines.
use searchdbpad_transport::Session;
use serde_json::{json, Value};
use std::{sync::Arc, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
    time::timeout,
};

const QUERY: &str = include_str!("../../probes/es8-readonly/case.json");
const WAIT: Duration = Duration::from_secs(5);

async fn request(listener: &TcpListener, expected: &str) -> (TcpStream, Vec<u8>) {
    let (socket, _) = timeout(WAIT, listener.accept()).await.unwrap().unwrap();
    let mut socket = BufReader::new(socket);
    let mut line = String::new();
    socket.read_line(&mut line).await.unwrap();
    assert_eq!(line, format!("{expected} HTTP/1.1\r\n"));
    let mut length = 0usize;
    loop {
        line.clear();
        assert!(socket.read_line(&mut line).await.unwrap() > 0);
        if line == "\r\n" {
            break;
        }
        if let Some(len) = line.to_ascii_lowercase().strip_prefix("content-length: ") {
            length = len.trim().parse().unwrap();
        }
    }
    let mut body = vec![0; length];
    socket.read_exact(&mut body).await.unwrap();
    (socket.into_inner(), body)
}

async fn reply(socket: &mut TcpStream, status: u16, body: Value) {
    let text = body.to_string();
    let response = format!(
        "HTTP/1.1 {status} Test\r\nConnection: close\r\nContent-Length: {}\r\nContent-Type: application/json\r\n\r\n{text}",
        text.len()
    );
    socket.write_all(response.as_bytes()).await.unwrap();
}

async fn connect(session: &Session, listener: &TcpListener, engine: &str, version: Value) -> Value {
    let solr = engine == "solr";
    let input = json!({
        "engineType": engine, "connectionId": "es-fixture",
        "url": format!("http://{}{}",listener.local_addr().unwrap(),if solr{"/solr"}else{""})
    })
    .to_string();
    let (result, _) = tokio::join!(session.connect(&input), async {
        let (mut socket, _) = request(
            listener,
            if solr {
                "GET /solr/admin/info/system?wt=json"
            } else {
                "GET /"
            },
        )
        .await;
        reply(&mut socket, 200, version).await;
    });
    result.unwrap()
}

#[tokio::test]
async fn cancellation_matches_the_full_target_and_drops_the_socket() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let session = Arc::new(Session::default());
    connect(
        &session,
        &listener,
        "elasticsearch",
        json!({"version":{"number":"8.6.1"}}),
    )
    .await;
    let client = session.clone();
    let pending = tokio::spawn(async move { client.query(QUERY).await });
    let (mut socket, bytes) = request(&listener, "POST /sdbp-orders-c/_search").await;
    let expected: Value = serde_json::from_str(QUERY).unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&bytes).unwrap(),
        expected["payload"]["query"]
    );
    assert_eq!(
        session.query(QUERY).await.unwrap_err()["payload"]["code"],
        "conflict"
    );
    let cancel = |resource: &str| {
        let input = json!({"version":1,"kind":"cancel","payload":{"connectionId":"es-fixture","resourceName":resource,"requestSeq":850}});
        session.cancel(&input.to_string()).unwrap()["payload"]["cancelled"]
            .as_bool()
            .unwrap()
    };
    assert!(!cancel("other"));
    assert!(cancel("sdbp-orders-c"));
    assert!(!cancel("sdbp-orders-c"));
    let next = QUERY.replace("850", "851");
    let (done, response, _) = tokio::join!(pending, session.query(&next), async {
        let (mut peer, _) = request(&listener, "POST /sdbp-orders-c/_search").await;
        reply(
            &mut peer,
            200,
            json!({"took":4,"hits":{"total":{"relation":"gte","value":4},"hits":[]}}),
        )
        .await;
    });
    assert_eq!(done.unwrap().unwrap_err()["payload"]["code"], "cancelled");
    let result = response.unwrap();
    assert_eq!(result["payload"]["requestSeq"], 851);
    assert_eq!(result["payload"]["totalRelation"], "gte");
    let read = timeout(WAIT, socket.read(&mut [0])).await.unwrap();
    assert!(matches!(read, Ok(0) | Err(_)));
}

#[tokio::test]
async fn schema_denial_does_not_block_read_only_solr_core_query() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let session = Session::default();
    let connected = connect(
        &session,
        &listener,
        "solr",
        json!({"mode":"std","lucene":{"solr-spec-version":"8.11.3"}}),
    )
    .await;
    assert_eq!(connected["payload"]["resourceKind"], "core");
    assert_eq!(connected["payload"]["capabilities"]["dslQuery"], false);
    let (resources, _) = tokio::join!(session.resources("es-fixture"), async {
        let (mut peer, _) = request(
            &listener,
            "GET /solr/admin/cores?action=STATUS&indexInfo=false&wt=json",
        )
        .await;
        reply(
            &mut peer,
            200,
            json!({"status":{"orders":{"name":"orders"}}}),
        )
        .await;
    });
    assert_eq!(
        resources.unwrap()["payload"]["resources"],
        json!(["orders"])
    );
    let (schema, _) = tokio::join!(session.schema("es-fixture", "orders"), async {
        let (mut peer, _) = request(&listener, "GET /solr/orders/schema?wt=json").await;
        reply(&mut peer, 403, json!({"error":"sensitive-content"})).await;
    });
    let failure = schema.unwrap_err();
    assert_eq!(failure["payload"]["code"], "auth_failed");
    assert!(!failure.to_string().contains("sensitive-content"));
    let query = json!({"version":1,"kind":"query","payload":{
        "connectionId":"es-fixture","resourceName":"orders","requestSeq":4,
        "queryLanguage":"solr","query":{"q":"*:*"}
    }})
    .to_string();
    let (result, _) = tokio::join!(session.query(&query), async {
        let (mut peer, _) = request(
            &listener,
            "GET /solr/orders/select?wt=json&q=*%3A*&rows=20&start=0",
        )
        .await;
        reply(
            &mut peer,
            200,
            json!({"response":{"numFound":1,"docs":[{"sku":"000777"}]}}),
        )
        .await;
    });
    let hit = &result.unwrap()["payload"]["hits"][0];
    assert!(hit.get("id").is_none());
    assert_eq!(hit["fields"]["sku"], "000777");
}

#[tokio::test]
async fn engine_mismatch_and_failed_reconnect_never_reuse_old_credentials() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let session = Session::default();
    connect(
        &session,
        &listener,
        "opensearch",
        json!({"version":{"number":"1.3.19","distribution":"opensearch"}}),
    )
    .await;
    let input = json!({
        "connectionId":"other","engineType":"elasticsearch",
        "url":format!("http://{}",listener.local_addr().unwrap()),
        "username":"u","password":"synthetic"
    })
    .to_string();
    let (failure, _) = tokio::join!(session.connect(&input), async {
        let (mut peer, _) = request(&listener, "GET /").await;
        reply(
            &mut peer,
            200,
            json!({"version":{"number":"2.14.0","distribution":"opensearch"}}),
        )
        .await;
    });
    let failure = failure.unwrap_err();
    assert_eq!(failure["payload"]["code"], "unsupported_capability");
    assert!(!failure.to_string().contains("synthetic"));
    assert_eq!(
        session.query(QUERY).await.unwrap_err()["payload"]["code"],
        "connection_not_found"
    );
}

#[tokio::test]
async fn redirect_and_oversized_response_headers_are_rejected() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let session = Session::default();
    let input = json!({
        "connectionId":"c","engineType":"elasticsearch",
        "url":format!("http://{}",listener.local_addr().unwrap())
    })
    .to_string();
    for (headers, expected) in [
        (
            "302 Found\r\nLocation: /internal\r\nContent-Length: 0",
            "http_error",
        ),
        ("200 OK\r\nContent-Length: 99999999", "payload_too_large"),
    ] {
        let (failure, _) = tokio::join!(session.connect(&input), async {
            let (mut peer, _) = request(&listener, "GET /").await;
            peer.write_all(format!("HTTP/1.1 {headers}\r\nConnection: close\r\n\r\n").as_bytes())
                .await
                .unwrap();
        });
        assert_eq!(failure.unwrap_err()["payload"]["code"], expected);
    }
}

#[tokio::test]
async fn v1_samples_match_the_es_and_opensearch_version_fixtures() {
    let samples: Value = serde_json::from_str(include_str!("../../wire/v1/samples.json")).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    for version in ["6.2.4", "7.17.0", "8.6.1", "9.0.0", "1.3.19", "2.14.0"] {
        let session = Session::default();
        let os = version.starts_with(['1', '2']);
        let mut identity = json!({"version":{"number":version}});
        if os {
            identity["version"]["distribution"] = "opensearch".into();
        }
        let (engine, fixture) = if os {
            ("opensearch", "os")
        } else {
            ("elasticsearch", "es")
        };
        let result = connect(&session, &listener, engine, identity).await;
        assert_eq!(result["payload"]["version"], version);
        let mut query = samples[format!("{fixture}Query")].clone();
        let mut expected = samples[format!("{fixture}Result")].clone();
        query["payload"]["connectionId"] = "es-fixture".into();
        expected["payload"]["connectionId"] = "es-fixture".into();
        let response = if os {
            json!({"took":0,"hits":{"hits":[],"total":{"value":0,"relation":"eq"}}})
        } else {
            let mut raw = json!({"took":0,"hits":{
                "total":{"value":10000,"relation":"gte"},
                "hits":[{"_id":"9007199254740993","sort":[2,"A"],"_source":{
                    "note":null,"tags":["a","b"],"status":"failed"
                }}]
            }});
            if version.starts_with('6') {
                raw["hits"]["total"] = 10000.into();
                expected["payload"]["totalRelation"] = "eq".into();
            }
            raw
        };
        let input = query.to_string();
        let (out, _) = tokio::join!(session.query(&input), async {
            let path = if os {
                "POST /products/_search"
            } else {
                "POST /orders/_search"
            };
            let (mut socket, body) = request(&listener, path).await;
            assert_eq!(
                serde_json::from_slice::<Value>(&body).unwrap(),
                query["payload"]["query"]
            );
            reply(&mut socket, 200, response).await;
        });
        assert_eq!(out.unwrap(), expected);
    }
}

#[tokio::test]
async fn v1_solr_cloud_query_keeps_ordered_filters_and_schema_unique_key() {
    let samples: Value = serde_json::from_str(include_str!("../../wire/v1/samples.json")).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let session = Session::default();
    let result = connect(
        &session,
        &listener,
        "solr",
        json!({
            "mode":"solrcloud","lucene":{"solr-spec-version":"9.6.1"}
        }),
    )
    .await;
    assert_eq!(result["payload"]["resourceKind"], "collection");
    let (schema, _) = tokio::join!(session.schema("es-fixture", "books"), async {
        let (mut socket, _) = request(&listener, "GET /solr/books/schema?wt=json").await;
        reply(
            &mut socket,
            200,
            json!({"schema":{"fields":[{"name":"isbn","type":"string"}],"uniqueKey":"isbn"}}),
        )
        .await;
    });
    assert_eq!(schema.unwrap()["payload"]["uniqueKey"], "isbn");
    let mut query = samples["solrQuery"].clone();
    query["payload"]["connectionId"] = "es-fixture".into();
    let input = query.to_string();
    let (out, _) = tokio::join!(session.query(&input), async {
        let path="GET /solr/books/select?wt=json&fq=available%3Atrue&fq=lang%3Aen&q=*%3A*&rows=1&start=0";
        let (mut socket, _) = request(&listener, path).await;
        reply(
            &mut socket,
            200,
            json!({"response":{"numFound":1,"docs":[
                {"isbn":"book-1","title":"Search","available":true}
            ]}}),
        )
        .await;
    });
    let mut expected = samples["solrResult"].clone();
    expected["payload"]["connectionId"] = "es-fixture".into();
    expected["payload"]["hits"][0]["fields"]["isbn"] = "book-1".into();
    assert_eq!(out.unwrap(), expected);
}
