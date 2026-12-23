//! One immutable endpoint and Basic credential pair per successful probe.
//! No renderer-provided URL, headers or route may accompany a query.
use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::Duration;

use crate::codec::{error, parse, public};
use crate::Reply;
use reqwest::{redirect, Client, RequestBuilder, Url};
use searchdbpad_core::{
    AuthType, Capability, CapabilityManifest, CapabilitySet, ConnectionMetadata, ErrorCode as Code,
    Operation as Op, PersistedConnectionMetadata, ResourceModel, SearchEngineType as Engine,
};
use serde_json::Value;

const MAX_RESPONSE: usize = 8 * 1024 * 1024;

pub(crate) struct Server {
    pub(crate) metadata: ConnectionMetadata,
    pub(crate) manifest: CapabilityManifest,
    pub(crate) kind: &'static str,
    pub(crate) unique_keys: Mutex<BTreeMap<String, String>>,
    client: Client,
    auth: Option<(String, String)>,
}

fn manifest(engine: Engine) -> CapabilityManifest {
    use Capability::*;
    let mut flags = vec![ResourceCatalog, Schema, DocumentQuery];
    if engine != Engine::Solr {
        flags.extend([Indices, Mappings, DslQuery]);
    }
    let versions: &[&str] = match engine {
        Engine::Elasticsearch => &["6.x", "7.x", "8.x", "9.x"],
        Engine::OpenSearch => &["1.x", "2.x"],
        Engine::Solr => &["8.x", "9.x"],
    };
    let solr = engine == Engine::Solr;
    CapabilityManifest::new(
        engine,
        engine.as_str(),
        if solr { "solr-rest" } else { "es-rest" },
        env!("CARGO_PKG_VERSION"),
        versions.iter().copied(),
        [AuthType::None, AuthType::Basic],
        if solr {
            ResourceModel::Mixed
        } else {
            ResourceModel::Index
        },
        CapabilitySet::new(flags),
    )
}

fn network(err: reqwest::Error, op: Op) -> Value {
    error(
        if err.is_timeout() {
            Code::Timeout
        } else {
            Code::NetworkError
        },
        op,
    )
}

fn http(status: u16, op: Op) -> Value {
    let code = match status {
        400 | 422 => Code::InvalidRequest,
        401 | 403 => Code::AuthFailed,
        404 => Code::ResourceNotFound,
        408 | 504 => Code::Timeout,
        409 => Code::Conflict,
        413 => Code::PayloadTooLarge,
        429 => Code::RateLimited,
        _ => Code::HttpError,
    };
    let mut e = error(code, op);
    if status == 403 {
        e["payload"]["message"] = "当前账号无权执行此操作，请检查资源权限".into();
    }
    e
}

impl Server {
    pub(crate) fn new(input: &str) -> Result<Self, Value> {
        let invalid = || error(Code::InvalidRequest, Op::Connection);
        let parsed = parse(input)?;
        let data = parsed.as_object().ok_or_else(invalid)?;
        if data.keys().any(|k| {
            !matches!(
                k.as_str(),
                "connectionId" | "engineType" | "url" | "username" | "password"
            )
        }) {
            return Err(invalid());
        }
        let field = |name: &str| data.get(name).and_then(Value::as_str).ok_or_else(invalid);
        let auth = match (data.get("username"), data.get("password")) {
            (None, None) => None,
            (Some(Value::String(u)), Some(Value::String(p)))
                if !u.trim().is_empty()
                    && !u.contains(':')
                    && !p.is_empty()
                    && !u.chars().chain(p.chars()).any(char::is_control) =>
            {
                Some((u.clone(), p.clone()))
            }
            _ => return Err(invalid()),
        };
        let mut info = PersistedConnectionMetadata::new(
            field("connectionId")?,
            "Preview",
            field("url")?,
            if auth.is_some() {
                AuthType::Basic
            } else {
                AuthType::None
            },
        );
        info.engine_type = Some(field("engineType")?.into());
        let metadata = info.normalize().map_err(public)?;
        let url = Url::parse(metadata.endpoint()).map_err(|_| invalid())?;
        if url.scheme() != "https"
            && !matches!(url.host_str(), Some("127.0.0.1" | "[::1]" | "localhost"))
        {
            return Err(invalid());
        }
        let client = Client::builder()
            .no_proxy()
            .redirect(redirect::Policy::none())
            .connect_timeout(Duration::from_secs(6))
            .timeout(Duration::from_secs(30))
            .http1_only()
            .build()
            .map_err(|e| network(e, Op::Connection))?;
        Ok(Self {
            manifest: manifest(metadata.engine_type()),
            metadata,
            client,
            auth,
            kind: "index",
            unique_keys: Mutex::default(),
        })
    }

