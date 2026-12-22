use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use crate::connection::{AuthType, SearchEngineType};
use crate::{CoreError, Operation};

/// Product-level capability identifiers. The names match the current
/// engine-neutral TypeScript manifest fields so a future native bridge can
/// translate them without engine-specific knowledge.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum Capability {
    ResourceCatalog,
    DocumentQuery,
    DocumentWrite,
    Schema,
    IndexManagement,
    BulkTransfer,
    Tasks,
    Indices,
    Mappings,
    Settings,
    Aliases,
    IndexTemplates,
    DslQuery,
    SimpleQuery,
    ImportExport,
    OpenCloseIndex,
    ShardManagement,
    Maintenance,
    DeepPagination,
    Reindex,
    QueryMutation,
}

impl Capability {
    /// All stable capabilities in manifest order.
    pub const ALL: [Self; 21] = [
        Self::ResourceCatalog,
        Self::DocumentQuery,
        Self::DocumentWrite,
        Self::Schema,
        Self::IndexManagement,
        Self::BulkTransfer,
        Self::Tasks,
        Self::Indices,
        Self::Mappings,
        Self::Settings,
        Self::Aliases,
        Self::IndexTemplates,
        Self::DslQuery,
        Self::SimpleQuery,
        Self::ImportExport,
        Self::OpenCloseIndex,
        Self::ShardManagement,
        Self::Maintenance,
        Self::DeepPagination,
        Self::Reindex,
        Self::QueryMutation,
    ];

    /// Return the stable camelCase identifier used by the current manifest.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ResourceCatalog => "resourceCatalog",
            Self::DocumentQuery => "documentQuery",
            Self::DocumentWrite => "documentWrite",
            Self::Schema => "schema",
            Self::IndexManagement => "indexManagement",
            Self::BulkTransfer => "bulkTransfer",
            Self::Tasks => "tasks",
            Self::Indices => "indices",
            Self::Mappings => "mappings",
            Self::Settings => "settings",
            Self::Aliases => "aliases",
            Self::IndexTemplates => "indexTemplates",
            Self::DslQuery => "dslQuery",
            Self::SimpleQuery => "simpleQuery",
            Self::ImportExport => "importExport",
            Self::OpenCloseIndex => "openCloseIndex",
            Self::ShardManagement => "shardManagement",
            Self::Maintenance => "maintenance",
            Self::DeepPagination => "deepPagination",
            Self::Reindex => "reindex",
            Self::QueryMutation => "queryMutation",
        }
    }

    /// Look up a stable capability identifier.
    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|capability| capability.as_str() == value)
    }
}

impl fmt::Display for Capability {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// A deterministic set of enabled capabilities.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct CapabilitySet {
    supported: BTreeSet<Capability>,
}

impl CapabilitySet {
    pub fn new(capabilities: impl IntoIterator<Item = Capability>) -> Self {
        Self {
            supported: capabilities.into_iter().collect(),
        }
    }

    pub fn supports(&self, capability: Capability) -> bool {
        self.supported.contains(&capability)
    }

    /// Resolve a named capability only when the manifest enables it.
    pub fn lookup(&self, name: &str) -> Option<Capability> {
        Capability::parse(name).filter(|capability| self.supports(*capability))
    }

    pub fn is_empty(&self) -> bool {
        self.supported.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = &Capability> {
        self.supported.iter()
    }
}

/// Resource model exposed by an adapter manifest.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum ResourceModel {
    Index,
    Collection,
    Mixed,
}

/// Versioned metadata that declares what an adapter can do. This is metadata
/// only. It does not contain adapter implementations or network behavior.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CapabilityManifest {
    pub manifest_version: u32,
    pub adapter_version: String,
    pub engine_type: SearchEngineType,
    pub display_name: String,
    pub protocol_family: String,
    pub supported_versions: Vec<String>,
    pub auth_schemes: Vec<AuthType>,
    pub resource_model: ResourceModel,
    pub capabilities: CapabilitySet,
    pub version_features: BTreeMap<String, bool>,
}

impl CapabilityManifest {
    /// Construct a version-one manifest. Version-derived flags can be added to
    /// `version_features` after construction without changing the capability
    /// identifiers.
    #[allow(clippy::too_many_arguments)]
    pub fn new<I, S, A>(
        engine_type: SearchEngineType,
        display_name: impl Into<String>,
        protocol_family: impl Into<String>,
        adapter_version: impl Into<String>,
        supported_versions: I,
        auth_schemes: A,
        resource_model: ResourceModel,
        capabilities: CapabilitySet,
    ) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
        A: IntoIterator<Item = AuthType>,
    {
        Self {
            manifest_version: 1,
            adapter_version: adapter_version.into(),
            engine_type,
            display_name: display_name.into(),
            protocol_family: protocol_family.into(),
            supported_versions: supported_versions.into_iter().map(Into::into).collect(),
            auth_schemes: auth_schemes.into_iter().collect(),
            resource_model,
            capabilities,
            version_features: BTreeMap::new(),
        }
    }

    pub fn validate(&self) -> Result<(), CoreError> {
        let invalid = |s: &String| s.trim().is_empty() || s.chars().any(char::is_control);
        if self.manifest_version != 1
            || invalid(&self.display_name)
            || invalid(&self.adapter_version)
            || invalid(&self.protocol_family)
            || self.supported_versions.is_empty()
            || self.supported_versions.iter().any(invalid)
            || self.auth_schemes.is_empty()
            || self.version_features.keys().any(invalid)
        {
            return Err(CoreError::invalid(Operation::Capabilities));
        }
        Ok(())
    }

    pub fn supports(&self, capability: Capability) -> bool {
        self.capabilities.supports(capability)
    }

    /// Resolve a named capability from this manifest.
    pub fn lookup(&self, name: &str) -> Option<Capability> {
        self.capabilities.lookup(name)
    }
}
