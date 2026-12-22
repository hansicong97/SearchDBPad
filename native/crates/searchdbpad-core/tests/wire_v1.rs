use searchdbpad_core::request::MAX_SAFE_INTEGER;
use searchdbpad_core::wire::{
    self, ClientRequest, Hit, Object, QueryLanguage, QueryResult, TotalRelation, Value,
};
use searchdbpad_core::{
    AuthType, Capability, CapabilityManifest, CapabilitySet, CoreError, ErrorCode, Operation,
    PersistedConnectionMetadata, RequestContext, ResourceModel, SearchEngineType,
};

fn fields<const N: usize>(pairs: [(&str, Value); N]) -> Object {
    pairs.into_iter().map(|(k, v)| (k.to_owned(), v)).collect()
}

fn message(kind: &str, payload: Object) -> Value {
    Value::Object(fields([
        ("version", Value::Number(1.0)),
        ("kind", kind.into()),
        ("payload", Value::Object(payload)),
    ]))
}

fn target(id: &str, resource: &str, seq: f64) -> Object {
    fields([
        ("connectionId", id.into()),
        ("resourceName", resource.into()),
        ("requestSeq", Value::Number(seq)),
    ])
}

fn query(mut scope: Object, language: &str, body: Object) -> Object {
    scope.insert("queryLanguage".into(), language.into());
    scope.insert("query".into(), Value::Object(body));
    scope
}

fn manifest(engine: SearchEngineType) -> CapabilityManifest {
    CapabilityManifest::new(
        engine,
        "Fixture",
        "fixture",
        "1.0.0",
        ["test"],
        [AuthType::None, AuthType::Basic],
        ResourceModel::Mixed,
        CapabilitySet::new([
            Capability::ResourceCatalog,
            Capability::DocumentQuery,
            Capability::Schema,
        ]),
    )
}

#[test]
fn rejects_unknown_versions_shapes_and_untrusted_context() {
    let scope = target("es", "orders", 0.0);
    let request = query(scope.clone(), "elasticsearch-dsl", Object::new());
    for version in [Value::Null, Value::Number(2.0), "1".into()] {
        let Value::Object(mut input) = message("query", request.clone()) else {
            unreachable!()
        };
        input.insert("version".into(), version);
        assert!(wire::decode(Value::Object(input)).is_err());
    }
    for missing in [
        "connectionId",
        "resourceName",
        "requestSeq",
        "queryLanguage",
        "query",
    ] {
        let mut bad = request.clone();
        bad.remove(missing);
        assert!(wire::decode(message("query", bad)).is_err());
    }
    for (field, value) in [
        ("query", Value::Array(vec![])),
        ("queryLanguage", "sql".into()),
        ("resourceName", "a/b".into()),
        ("connectionId", " ".into()),
        ("requestSeq", Value::Number(-1.0)),
        ("requestSeq", Value::Number(0.5)),
        ("requestSeq", Value::Number(f64::NAN)),
        ("requestSeq", Value::Number(9_007_199_254_740_992.0)),
        ("credentialRef", "canary".into()),
        ("password", "canary".into()),
        ("sender", Value::Number(123.0)),
        ("engineType", "solr".into()),
    ] {
        let mut bad = request.clone();
        bad.insert(field.into(), value);
        let error = wire::decode(message("query", bad)).err();
        assert_eq!(
            error,
            Some(CoreError::new(ErrorCode::InvalidRequest, Operation::Query))
        );
    }
    assert!(wire::decode(message("cancel", request)).is_err());
    assert!(wire::decode(message("update", scope.clone())).is_err());
    assert!(wire::decode(message("capabilitiesRequest", scope)).is_err());
    assert!(wire::decode(Value::Null).is_err());
}

