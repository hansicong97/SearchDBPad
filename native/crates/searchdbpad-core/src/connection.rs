use std::fmt;
use std::net::{Ipv4Addr, Ipv6Addr};

use crate::request::valid_id;
use crate::{CoreError, Operation};

#[derive(Clone, Copy, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum SearchEngineType {
    #[default]
    Elasticsearch,
    OpenSearch,
    Solr,
}

impl SearchEngineType {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Elasticsearch => "elasticsearch",
            Self::OpenSearch => "opensearch",
            Self::Solr => "solr",
        }
    }

    /// Only a missing engineType gets the legacy default.
    pub fn from_persisted(value: Option<&str>) -> Result<Self, CoreError> {
        match value {
            None | Some("elasticsearch") => Ok(Self::Elasticsearch),
            Some("opensearch") => Ok(Self::OpenSearch),
            Some("solr") => Ok(Self::Solr),
            Some(_) => Err(CoreError::invalid(Operation::Connection)),
        }
    }
}

impl fmt::Display for SearchEngineType {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum AuthType {
    None,
    Basic,
}

impl AuthType {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Basic => "basic",
        }
    }
}

/// A native lookup key derived from the connection. No caller-supplied
/// reference, username, password, path or vault contents are accepted.
#[derive(Clone, Copy, Eq, PartialEq)]
pub struct CredentialRef<'a> {
    connection_id: &'a str,
}

impl<'a> CredentialRef<'a> {
    pub fn connection_id(self) -> &'a str {
        self.connection_id
    }
}

/// Untrusted metadata. Avoid deriving Debug on raw inputs, including URLs.
#[derive(Clone, Eq, PartialEq)]
pub struct PersistedConnectionMetadata {
    pub id: String,
    pub name: String,
    pub endpoint: String,
    pub engine_type: Option<String>,
    pub auth_type: AuthType,
    pub folder_id: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

impl PersistedConnectionMetadata {
    pub fn new(
        id: impl Into<String>,
        name: impl Into<String>,
        endpoint: impl Into<String>,
        auth_type: AuthType,
    ) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            endpoint: endpoint.into(),
            engine_type: None,
            auth_type,
            folder_id: None,
            created_at: String::new(),
            updated_at: String::new(),
        }
    }

    pub fn normalize(self) -> Result<ConnectionMetadata, CoreError> {
        let engine_type = SearchEngineType::from_persisted(self.engine_type.as_deref())?;
        if !valid_id(&self.id)
            || self.folder_id.as_deref().is_some_and(|id| !valid_id(id))
            || self.name.trim().is_empty()
            || self.name.encode_utf16().count() > 64
            || self.name.chars().any(char::is_control)
            || !valid_endpoint(&self.endpoint)
        {
            return Err(CoreError::invalid(Operation::Connection));
        }
        Ok(ConnectionMetadata {
            record: self,
            engine_type,
        })
    }
}

/// Metadata is immutable after validation. Legacy normalization never writes
/// back to the store. The optional raw engine name stays private.
#[derive(Clone, Eq, PartialEq)]
pub struct ConnectionMetadata {
    pub(crate) record: PersistedConnectionMetadata,
    engine_type: SearchEngineType,
}

impl ConnectionMetadata {
    pub fn id(&self) -> &str {
        &self.record.id
    }

    pub fn endpoint(&self) -> &str {
        &self.record.endpoint
    }

    pub fn engine_type(&self) -> SearchEngineType {
        self.engine_type
    }

    pub fn auth_type(&self) -> AuthType {
        self.record.auth_type
    }

    pub fn credential_ref(&self) -> Option<CredentialRef<'_>> {
        match self.auth_type() {
            AuthType::None => None,
            AuthType::Basic => Some(CredentialRef {
                connection_id: self.id(),
            }),
        }
    }
}

// N1 accepts a conservative subset of HTTP base URLs, including proxy prefixes
// and bracketed IPv6. No userinfo, escapes, query, fragment or dot segments.
fn valid_endpoint(value: &str) -> bool {
    let Some((scheme, rest)) = value.split_once("://") else {
        return false;
    };
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        return false;
    }
    let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
    if !path.split('/').all(|part| {
        !matches!(part, "." | "..")
            && part
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-._~".contains(&b))
    }) {
        return false;
    }
    if let Some(ip) = authority.strip_prefix('[') {
        let Some((ip, suffix)) = ip.split_once(']') else {
            return false;
        };
        return ip.parse::<Ipv6Addr>().is_ok()
            && (suffix.is_empty() || suffix.strip_prefix(':').is_some_and(valid_port));
    }
    let host = match authority.split_once(':') {
        Some((host, port)) if valid_port(port) => host,
        Some(_) => return false,
        None => authority,
    };
    if host.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
        return host.parse::<Ipv4Addr>().is_ok();
    }
    host.len() <= 253
        && host.split('.').all(|label| {
            (1..=63).contains(&label.len())
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}

fn valid_port(value: &str) -> bool {
    value.bytes().all(|b| b.is_ascii_digit()) && value.parse::<u16>().is_ok_and(|port| port > 0)
}
