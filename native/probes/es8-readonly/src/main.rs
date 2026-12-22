//! Test-only vertical slice. No saved connections, configurable host, raw
//! query input or writes. The launcher owns a fresh node and fixture data.
use searchdbpad_core::{
    request::MAX_SAFE_INTEGER,
    wire::{self, ClientRequest, Hit, Object, QueryResult, TotalRelation, Value},
    AuthType, Capability, CapabilityManifest, CapabilitySet, PersistedConnectionMetadata,
    ResourceModel, SearchEngineType,
};
use serde_json::{json, Value as Json};
use std::{env, time::Duration};
use ureq::Agent;

type Check<T> = Result<T, &'static str>;
const CASE: &str = include_str!("../case.json");
const TARGET: &str = "sdbp-orders-c";

fn endpoint(port: &str, cluster: &str) -> Check<String> {
    let port = port.parse::<u16>().map_err(|_| "Invalid fixture port")?;
    if port < 1024
        || !cluster
            .strip_prefix("sdbp-")
            .is_some_and(|s| s.len() == 32 && s.bytes().all(|ch| ch.is_ascii_hexdigit()))
    {
        return Err("Not an isolated test run");
    }
    Ok(format!("http://127.0.0.1:{port}"))
}

// Only the compiled case and bounded responses from the isolated test node
// are decoded here. This is not the JSON parser for a public IPC endpoint.
fn decode(value: &Json) -> Check<Value> {
    Ok(match value {
        Json::Null => Value::Null,
        Json::Bool(b) => Value::Bool(*b),
        Json::String(s) => Value::from(s.as_str()),
        Json::Number(n) => {
            let x = n.as_f64().ok_or("Invalid numeric value")?;
            if !x.is_finite() || x.abs() > MAX_SAFE_INTEGER as f64 {
                return Err("Number outside the supported fixture range");
            }
            Value::Number(x)
        }
        Json::Array(a) => Value::Array(a.iter().map(decode).collect::<Check<_>>()?),
        Json::Object(o) => Value::Object(
            o.iter()
                .map(|(k, v)| Ok((k.clone(), decode(v)?)))
                .collect::<Check<_>>()?,
        ),
    })
}

fn encode(value: &Value) -> Json {
    match value {
        Value::Null => Json::Null,
        Value::Bool(b) => json!(b),
        Value::Number(n) if n.fract() == 0.0 => json!(*n as i64),
        Value::Number(n) => json!(n),
        Value::String(s) => json!(s),
        Value::Array(a) => Json::Array(a.iter().map(encode).collect()),
        Value::Object(o) => to_json(o),
    }
}

fn to_json(object: &Object) -> Json {
    Json::Object(object.iter().map(|(k, v)| (k.clone(), encode(v))).collect())
}

fn read(agent: &Agent, url: &str, source: Option<&Json>) -> Check<Json> {
    let mut request = agent.get(url).header("Accept", "application/json");
    if let Some(body) = source {
        request = request
            .query("source_content_type", "application/json")
            .query("source", body.to_string());
    }
    let mut res = request.call().map_err(|_| "Test node request failed")?;
    if !res.status().is_success() {
        return Err("Unexpected test node status");
    }
    let bytes = res
        .body_mut()
        .with_config()
        .limit(1_048_576)
        .read_to_vec()
        .map_err(|_| "Invalid or oversized test response")?;
    serde_json::from_slice(&bytes).map_err(|_| "Invalid response JSON")
}

fn normalize(res: &Json) -> Check<QueryResult> {
    let hits = &res["hits"];
    let total_relation = match hits["total"]["relation"].as_str() {
        Some("eq") => TotalRelation::Eq,
        Some("gte") => TotalRelation::Gte,
        _ => return Err("Invalid total relation"),
    };
    let mut rows = vec![];
    for hit in hits["hits"].as_array().ok_or("Missing hits")? {
        let Value::Object(fields) = decode(&hit["_source"])? else {
            return Err("Missing source");
        };
        let Value::Array(values) = decode(&hit["sort"])? else {
            return Err("Missing sort values");
        };
        rows.push(Hit {
            id: Some(hit["_id"].as_str().ok_or("Missing fixture ID")?.to_owned()),
            fields,
            sort_values: Some(values),
        });
    }
    Ok(QueryResult {
        took: res["took"].as_u64().ok_or("Missing took")?,
        total: hits["total"]["value"].as_u64().ok_or("Missing total")?,
        total_relation,
        hits: rows,
    })
}