    pub(crate) fn solr(&self) -> bool {
        self.metadata.engine_type() == Engine::Solr
    }

    pub(crate) fn resource(&self, name: &str) -> Result<(), Value> {
        let allowed = |c: char| {
            (if self.solr() {
                c.is_ascii_alphanumeric()
            } else {
                c.is_alphanumeric()
            }) || "-._".contains(c)
        };
        if !matches!(name, "" | "." | "..")
            && name.len() <= 255
            && name.chars().all(allowed)
            && (self.solr() || !name.starts_with('_'))
        {
            Ok(())
        } else {
            Err(error(Code::InvalidRequest, Op::Query))
        }
    }

    fn route(&self, path: &str) -> String {
        format!("{}{path}", self.metadata.endpoint().trim_end_matches('/'))
    }

    pub(crate) fn get(&self, path: &str) -> RequestBuilder {
        self.client.get(self.route(path))
    }
    pub(crate) fn search(&self, name: &str, body: &Value) -> RequestBuilder {
        self.client
            .post(self.route(&format!("/{name}/_search")))
            .header("content-type", "application/json")
            .body(body.to_string())
    }

    pub(crate) async fn send(&self, mut req: RequestBuilder, op: Op) -> Reply {
        if let Some((user, pass)) = &self.auth {
            req = req.basic_auth(user, Some(pass));
        }
        let mut res = req
            .header("accept", "application/json")
            .send()
            .await
            .map_err(|e| network(e, op))?;
        if !res.status().is_success() {
            return Err(http(res.status().as_u16(), op));
        }
        let large = || error(Code::PayloadTooLarge, op);
        if res
            .content_length()
            .is_some_and(|n| n > MAX_RESPONSE as u64)
        {
            return Err(large());
        }
        let mut buf = Vec::new();
        while let Some(chunk) = res.chunk().await.map_err(|e| network(e, op))? {
            if buf.len() + chunk.len() > MAX_RESPONSE {
                return Err(large());
            }
            buf.extend_from_slice(&chunk);
        }
        serde_json::from_slice(&buf).map_err(|_| error(Code::ParseError, op))
    }

    pub(crate) async fn detect(&mut self) -> Result<String, Value> {
        let route = if self.solr() {
            "/admin/info/system?wt=json"
        } else {
            "/"
        };
        let body = self.send(self.get(route), Op::Connection).await?;
        let unsupported = || error(Code::UnsupportedCapability, Op::Connection);
        let version = if self.solr() {
            self.kind = if body["mode"] == "solrcloud" {
                "collection"
            } else {
                "core"
            };
            &body["lucene"]["solr-spec-version"]
        } else {
            let os = body["version"]["distribution"] == "opensearch";
            if os != (self.metadata.engine_type() == Engine::OpenSearch) {
                return Err(unsupported());
            }
            &body["version"]["number"]
        };
        let version = version.as_str().ok_or_else(unsupported)?;
        let numbers = version
            .split(['-', '+'])
            .next()
            .unwrap_or("")
            .split('.')
            .collect::<Vec<_>>();
        if !(2..=3).contains(&numbers.len())
            || !numbers.iter().all(|n| n.parse::<u32>().is_ok())
            || !self
                .manifest
                .supported_versions
                .contains(&format!("{}.x", numbers[0]))
            || version.len() > 64
            || !version
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-._+".contains(&b))
        {
            return Err(unsupported());
        }
        Ok(version.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn credentials_are_paired_and_tied_to_a_valid_base() {
        for url in [
            "http://example.test",
            "http://127.0.0.1@host",
            "https://example.test/../internal",
            "https://example.test/?x",
            "http://127.0.0.1/#",
        ] {
            let input = serde_json::json!({"connectionId":"a","engineType":"elasticsearch","url":url,"username":"user","password":"sensitive-value"});
            let err = Server::new(&input.to_string()).err().unwrap();
            assert_eq!(err["payload"]["code"], "invalid_request");
            assert!(!err.to_string().contains("sensitive-value"));
        }
        assert!(Server::new(r#"{"connectionId":"c","engineType":"solr","url":"http://localhost/solr","username":"u"}"#).is_err());
    }
    #[test]
    fn unsafe_resources_are_not_routes() {
        let server = Server::new(
            r#"{"connectionId":"c","engineType":"elasticsearch","url":"http://127.0.0.1:9200"}"#,
        )
        .unwrap();
        for bad in [
            ".",
            "..",
            "orders%2f",
            "a/b",
            "x?y",
            "*",
            "a,b",
            "_all",
            "x#z",
        ] {
            assert!(server.resource(bad).is_err());
        }
        assert!(server.resource("订单_2026-12").is_ok());
        assert!(!server.manifest.supports(Capability::DocumentWrite));
    }
}
