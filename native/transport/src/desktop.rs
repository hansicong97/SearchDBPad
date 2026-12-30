//! Desktop-only, closed set of commands. A normal N2 session never gets this
//! manifest. Write permission is revocable, tied to one successful hand-shake
//! and cannot be expressed in a V1 wire message, query or persisted setting.
use super::{error, json, Code, Op, Reply, Server, Session, Value};
use reqwest::{Method, RequestBuilder};
use searchdbpad_core::{Capability, CapabilitySet, SearchEngineType as Engine};
use std::sync::{Arc, Mutex, Weak};

mod inspect;
pub use crate::codec::parse_document;
pub use inspect::Inspect;
mod document;
mod revision;
pub use revision::{CurrentDocument, Revision};
mod manage;
mod transfer;
pub use transfer::{BatchResult, Document, Download, Import, ImportMode};
mod tasks;

/// Validate the same read-only request shape used for a normal desktop query.
/// The reserved parameter object is only meaningful in the local editor.
pub fn unresolved(value: &Value) -> bool {
    match value {
        Value::Object(map) => map.contains_key("$param") || map.values().any(unresolved),
        Value::Array(values) => values.iter().any(unresolved),
        _ => false,
    }
}
pub fn validate_query(body: &Value, solr: bool) -> Result<(), Value> {
    if unresolved(body) {
        return Err(invalid());
    }
    if solr {
        crate::query::solr_params(body).map(|_| ())
    } else {
        crate::query::desktop_filter(body)
    }
    .map_err(|c| error(c, Op::Query))
}

#[derive(Default)]
pub(crate) struct Access {
    pub(crate) desktop: bool,
    major: u32,
    minor: u32,
    grant: Mutex<Grant>,
}
#[derive(Default)]
struct Grant {
    current: Option<Arc<()>>,
    restricted: bool,
}
impl Access {
    pub(crate) fn can_expand(&self) -> bool {
        !self.grant.lock().unwrap().restricted
    }
    pub(crate) fn revoke(&self) {
        self.grant.lock().unwrap().current.take();
    }
    fn acquire(&self) -> Result<Weak<()>, Value> {
        self.grant
            .lock()
            .unwrap()
            .current
            .as_ref()
            .map(Arc::downgrade)
            .ok_or_else(denied)
    }
}