#[test]
fn checks_engine_capability_and_numeric_limits_before_use() {
    let record = PersistedConnectionMetadata::new("es", "ES", "http://localhost", AuthType::None);
    let connection = record.normalize().unwrap();
    let mut current = manifest(SearchEngineType::Elasticsearch);
    let decode = |id, language| {
        let payload = query(target(id, "orders", 0.0), language, Object::new());
        let decoded = wire::decode(message("query", payload)).unwrap();
        let ClientRequest::Query(request) = decoded else {
            unreachable!()
        };
        request
    };
    let request = decode("es", "elasticsearch-dsl");
    assert!(request.checked_query(&connection, &current).is_ok());
    let wrong_language = decode("es", "solr");
    let wrong_target = decode("other", "elasticsearch-dsl");
    assert!(wrong_language.checked_query(&connection, &current).is_err());
    assert!(wrong_target.checked_query(&connection, &current).is_err());
    current.capabilities = CapabilitySet::default();
    let unsupported = request.checked_query(&connection, &current).err().unwrap();
    assert_eq!(unsupported.code(), ErrorCode::UnsupportedCapability);
    current.engine_type = SearchEngineType::OpenSearch;
    assert!(wire::capabilities(&connection, &current).is_err());
    let result = QueryResult {
        took: 0,
        total: MAX_SAFE_INTEGER + 1,
        total_relation: TotalRelation::Eq,
        hits: vec![],
    };
    assert!(result.into_message(&request).is_err());
}

#[test]
fn nested_data_must_be_finite_and_safe_for_javascript() {
    let mut nested = Value::Null;
    for _ in 0..65 {
        nested = Value::Array(vec![nested]);
    }
    for bad in [
        Value::Number(f64::INFINITY),
        Value::Number(9_007_199_254_740_992.0),
        nested,
    ] {
        let scope = target("es", "orders", 1.0);
        let body = fields([("data", Value::Array(vec![bad]))]);
        let input = query(scope, "elasticsearch-dsl", body);
        assert!(wire::decode(message("query", input)).is_err());
    }
}

#[test]
fn cancellation_requires_the_same_target_and_sequence() {
    let scope = target("es", "orders", 1.0);
    let ClientRequest::Cancel(cancel) = wire::decode(message("cancel", scope)).unwrap() else {
        unreachable!()
    };
    let current = RequestContext::new("es", 1).with_resource("orders");
    assert!(cancel.same_target(&current));
    for other in [
        RequestContext::new("es", 1),
        RequestContext::new("os", 1).with_resource("orders"),
        RequestContext::new("es", 2).with_resource("orders"),
        RequestContext::new("es", 1).with_resource("products"),
    ] {
        assert!(!cancel.same_target(&other));
    }
}

