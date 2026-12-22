use searchdbpad_core::request::MAX_SAFE_INTEGER;
use searchdbpad_core::{
    AuthType, Capability, CapabilityManifest, CapabilitySet, CoreError, ErrorCode, JobState,
    JobStatus, Operation, PersistedConnectionMetadata, RequestContext, ResourceModel,
    SearchEngineType,
};

fn metadata(endpoint: &str) -> PersistedConnectionMetadata {
    PersistedConnectionMetadata::new("cluster-1", "Cluster", endpoint, AuthType::None)
}

#[test]
fn only_a_missing_engine_type_defaults_to_elasticsearch() {
    let legacy = metadata("https://example.test:9200").normalize().unwrap();
    assert_eq!(legacy.engine_type(), SearchEngineType::Elasticsearch);
    assert_eq!(legacy.endpoint(), "https://example.test:9200");
    assert!(legacy.credential_ref().is_none());

    for engine in ["", " ", "unknown", " solr", "opensearch\n"] {
        let mut record = metadata("https://example.test");
        record.engine_type = Some(engine.into());
        assert!(record.normalize().is_err());
    }
    let mut record = metadata("https://[::1]:8443/prefix/solr/");
    record.engine_type = Some("solr".into());
    record.auth_type = AuthType::Basic;
    let connection = record.normalize().unwrap();
    assert_eq!(connection.engine_type(), SearchEngineType::Solr);
    let reference = connection.credential_ref().unwrap();
    assert_eq!(reference.connection_id(), "cluster-1");
}

#[test]
fn metadata_rejects_unsafe_endpoints_and_identifiers() {
    for url in [
        "",
        "file:///secret",
        "https:///path",
        "http://host:0",
        "http://host:65536",
        "http://[invalid]:8983",
        "http://127.0.0.999",
        "http:// host",
        "http://host/\n",
        "http://host/../path",
        "https://host\\user:pass@other",
        "https://a:b@example.test",
        "https://a%3Ab%40example.test",
        "https://example.test?q=test",
        "https://example.test/#test",
    ] {
        assert!(metadata(url).normalize().is_err());
    }
    let mut record = metadata("http://127.0.0.1:9200");
    assert!(record.clone().normalize().is_ok());
    record.folder_id = Some(" ".into());
    assert!(record.clone().normalize().is_err());
    record.folder_id = None;
    record.name = "x".repeat(65);
    assert!(record.clone().normalize().is_err());
    record.name = "Fixture".into();
    record.id.clear();
    assert!(record.normalize().is_err());
}

#[test]
fn error_has_no_place_for_raw_credentials_in_any_format() {
    // Inferred length prevents the former nine-vs-ten entry mismatch.
    const SECRET_KEYS: &[&str] = &[
        "authorization",
        "password",
        "passwd",
        "api_key",
        "api-key",
        "apikey",
        "access_token",
        "token",
        "secret",
        "client_secret",
    ];
    let fixed = CoreError::new(ErrorCode::InvalidRequest, Operation::Connection);
    for key in SECRET_KEYS {
        let url = format!("https://user:canary@host/{key}?{key}=canary\r\nBearer canary");
        let Err(error) = metadata(&url).normalize() else {
            panic!("unsafe endpoint accepted");
        };
        assert_eq!(error, fixed);
        let public = format!("{error} {error:?} {error:#?} {}", error.message());
        assert!(!public.contains("canary"));
        assert!(!public.contains("https://"));
        assert!(!public.contains("Bearer"));
    }
    let expected = "connection [invalid_request] 请求参数无效，请检查输入";
    assert_eq!(fixed.to_string(), expected);
    assert!(std::error::Error::source(&fixed).is_none());
}

#[test]
fn capabilities_are_explicit_and_versioned() {
    let mut manifest = CapabilityManifest::new(
        SearchEngineType::Solr,
        "Solr",
        "solr-rest",
        "1.0.0",
        ["8.x", "9.x"],
        [AuthType::None],
        ResourceModel::Mixed,
        CapabilitySet::new([Capability::ResourceCatalog, Capability::DocumentQuery]),
    );
    manifest.validate().unwrap();
    let enabled = manifest.lookup("documentQuery");
    assert_eq!(enabled, Some(Capability::DocumentQuery));
    assert_eq!(manifest.lookup("documentWrite"), None);
    assert_eq!(manifest.lookup("unknown"), None);
    for capability in Capability::ALL {
        assert_eq!(Capability::parse(capability.as_str()), Some(capability));
    }
    manifest.manifest_version = 2;
    assert!(manifest.validate().is_err());
    manifest.manifest_version = 1;
    manifest.auth_schemes.clear();
    assert!(manifest.validate().is_err());
}

#[test]
fn context_rejects_ambiguous_targets_and_invalid_identifiers() {
    let base = RequestContext::new("connection-1", MAX_SAFE_INTEGER);
    base.validate(Operation::Cancel).unwrap();
    assert!(base.validate(Operation::Query).is_err());
    for name in [
        "", " ", " a", "b ", ".", "..", "a/b", "a\\b", "#", "?", "%2f", "a\nb",
    ] {
        let invalid = base.clone().with_resource(name);
        assert!(invalid.validate(Operation::Query).is_err());
        assert!(invalid.validate(Operation::Cancel).is_err());
    }
    let request = base
        .with_resource("orders")
        .with_request_id("request-42")
        .with_job_id("job-7");
    request.validate(Operation::Query).unwrap();
    assert_eq!(request.connection_id, "connection-1");
    assert_eq!(request.request_seq, MAX_SAFE_INTEGER);
    assert_eq!(request.resource_name.as_deref(), Some("orders"));
    assert_eq!(request.request_id.as_deref(), Some("request-42"));
    assert_eq!(request.job_id.as_deref(), Some("job-7"));

    for invalid in [
        RequestContext::new("", 0),
        RequestContext::new("id", MAX_SAFE_INTEGER + 1),
        request.clone().with_job_id("x\n"),
        request.with_request_id("  "),
    ] {
        assert!(invalid.validate(Operation::Cancel).is_err());
    }
}

#[test]
fn progress_validation_and_late_callbacks_preserve_terminal_state() {
    assert!(JobState::queued(" ").is_err());
    let mut job = JobState::queued("job-1").unwrap();
    assert_eq!(job.status, JobStatus::Queued);
    job.report_progress(3, Some(10)).unwrap();
    assert!(job.report_progress(2, None).is_err());
    assert!(job.report_progress(11, None).is_err());
    assert_eq!((job.completed, job.total), (3, Some(10)));
    job.cancel();
    job.succeed();
    job.fail(ErrorCode::OperationFailed);
    job.report_progress(10, Some(10)).unwrap();
    assert_eq!(job.status, JobStatus::Cancelled);
    assert_eq!(job.completed, 3);
    assert_eq!(job.error_code, Some(ErrorCode::Cancelled));

    let mut finished = JobState::queued("job-2").unwrap();
    finished.start();
    finished.succeed();
    finished.cancel();
    assert_eq!(finished.status, JobStatus::Succeeded);
}