fn probe(port: &str, cluster: &str, id: &str) -> Check<Json> {
    let url = endpoint(port, cluster)?;
    let connection = PersistedConnectionMetadata::new(id, "ES 8 test", &url, AuthType::None)
        .normalize()
        .map_err(|_| "Invalid test connection")?;
    let manifest = CapabilityManifest::new(
        SearchEngineType::Elasticsearch,
        "ES 8",
        "elasticsearch",
        "1.0.0",
        ["8.x"],
        [AuthType::None],
        ResourceModel::Index,
        CapabilitySet::new([
            Capability::ResourceCatalog,
            Capability::Schema,
            Capability::DocumentQuery,
        ]),
    );
    let mut case: Json = serde_json::from_str(CASE).map_err(|_| "Invalid built-in case")?;
    case["payload"]["connectionId"] = json!(id);
    let ClientRequest::Query(request) =
        wire::decode(decode(&case)?).map_err(|_| "Rejected query")?
    else {
        return Err("Expected query");
    };
    if request.context().resource_name.as_deref() != Some(TARGET) {
        return Err("Invalid fixture target");
    }
    let query = to_json(
        request
            .checked_query(&connection, &manifest)
            .map_err(|_| "Unsupported query")?,
    );
    let agent: Agent = Agent::config_builder()
        .proxy(None)
        .max_redirects(0)
        .timeout_global(Some(Duration::from_secs(10)))
        .build()
        .into();
    let server = read(&agent, &format!("{url}/"), None)?;
    let version = server["version"]["number"]
        .as_str()
        .ok_or("Missing ES version")?;
    if server["cluster_name"] != cluster || !version.starts_with("8.") {
        return Err("Unexpected test server");
    }
    let list = read(
        &agent,
        &format!("{url}/_cat/indices/sdbp-orders-*?format=json&h=index"),
        None,
    )?;
    let mut resources: Vec<&str> = list
        .as_array()
        .ok_or("Missing indices")?
        .iter()
        .map(|row| row["index"].as_str().ok_or("Missing name"))
        .collect::<Check<_>>()?;
    resources.sort_unstable();
    let mapping = read(&agent, &format!("{url}/{TARGET}/_mapping"), None)?;
    let properties = mapping[TARGET]["mappings"]["properties"]
        .as_object()
        .ok_or("Missing mapping")?;
    let fields: Vec<_> = properties
        .iter()
        .map(|(name, spec)| json!({"name":name, "type":spec["type"]}))
        .collect();
    let result = read(&agent, &format!("{url}/{TARGET}/_search"), Some(&query))?;
    let reply = normalize(&result)?
        .into_message(&request)
        .map_err(|_| "Rejected result")?;
    Ok(
        json!({"version":version, "resources":resources, "fields":fields, "query":query, "reply":encode(&reply)}),
    )
}

fn main() -> Check<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    let [port, cluster, id] = args.as_slice() else {
        return Err("Expected isolated launcher arguments");
    };
    println!("{}", probe(port, cluster, id)?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restricts_target_and_denies_invalid_identity_before_network_access() {
        let id = "sdbp-0123456789abcdef0123456789abcdef";
        assert_eq!(endpoint("19281", id).unwrap(), "http://127.0.0.1:19281");
        assert!(endpoint("19281", "production").is_err());
        assert!(endpoint("8080/other", id).is_err());
        assert!(endpoint("localhost:9200", id).is_err());
        assert!(endpoint("443", id).is_err());
    }

    #[test]
    fn validates_wire_and_preserves_ordered_sort_values_and_lower_bound() {
        let case = serde_json::from_str(CASE).unwrap();
        assert_eq!(encode(&decode(&case).unwrap()), case);
        let request = wire::decode(decode(&case).unwrap()).unwrap();
        let ClientRequest::Query(request) = request else {
            panic!()
        };
        let mut body = json!({"took": 4, "hits": {"total":{"value":23,"relation":"gte"},
            "hits":[{"_id":"0001","_source":{"sku":"000777"},"sort":[9,"x"]}]}});
        let result = normalize(&body).unwrap().into_message(&request).unwrap();
        let value = encode(&result);
        let payload = &value["payload"];
        assert_eq!(payload["totalRelation"], "gte");
        assert_eq!(payload["resourceName"], TARGET);
        assert_eq!(payload["hits"][0]["sortValues"], json!([9, "x"]));
        body["hits"]["total"]["relation"] = json!("unknown");
        assert!(normalize(&body).is_err());
        assert!(decode(&json!(9_007_199_254_740_993u64)).is_err());
    }
}
