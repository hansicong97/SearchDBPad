//! Version 1 messages at the decoded JSON boundary. The host parses JSON,
//! rejects duplicate keys and limits input size before calling decode.
//! Raw queries, results and connection records deliberately lack Debug.

use std::collections::BTreeMap;

use crate::request::{valid_id, MAX_SAFE_INTEGER};
use crate::{
    Capability, CapabilityManifest, ConnectionMetadata, CoreError, ErrorCode, Operation,
    RequestContext, SearchEngineType,
};

pub const VERSION: u8 = 1;

pub type Object = BTreeMap<String, Value>;

/// Data shared with JavaScript. Large exact identifiers travel as strings.
#[derive(Clone, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    Number(f64),
    String(String),
    Array(Vec<Value>),
    Object(Object),
}

impl From<&str> for Value {
    fn from(value: &str) -> Self {
        Self::String(value.to_owned())
    }
}

impl Value {
    fn valid(&self, depth: u8) -> bool {
        if depth > 64 {
            return false;
        }
        match self {
            Self::Number(n) => {
                n.is_finite() && (n.fract() != 0.0 || n.abs() <= MAX_SAFE_INTEGER as f64)
            }
            Self::Array(values) => values.iter().all(|v| v.valid(depth + 1)),
            Self::Object(fields) => fields.values().all(|v| v.valid(depth + 1)),
            _ => true,
        }
    }
}

fn fields<const N: usize>(pairs: [(&str, Value); N]) -> Object {
    pairs.into_iter().map(|(k, v)| (k.to_owned(), v)).collect()
}