fn invalid() -> Value {
    error(Code::InvalidRequest, Op::Job)
}
fn malformed() -> Value {
    error(Code::ParseError, Op::Job)
}
fn unsupported() -> Value {
    error(Code::UnsupportedCapability, Op::Job)
}
fn failed() -> Value {
    error(Code::OperationFailed, Op::Job)
}
fn denied() -> Value {
    let mut v = error(Code::Conflict, Op::Job);
    v["payload"]["message"] = "当前为只读，或授权已失效。请重新核对连接与目标".into();
    v
}
fn require(condition: bool) -> Result<(), Value> {
    if condition {
        Ok(())
    } else {
        Err(invalid())
    }
}
fn only(value: &Value, keys: &[&str]) -> Result<(), Value> {
    require(
        value
            .as_object()
            .is_some_and(|obj| obj.keys().all(|k| keys.contains(&k.as_str()))),
    )
}
fn validate_task(task: &str) -> Result<(), Value> {
    let (name, id) = task.split_once(':').ok_or_else(invalid)?;
    require(
        !name.is_empty()
            && name.len() <= 128
            && name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
            && !id.is_empty()
            && id.len() <= 20
            && id.bytes().all(|b| b.is_ascii_digit()),
    )
}
fn object(value: &Value) -> Result<(), Value> {
    require(value.is_object())
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub enum Commit {
    #[default]
    Server,
    Soft,
    Hard,
}
impl Commit {
    pub fn label(self) -> &'static str {
        match self {
            Self::Server => "服务端默认",
            Self::Soft => "软提交",
            Self::Hard => "硬提交",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    CreateDocument,
    ReplaceDocument,
    DeleteDocument,
    CreateIndex,
    DeleteIndex,
    OpenIndex,
    CloseIndex,
    Settings,
    Mapping,
    Refresh,
    Flush,
    Merge,
    ClearCache,
    AddAlias,
    RemoveAlias,
    PutTemplate,
    DeleteTemplate,
    PutLegacyTemplate,
    DeleteLegacyTemplate,
    MoveShard,
    CancelAllocation,
    Reindex,
    UpdateByQuery,
    DeleteByQuery,
    CancelTask,
}
impl Action {
    pub fn label(self) -> &'static str {
        use Action::*;
        match self {
            CreateDocument => "新建文档",
            ReplaceDocument => "替换文档",
            DeleteDocument => "删除文档",
            CreateIndex => "创建索引",
            DeleteIndex => "删除索引",
            OpenIndex => "打开索引",
            CloseIndex => "关闭索引",
            Settings => "更新设置",
            Mapping => "更新映射",
            Refresh => "刷新索引",
            Flush => "刷盘",
            Merge => "强制合并",
            ClearCache => "清理缓存",
            AddAlias => "添加别名",
            RemoveAlias => "移除别名",
            PutTemplate => "保存模板",
            DeleteTemplate => "删除模板",
            PutLegacyTemplate => "保存旧版模板",
            DeleteLegacyTemplate => "删除旧版模板",
            MoveShard => "迁移分片",
            CancelAllocation => "取消分配",
            Reindex => "重建索引",
            UpdateByQuery => "按查询更新",
            DeleteByQuery => "按查询删除",
            CancelTask => "停止服务端任务",
        }
    }
    pub fn capability(self) -> Capability {
        use Action::*;
        match self {
            CreateDocument | ReplaceDocument | DeleteDocument => Capability::DocumentWrite,
            OpenIndex | CloseIndex => Capability::OpenCloseIndex,
            CreateIndex | DeleteIndex => Capability::IndexManagement,
            Mapping => Capability::Mappings,
            Settings => Capability::Settings,
            Refresh | Flush | Merge | ClearCache => Capability::Maintenance,
            AddAlias | RemoveAlias => Capability::Aliases,
            PutTemplate | DeleteTemplate | PutLegacyTemplate | DeleteLegacyTemplate => {
                Capability::IndexTemplates
            }
            MoveShard | CancelAllocation => Capability::ShardManagement,
            Reindex => Capability::Reindex,
            UpdateByQuery | DeleteByQuery => Capability::QueryMutation,
            CancelTask => Capability::Tasks,
        }
    }
    pub fn is_document(self) -> bool {
        self.capability() == Capability::DocumentWrite
    }
    pub fn is_template(self) -> bool {
        self.capability() == Capability::IndexTemplates
    }
    pub fn legacy(self) -> bool {
        matches!(self, Self::PutLegacyTemplate | Self::DeleteLegacyTemplate)
    }
    pub fn has_body(self) -> bool {
        use Action::*;
        matches!(
            self,
            CreateDocument
                | ReplaceDocument
                | CreateIndex
                | Mapping
                | Settings
                | Merge
                | ClearCache
                | AddAlias
                | PutTemplate
                | PutLegacyTemplate
                | MoveShard
                | CancelAllocation
                | Reindex
                | UpdateByQuery
                | DeleteByQuery
        )
    }
}

pub struct Command {
    pub action: Action,
    pub target: String,
    pub name: String,
    pub body: Value,
    pub commit: Commit,
    revision: Option<Revision>,
}

impl Command {
    pub fn new(action: Action, target: &str) -> Self {
        Self {
            action,
            target: target.into(),
            name: String::new(),
            body: json!({}),
            commit: Commit::default(),
            revision: None,
        }
    }
    pub fn named(mut self, name: &str) -> Self {
        self.name = name.into();
        self
    }
    pub fn against(mut self, revision: &Revision) -> Self {
        self.revision = Some(revision.clone());
        self
    }
    pub fn with(mut self, body: Value) -> Self {
        self.body = body;
        self
    }
    pub fn commit(mut self, commit: Commit) -> Self {
        self.commit = commit;
        self
    }
    pub fn confirmation(&self) -> &str {
        if self.action.is_template() || self.action == Action::CancelTask {
            &self.name
        } else if self.action == Action::Reindex {
            self.body["dest"]["index"].as_str().unwrap_or("")
        } else {
            &self.target
        }
    }
}

/// Neither Clone nor serializable. A retry needs a new review.
pub struct Prepared {
    server: Weak<Server>,
    grant: Weak<()>,
    command: Command,
}
impl Prepared {
    pub fn command(&self) -> &Command {
        &self.command
    }
    pub fn confirmation(&self) -> &str {
        self.command.confirmation()
    }
}

impl Session {
    fn desk(&self, id: &str) -> Result<Arc<Server>, Value> {
        let s = self.0.lock().unwrap().server(id)?;
        if !s.access.desktop {
            return Err(unsupported());
        }
        Ok(s)
    }
    /// Authentication and version detection already succeeded. A user who
    /// cannot enumerate the cluster may still query a known resource. In this
    /// case lock out writes for the remaining lifetime of the connection.
    pub async fn desktop_catalog(&self, id: &str) -> Result<Option<Vec<String>>, Value> {
        let server = self.desk(id)?;
        let names = match server.resources().await {
            Ok(items) => Some(items),
            Err(e) if e["payload"]["code"] == "auth_failed" => {
                let mut grant = server.access.grant.lock().unwrap();
                grant.current.take();
                grant.restricted = true;
                None
            }
            Err(e) => return Err(e),
        };
        self.current(&server, Value::Null)?;
        Ok(names)
    }

    pub fn valid_resource(&self, id: &str, name: &str) -> bool {
        self.desk(id).is_ok_and(|s| s.resource(name).is_ok())
    }

    pub fn valid_read_target(&self, id: &str, name: &str) -> bool {
        self.desk(id).is_ok_and(|s| s.read_target(name).is_ok())
    }

    pub fn enable_writes(&self, id: &str, endpoint: &str) -> Result<(), Value> {
        let state = self.0.lock().unwrap();
        let s = state.server(id)?;
        if !s.access.desktop
            || s.metadata.endpoint().trim_end_matches('/') != endpoint.trim_end_matches('/')
        {
            return Err(denied());
        }
        let mut grant = s.access.grant.lock().unwrap();
        if grant.restricted {
            return Err(denied());
        }
        grant.current = Some(Arc::new(()));
        Ok(())
    }
    pub fn read_only(&self) {
        if let Some(s) = &self.0.lock().unwrap().server {
            s.access.revoke();
        }
    }
    pub fn prepare(&self, id: &str, command: Command) -> Result<Prepared, Value> {
        let s = self.desk(id)?;
        let grant = s.access.acquire()?;
        s.validate(&command)?;
        Ok(Prepared {
            server: Arc::downgrade(&s),
            grant,
            command,
        })
    }
    pub async fn apply(&self, prepared: Prepared, typed: &str) -> Reply {
        require(!typed.is_empty() && typed == prepared.confirmation())?;
        let s = prepared.server.upgrade().ok_or_else(denied)?;
        self.current(&s, Value::Null)?;
        s.validate(&prepared.command)?;
        let authorization = Permit(&prepared.grant);
        authorization.check()?;
        let cmd = prepared.command;
        let value = if cmd.action.is_document() {
            s.write_doc(cmd, authorization).await?
        } else if matches!(
            cmd.action,
            Action::Reindex | Action::DeleteByQuery | Action::UpdateByQuery | Action::CancelTask
        ) {
            s.task(cmd, authorization).await?
        } else {
            s.manage(cmd, authorization).await?
        };
        self.current(&s, value)
    }
}

#[derive(Clone, Copy)]
struct Permit<'a>(&'a Weak<()>);
impl Permit<'_> {
    fn check(&self) -> Result<(), Value> {
        if self.0.upgrade().is_some() {
            Ok(())
        } else {
            Err(denied())
        }
    }
}