// A deterministic snapshot for these synthetic fixtures only. Keys are sorted
// by BTreeMap. No JSON text parser or serializer ships in the domain crate.
fn snapshot(value: &Value) -> String {
    match value {
        Value::Null => "null".into(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => format!("{s:?}"),
        Value::Array(items) => {
            let items = items.iter().map(snapshot).collect::<Vec<_>>().join(",");
            format!("[{items}]")
        }
        Value::Object(fields) => {
            let entries = fields
                .iter()
                .map(|(k, v)| format!("{k:?}: {}", snapshot(v)))
                .collect::<Vec<_>>()
                .join(",");
            format!("{{{entries}}}")
        }
    }
}

fn error_samples() -> Value {
    use ErrorCode::*;
    let mut errors = Object::new();
    for code in [
        AuthFailed,
        Cancelled,
        Conflict,
        ConnectionNotFound,
        HttpError,
        InvalidRequest,
        NetworkError,
        OperationFailed,
        ParseError,
        PayloadTooLarge,
        RateLimited,
        ResourceNotFound,
        Timeout,
        UnsupportedCapability,
    ] {
        let operation = if code == InvalidRequest {
            Operation::Decode
        } else {
            Operation::Query
        };
        let error = CoreError::new(code, operation);
        errors.insert(code.as_str().into(), wire::error(error));
    }
    Value::Object(errors)
}

fn query_samples(
    samples: &mut Object,
    id: &str,
    request: Object,
    result: QueryResult,
    record: PersistedConnectionMetadata,
) {
    let connection = record.normalize().unwrap();
    let current = manifest(connection.engine_type());
    let Some(Value::Object(original)) = request.get("query").cloned() else {
        unreachable!()
    };
    let input = message("query", request);
    let ClientRequest::Query(decoded) = wire::decode(input.clone()).unwrap() else {
        unreachable!()
    };
    let body = decoded.checked_query(&connection, &current).unwrap();
    assert!(body == &original);
    if id == "solr" {
        assert_eq!(decoded.language(), QueryLanguage::Solr);
        let payload = fields([("connectionId", id.into())]);
        let request = message("capabilitiesRequest", payload);
        let decoded = wire::decode(request.clone()).unwrap();
        let ClientRequest::Capabilities { connection_id } = decoded else {
            unreachable!()
        };
        assert_eq!(connection_id, connection.id());
        let capabilities = wire::capabilities(&connection, &current).unwrap();
        samples.insert("capabilitiesRequest".into(), request);
        samples.insert("capabilities".into(), capabilities);
    } else {
        assert_eq!(decoded.language(), QueryLanguage::ElasticsearchDsl);
    }
    let metadata = wire::connection_metadata(&connection);
    samples.insert(format!("{id}Connection"), metadata);
    samples.insert(format!("{id}Query"), input);
    samples.insert(
        format!("{id}Result"),
        result.into_message(&decoded).unwrap(),
    );
}

#[test]
fn native_messages_match_shared_v1_json() {
    use Value::{Array, Bool, Null, Number, Object as Map};
    let mut samples = Object::new();
    let timestamp = "2026-01-01T00:00:00Z";
    let record = |id, name, url, auth, engine: Option<&str>| {
        let mut record = PersistedConnectionMetadata::new(id, name, url, auth);
        record.engine_type = engine.map(str::to_owned);
        record.created_at = timestamp.into();
        record.updated_at = timestamp.into();
        record
    };
    let endpoint = "https://es.example.test:9200";
    let legacy = record("es", "ES", endpoint, AuthType::None, None);
    samples.insert(
        "legacy".into(),
        Map(fields([
            ("id", legacy.id.as_str().into()),
            ("name", legacy.name.as_str().into()),
            ("url", legacy.endpoint.as_str().into()),
            ("authType", legacy.auth_type.as_str().into()),
            ("folderId", Null),
            ("createdAt", timestamp.into()),
            ("updatedAt", timestamp.into()),
        ])),
    );

    let scope = target("es", "orders", 41.0);
    let term = Map(fields([("status", "failed".into())]));
    let dsl = Map(fields([("term", term)]));
    let es = fields([("query", dsl), ("size", Number(1.0))]);
    query_samples(
        &mut samples,
        "es",
        query(scope.clone(), "elasticsearch-dsl", es),
        QueryResult {
            took: 0,
            total: 10_000,
            total_relation: TotalRelation::Gte,
            hits: vec![Hit {
                id: Some("9007199254740993".into()),
                fields: fields([
                    ("note", Null),
                    ("status", "failed".into()),
                    ("tags", Array(vec!["a".into(), "b".into()])),
                ]),
                sort_values: Some(vec![Number(2.0), "A".into()]),
            }],
        },
        legacy,
    );
    let cancel = message("cancel", scope);
    let decoded = wire::decode(cancel.clone()).unwrap();
    assert!(matches!(decoded, ClientRequest::Cancel(_)));
    samples.insert("cancel".into(), cancel);
    samples.insert("cancelResult".into(), wire::cancel_result(true));

    let all = Map(fields([("match_all", Map(Object::new()))]));
    let os = fields([("query", all)]);
    query_samples(
        &mut samples,
        "os",
        query(target("os", "products", 42.0), "elasticsearch-dsl", os),
        QueryResult {
            took: 0,
            total: 0,
            total_relation: TotalRelation::Eq,
            hits: vec![],
        },
        record(
            "os",
            "OpenSearch",
            "https://os.example.test",
            AuthType::Basic,
            Some("opensearch"),
        ),
    );

    let solr = fields([
        ("q", "*:*".into()),
        ("fq", Array(vec!["available:true".into(), "lang:en".into()])),
        ("rows", Number(1.0)),
    ]);
    query_samples(
        &mut samples,
        "solr",
        query(target("solr", "books", 43.0), "solr", solr),
        QueryResult {
            took: 0,
            total: 1,
            total_relation: TotalRelation::Eq,
            hits: vec![Hit {
                id: Some("book-1".into()),
                fields: fields([("title", "Search".into()), ("available", Bool(true))]),
                sort_values: None,
            }],
        },
        record(
            "solr",
            "Solr",
            "http://solr.example.test:8983/solr",
            AuthType::None,
            Some("solr"),
        ),
    );
    samples.insert("errors".into(), error_samples());

    let expected = include_str!("../../../wire/v1/samples.json");
    let expected: String = expected.lines().map(str::trim).collect();
    assert_eq!(snapshot(&Map(samples)), expected);
}