fn envelope(kind: &str, payload: Object) -> Value {
    Value::Object(fields([
        ("version", Value::Number(f64::from(VERSION))),
        ("kind", kind.into()),
        ("payload", Value::Object(payload)),
    ]))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum QueryLanguage {
    ElasticsearchDsl,
    Solr,
}

pub enum ClientRequest {
    Capabilities { connection_id: String },
    Query(QueryRequest),
    Cancel(RequestContext),
}

pub struct QueryRequest {
    context: RequestContext,
    language: QueryLanguage,
    query: Object,
}

impl QueryRequest {
    pub fn context(&self) -> &RequestContext {
        &self.context
    }

    pub fn language(&self) -> QueryLanguage {
        self.language
    }

    /// Recheck the resolved connection and its current capabilities before
    /// giving a query to an adapter. Clients cannot declare their own engine.
    pub fn checked_query(
        &self,
        connection: &ConnectionMetadata,
        manifest: &CapabilityManifest,
    ) -> Result<&Object, CoreError> {
        if connection.id() != self.context.connection_id.as_str() {
            return Err(CoreError::invalid(Operation::Query));
        }
        check_manifest(connection, manifest)?;
        let expected = match connection.engine_type() {
            SearchEngineType::Elasticsearch | SearchEngineType::OpenSearch => {
                QueryLanguage::ElasticsearchDsl
            }
            SearchEngineType::Solr => QueryLanguage::Solr,
        };
        if self.language != expected {
            return Err(CoreError::invalid(Operation::Query));
        }
        if !manifest.supports(Capability::DocumentQuery) {
            return Err(CoreError::new(
                ErrorCode::UnsupportedCapability,
                Operation::Query,
            ));
        }
        Ok(&self.query)
    }
}

/// Only the three read-side commands are accepted. Unknown envelope and
/// payload keys fail closed. Query fields remain engine-specific data.
pub fn decode(message: Value) -> Result<ClientRequest, CoreError> {
    let invalid = CoreError::invalid(Operation::Decode);
    let Value::Object(mut root) = message else {
        return Err(invalid);
    };
    if root.len() != 3 || root.remove("version") != Some(Value::Number(f64::from(VERSION))) {
        return Err(invalid);
    }
    let Some(Value::String(kind)) = root.remove("kind") else {
        return Err(invalid);
    };
    let Some(Value::Object(mut payload)) = root.remove("payload") else {
        return Err(invalid);
    };
    let operation = match kind.as_str() {
        "capabilitiesRequest" => Operation::Capabilities,
        "query" => Operation::Query,
        "cancel" => Operation::Cancel,
        _ => return Err(invalid),
    };
    let invalid = CoreError::invalid(operation);
    let Some(Value::String(connection_id)) = payload.remove("connectionId") else {
        return Err(invalid);
    };
    if operation == Operation::Capabilities {
        if !payload.is_empty() || !valid_id(&connection_id) {
            return Err(invalid);
        }
        return Ok(ClientRequest::Capabilities { connection_id });
    }
    let Some(Value::Number(seq)) = payload.remove("requestSeq") else {
        return Err(invalid);
    };
    if !(0.0..=MAX_SAFE_INTEGER as f64).contains(&seq) || seq.fract() != 0.0 {
        return Err(invalid);
    }
    let mut context = RequestContext::new(connection_id, seq as u64);
    if let Some(resource) = payload.remove("resourceName") {
        let Value::String(name) = resource else {
            return Err(invalid);
        };
        context.resource_name = Some(name);
    }
    context.validate(operation)?;
    if operation == Operation::Cancel {
        if !payload.is_empty() {
            return Err(invalid);
        }
        return Ok(ClientRequest::Cancel(context));
    }
    let Some(Value::String(language)) = payload.remove("queryLanguage") else {
        return Err(invalid);
    };
    let language = match language.as_str() {
        "elasticsearch-dsl" => QueryLanguage::ElasticsearchDsl,
        "solr" => QueryLanguage::Solr,
        _ => return Err(invalid),
    };
    let Some(Value::Object(query)) = payload.remove("query") else {
        return Err(invalid);
    };
    if !payload.is_empty() || !query.values().all(|v| v.valid(1)) {
        return Err(invalid);
    }
    Ok(ClientRequest::Query(QueryRequest {
        context,
        language,
        query,
    }))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TotalRelation {
    Eq,
    Gte,
}

pub struct Hit {
    pub id: Option<String>,
    pub fields: Object,
    pub sort_values: Option<Vec<Value>>,
}

impl Hit {
    fn into_value(self) -> Value {
        let mut hit = fields([("fields", Value::Object(self.fields))]);
        if let Some(id) = self.id {
            hit.insert("id".into(), Value::String(id));
        }
        if let Some(sort) = self.sort_values {
            hit.insert("sortValues".into(), Value::Array(sort));
        }
        Value::Object(hit)
    }
}

pub struct QueryResult {
    pub took: u64,
    pub total: u64,
    pub total_relation: TotalRelation,
    pub hits: Vec<Hit>,
}

impl QueryResult {
    /// The response inherits the validated request identity. No raw transport
    /// body or caller-supplied correlation fields enter the result.
    pub fn into_message(self, request: &QueryRequest) -> Result<Value, CoreError> {
        let context = request.context();
        let invalid = CoreError::new(ErrorCode::ParseError, Operation::Query);
        let resource = context.resource_name.as_deref().ok_or(invalid)?;
        if self.took > MAX_SAFE_INTEGER || self.total > MAX_SAFE_INTEGER {
            return Err(invalid);
        }
        let hits = Value::Array(self.hits.into_iter().map(Hit::into_value).collect());
        if !hits.valid(0) {
            return Err(invalid);
        }
        let relation = match self.total_relation {
            TotalRelation::Eq => "eq",
            TotalRelation::Gte => "gte",
        };
        Ok(envelope(
            "queryResult",
            fields([
                ("connectionId", context.connection_id.as_str().into()),
                ("resourceName", resource.into()),
                ("requestSeq", Value::Number(context.request_seq as f64)),
                ("took", Value::Number(self.took as f64)),
                ("total", Value::Number(self.total as f64)),
                ("totalRelation", relation.into()),
                ("hits", hits),
            ]),
        ))
    }
}

fn check_manifest(
    connection: &ConnectionMetadata,
    manifest: &CapabilityManifest,
) -> Result<(), CoreError> {
    manifest.validate()?;
    if manifest.engine_type != connection.engine_type()
        || !manifest.auth_schemes.contains(&connection.auth_type())
    {
        return Err(CoreError::invalid(Operation::Capabilities));
    }
    Ok(())
}

pub fn capabilities(
    connection: &ConnectionMetadata,
    manifest: &CapabilityManifest,
) -> Result<Value, CoreError> {
    check_manifest(connection, manifest)?;
    let mut flags = Object::new();
    for capability in Capability::ALL {
        let enabled = manifest.supports(capability);
        flags.insert(capability.as_str().into(), Value::Bool(enabled));
    }
    if !manifest.version_features.is_empty() {
        let features = manifest
            .version_features
            .iter()
            .map(|(k, v)| (k.clone(), Value::Bool(*v)))
            .collect();
        flags.insert("versionFeatures".into(), Value::Object(features));
    }
    Ok(envelope(
        "capabilities",
        fields([
            ("connectionId", connection.id().into()),
            ("engineType", connection.engine_type().as_str().into()),
            ("capabilities", Value::Object(flags)),
        ]),
    ))
}

/// Native metadata only. The host must authorize access to the lookup slot
/// and prompt for re-entry if a Basic credential is missing.
pub fn connection_metadata(connection: &ConnectionMetadata) -> Value {
    let record = &connection.record;
    let credential = match connection.credential_ref() {
        Some(reference) => Value::Object(fields([
            ("kind", "basic".into()),
            ("connectionId", reference.connection_id().into()),
        ])),
        None => Value::Null,
    };
    envelope(
        "connection",
        fields([
            ("id", connection.id().into()),
            ("name", record.name.as_str().into()),
            ("url", connection.endpoint().into()),
            ("engineType", connection.engine_type().as_str().into()),
            ("authType", connection.auth_type().as_str().into()),
            ("credentialRef", credential),
            (
                "folderId",
                record.folder_id.clone().map_or(Value::Null, Value::String),
            ),
            ("createdAt", record.created_at.as_str().into()),
            ("updatedAt", record.updated_at.as_str().into()),
        ]),
    )
}

/// Acknowledges a matching local request. Server task state is independent.
pub fn cancel_result(cancelled: bool) -> Value {
    envelope(
        "cancelResult",
        fields([("cancelled", Value::Bool(cancelled))]),
    )
}

pub fn error(error: CoreError) -> Value {
    envelope(
        "error",
        fields([
            ("code", error.code().as_str().into()),
            ("operation", error.operation().as_str().into()),
            ("message", error.message().into()),
        ]),
    )
}