impl Server {
    pub(crate) fn enable_desktop(&mut self, version: &str) {
        use Capability::*;
        let mut parts = version.split(['.', '-', '+']);
        let number = |v: Option<&str>| v.and_then(|v| v.parse::<u32>().ok()).unwrap_or(0);
        self.access.desktop = true;
        self.access.major = number(parts.next());
        self.access.minor = number(parts.next());
        self.manifest.capabilities = if self.solr() {
            CapabilitySet::new([
                ResourceCatalog,
                Schema,
                DocumentQuery,
                DocumentWrite,
                BulkTransfer,
                ImportExport,
            ])
        } else {
            CapabilitySet::new(Capability::ALL)
        };
    }
    pub(crate) fn es6(&self) -> bool {
        self.access.major == 6 && self.metadata.engine_type() == Engine::Elasticsearch
    }
    pub(crate) fn supports_count_preference(&self) -> bool {
        self.access.desktop && self.solr() && self.access.major == 9
    }
    fn modern(&self) -> bool {
        self.metadata.engine_type() == Engine::OpenSearch
            || (self.access.major, self.access.minor) >= (7, 8)
    }
    fn changed(&self, method: Method, route: &str) -> RequestBuilder {
        self.client
            .request(method, self.route(route))
            .header("content-type", "application/json")
    }
    async fn write(&self, permit: Permit<'_>, req: RequestBuilder) -> Reply {
        // Check again after any intervening schema/metadata fetch.
        permit.check()?;
        let response = self.send(req, Op::Job).await?;
        if response["acknowledged"] == false
            || response["_shards"]["failed"]
                .as_u64()
                .is_some_and(|n| n > 0)
            || self.solr() && response["responseHeader"]["status"] != 0
        {
            return Err(failed());
        }
        Ok(response)
    }
    fn validate(&self, cmd: &Command) -> Result<(), Value> {
        use Action::*;
        let a = cmd.action;
        if !self.manifest.supports(a.capability()) {
            return Err(unsupported());
        }
        if !a.is_template() && a != CancelTask {
            self.resource(&cmd.target)?;
        }
        if a.is_template() {
            self.resource(&cmd.name)?;
            if !a.legacy() && !self.modern() {
                return Err(unsupported());
            }
        }
        require(cmd.name.len() <= 1024 && !cmd.name.chars().any(char::is_control))?;
        if cmd.body.to_string().len() > 2 * 1024 * 1024 {
            return Err(error(Code::PayloadTooLarge, Op::Job));
        }
        object(&cmd.body)?;
        if !a.has_body() {
            only(&cmd.body, &[])?;
        }
        if !self.solr() {
            require(cmd.commit == Commit::Server)?;
        }
        if matches!(a, ReplaceDocument | DeleteDocument) {
            cmd.revision
                .as_ref()
                .ok_or_else(invalid)?
                .check(self, cmd)?;
        } else {
            require(cmd.revision.is_none())?;
        }
        match a {
            CreateDocument | ReplaceDocument | DeleteDocument => {
                document::check_id(&cmd.name, a == CreateDocument)?
            }
            AddAlias | RemoveAlias => self.resource(&cmd.name)?,
            CancelTask => validate_task(&cmd.name)?,
            Reindex | UpdateByQuery | DeleteByQuery => tasks::validate(self, cmd)?,
            _ => {}
        }
        require(!cmd.confirmation().is_empty())?;
        if !a.is_document() && !matches!(a, CancelTask | Reindex | UpdateByQuery | DeleteByQuery) {
            manage::validate(cmd)?;
        }
        Ok(())
    }
}
