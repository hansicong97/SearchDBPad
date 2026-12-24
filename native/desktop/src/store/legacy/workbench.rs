//! Explicit copy of selected Electron metadata and schema 2 query records.
//! Connection IDs are resolved only within this selection. A duplicate
//! connection is never a destination, even if its name and URL match.
use super::{Backup, Counts, Failure, Library, Result, Text};
use crate::{
    query,
    store::{
        Condition, Draft, Entry, History, Outcome, entries::check_record_capacity, key, sensitive,
    },
};
use serde::Deserialize;
use serde_json::value::RawValue;
use std::collections::{BTreeMap, BTreeSet};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

fn accept_once<T>(dest: &mut Option<T>, source: Option<T>) -> Result<()> {
    if let Some(v) = source
        && dest.replace(v).is_some()
    {
        return Err(Failure::Format);
    }
    Ok(())
}

impl Backup {
    pub(super) fn add(&mut self, buf: &[u8]) -> Result<()> {
        let input = buf.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(buf);
        let other: Self = serde_json::from_slice(input).map_err(|_| Failure::Format)?;
        let records =
            other.drafts.is_some() || other.history.is_some() || other.preferences.is_some();
        if records
            && !(other.schema_version == Some(2)
                && other.drafts.is_some()
                && other.history.is_some()
                && other.preferences.is_some())
        {
            return Err(Failure::Format);
        }
        if !records
            && other.folders.is_none()
            && other.connections.is_none()
            && other.favorites.is_none()
            && other.theme.is_none()
            && other.state.is_none()
        {
            return Err(Failure::Format);
        }
        if let Some(state) = other.state {
            if other.version != Some(1) {
                return Err(Failure::Format);
            }
            accept_once(&mut self.theme, Some(state.mode))?;
        }
        accept_once(&mut self.theme, other.theme)?;
        accept_once(&mut self.connections, other.connections)?;
        accept_once(&mut self.folders, other.folders)?;
        accept_once(&mut self.favorites, other.favorites)?;
        accept_once(&mut self.drafts, other.drafts)?;
        accept_once(&mut self.history, other.history)?;
        accept_once(&mut self.preferences, other.preferences)?;
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Settings {
    connection_id: String,
    // Type-check the source, but never opt a new profile into recording.
    #[serde(rename = "persistDrafts")]
    _persist_drafts: bool,
    #[serde(rename = "history")]
    _history: History,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Form {
    Simple {
        field: String,
        operator: String,
        value: String,
    },
    Solr {
        q: String,
        fq: Vec<String>,
        sort: String,
        start: String,
        rows: String,
    },
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Tab {
    schema_version: u32,
    id: String,
    connection_id: String,
    query_language: String,
    resource_name: String,
    target_name: Option<String>,
    title: String,
    active: bool,
    position: u32,
    kind: String,
    dsl: Option<String>,
    form: Option<Form>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Record {
    schema_version: u32,
    id: String,
    connection_id: String,
    query_language: String,
    resource_name: String,
    title: Option<String>,
    source: String,
    started_at: String,
    status: Outcome,
    query: Box<RawValue>,
    dsl: Option<String>,
    #[serde(default)]
    query_omitted: bool,
    client_duration_ms: Option<u64>,
    server_took: Option<u64>,
    total: Option<u64>,
    total_relation: Option<String>,
}

type Mapping = BTreeMap<String, Option<String>>;
fn check(owner: &str, db: &Library, language: &str, target: &str) -> Result<bool> {
    let solr = db.profile(owner)?.address.engine == 2;
    if language != if solr { "solr" } else { "elasticsearch-dsl" }
        || target.trim().is_empty()
        || target.chars().any(char::is_control)
    {
        return Err(Failure::LegacyOwner);
    }
    if sensitive(target) {
        return Err(Failure::Sensitive);
    }
    Ok(solr)
}

impl Tab {
    fn convert(self, solr: bool) -> Result<Text> {
        let mut text = Text {
            title: self.title,
            target: self.resource_name,
            active: self.active,
            ..Text::default()
        };
        match (solr, self.kind.as_str(), self.form, self.dsl) {
            (false, "dsl", None, Some(body)) => {
                text.body = body;
                if let Some(target) = self.target_name {
                    text.target = target;
                }
            }
            (
                false,
                "simple",
                Some(Form::Simple {
                    field,
                    operator,
                    value,
                }),
                None,
            ) => {
                let op = query::OPERATORS
                    .iter()
                    .position(|&o| o == operator)
                    .ok_or(Failure::Format)?;
                // A half-typed number or missing field must be recoverable,
                // never silently replaced by an executable match-all query.
                text.body = query::simple(&field, &operator, &value).unwrap_or_default();
                text.condition = Some(Box::new(Condition {
                    field,
                    operator: op,
                    value,
                    count: "20".into(),
                    ..Default::default()
                }));
            }
            (
                true,
                "solr",
                Some(Form::Solr {
                    q,
                    fq,
                    sort,
                    start,
                    rows,
                }),
                None,
            ) => {
                if fq.iter().any(|s| s.contains(['\r', '\n'])) {
                    return Err(Failure::Format);
                }
                let filters = fq.join("\n");
                text.body = query::solr(&q, &filters, &sort, &start, &rows).unwrap_or_default();
                text.condition = Some(Box::new(Condition {
                    field: q,
                    value: start,
                    count: rows,
                    order: sort,
                    filters,
                    operator: 0,
                }));
            }
            _ => return Err(Failure::Format),
        }
        text.from_form = text.condition.is_some();
        text.validate()?;
        Ok(text)
    }
}
impl Record {
    fn convert(self, owner: &str, solr: bool) -> Result<Entry> {
        let from_form = match self.source.as_str() {
            "simple" => true,
            "dsl" if !solr => false,
            _ => return Err(Failure::Format),
        };
        let mut text = Text {
            target: self.resource_name,
            from_form,
            ..Text::default()
        };
        if !self.query_omitted {
            let raw = self.query.get();
            if !raw.starts_with('{') || !raw.ends_with('}') {
                return Err(Failure::Format);
            }
            if sensitive(raw) {
                return Err(Failure::Sensitive);
            }
            text.body = self.dsl.unwrap_or_else(|| raw.to_owned());
            text.title = self.title.unwrap_or_default();
        }
        text.validate()?;
        let lower_bound = match self.total_relation.as_deref() {
            Some("eq") | None => false,
            Some("gte") => self.total.is_some(),
            _ => return Err(Failure::Format),
        };
        let started = OffsetDateTime::parse(&self.started_at, &Rfc3339)
            .map_err(|_| Failure::Format)?
            .unix_timestamp();
        Ok(Entry {
            owner: owner.to_owned(),
            id: key(),
            started,
            text,
            lower_bound,
            outcome: if self.status == Outcome::Running {
                Outcome::Interrupted
            } else {
                self.status
            },
            elapsed: self.client_duration_ms.unwrap_or_default(),
            server_ms: self.server_took,
            total: self.total,
        })
    }
}

pub(super) fn restore(
    db: &mut Library,
    mapping: &Mapping,
    settings: Option<Vec<Settings>>,
    tabs: Option<Vec<Tab>>,
    rows: Option<Vec<Record>>,
    stats: &mut Counts,
) -> Result<()> {
    let Some(settings) = settings else {
        return Ok(());
    };
    let mut seen = BTreeSet::new();
    for setting in settings {
        if !mapping.contains_key(&setting.connection_id) || !seen.insert(setting.connection_id) {
            return Err(Failure::LegacyOwner);
        }
    }
    let mut tabs = tabs.ok_or(Failure::Format)?;
    let rows = rows.ok_or(Failure::Format)?;
    if tabs.len() > 100 || rows.len() > 500 {
        return Err(Failure::Capacity);
    }
    seen.clear();
    tabs.sort_by(|a, b| {
        (&a.resource_name, &a.kind, a.position).cmp(&(&b.resource_name, &b.kind, b.position))
    });
    let mut groups = BTreeMap::<String, Vec<Text>>::new();
    for tab in tabs {
        if tab.schema_version != 2 || tab.id.is_empty() || !seen.insert(tab.id.clone()) {
            return Err(Failure::Format);
        }
        let Some(owner) = mapping
            .get(&tab.connection_id)
            .ok_or(Failure::LegacyOwner)?
        else {
            stats.duplicates += 1;
            continue;
        };
        let solr = check(owner, db, &tab.query_language, &tab.resource_name)?;
        groups
            .entry(owner.clone())
            .or_default()
            .push(tab.convert(solr)?);
        stats.drafts += 1;
    }
    for (owner, mut tabs) in groups {
        let active = tabs.iter().position(|t| t.active).unwrap_or_default();
        for (i, t) in tabs.iter_mut().enumerate() {
            t.active = i == active;
        }
        db.drafts.push(Draft { owner, tabs });
    }
    seen.clear();
    for row in rows {
        if row.schema_version != 2 || row.id.is_empty() || !seen.insert(row.id.clone()) {
            return Err(Failure::Format);
        }
        let Some(owner) = mapping
            .get(&row.connection_id)
            .ok_or(Failure::LegacyOwner)?
        else {
            stats.duplicates += 1;
            continue;
        };
        let solr = check(owner, db, &row.query_language, &row.resource_name)?;
        db.history.push(row.convert(owner, solr)?);
        stats.history += 1;
    }
    check_record_capacity(db)
}
