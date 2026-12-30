use super::{Failure, Library, Result, key, label};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;
use time::OffsetDateTime;

const BODY: usize = 256 * 1024;
const MIB: usize = 1024 * 1024;
const RECORDS: usize = 500;

pub fn sensitive(text: &str) -> bool {
    static UNESCAPE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)\\u([a-f0-9]{4})").unwrap());
    static SECRET: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
        r"(?i)(?:^|[^a-z0-9])(?:pass(?:word|phrase|wd)?|api[-_ ]?key|authorization|(?:access[-_ ]?|refresh[-_ ]?|id[-_ ]?)?token|(?:client[-_ ]?)?secret|credentials?|private[-_ ]?key|access[-_ ]?key)(?:$|[^a-z0-9])|[a-z][a-z0-9+.-]*://[^\s/]+@|\b(?:bearer|basic)\s+[a-z0-9+/_.=-]+|-----BEGIN [^-\r\n]*PRIVATE KEY-----"
    ).unwrap()
    });
    let decoded = UNESCAPE.replace_all(text, |c: &regex::Captures<'_>| {
        u32::from_str_radix(&c[1], 16)
            .ok()
            .and_then(char::from_u32)
            .unwrap_or('\u{FFFD}')
            .to_string()
    });
    SECRET.is_match(&decoded.replace("\\/", "/"))
}

#[derive(Clone, Default, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum History {
    #[default]
    Off,
    Summary,
    Full,
}

#[derive(Clone, Default, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Preferences {
    pub drafts: bool,
    pub history: History,
}

/// A partially edited condition is a draft only. It never replaces the
/// editor text sent to the service or becomes part of a history entry.
#[derive(Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Condition {
    pub field: String,
    pub operator: usize,
    pub value: String,
    pub count: String,
    pub order: String,
    pub filters: String,
}
impl Condition {
    fn parts(&self) -> [&str; 5] {
        [
            &self.field,
            &self.value,
            &self.count,
            &self.order,
            &self.filters,
        ]
    }
    fn size(&self) -> usize {
        self.parts().iter().map(|s| s.len()).sum::<usize>() + 96
    }
    fn validate(&self) -> Result<()> {
        if self.operator >= crate::query::OPERATORS.len() || self.size() > BODY {
            return Err(Failure::Invalid);
        }
        if self.parts().into_iter().any(sensitive) {
            return Err(Failure::Sensitive);
        }
        Ok(())
    }
}

#[derive(Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Text {
    pub title: String,
    pub target: String,
    pub body: String,
    pub active: bool,
    #[serde(default)]
    pub from_form: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub condition: Option<Box<Condition>>,
}
impl Text {
    pub(super) fn validate(&self) -> Result<()> {
        if self.target.len() > 255 || self.title.len() > 512 || self.body.len() > BODY {
            return Err(Failure::Capacity);
        }
        if self
            .title
            .chars()
            .chain(self.target.chars())
            .any(char::is_control)
        {
            return Err(Failure::Invalid);
        }
        if sensitive(&self.title) || sensitive(&self.target) || sensitive(&self.body) {
            return Err(Failure::Sensitive);
        }
        if let Some(condition) = &self.condition {
            condition.validate()?;
        }
        Ok(())
    }
    pub(super) fn size(&self) -> usize {
        self.target.len()
            + self.title.len()
            + self.body.len()
            + 128
            + self.condition.as_deref().map_or(0, Condition::size)
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Draft {
    pub(super) owner: String,
    pub(super) tabs: Vec<Text>,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Outcome {
    Running,
    Success,
    Failed,
    Cancelled,
    Interrupted,
}

impl Outcome {
    pub fn label(self) -> &'static str {
        match self {
            Self::Running => "执行中",
            Self::Success => "成功",
            Self::Failed => "失败",
            Self::Cancelled => "取消",
            Self::Interrupted => "中断",
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub id: String,
    pub owner: String,
    pub started: i64,
    pub outcome: Outcome,
    pub elapsed: u64,
    pub total: Option<u64>,
    #[serde(default)]
    pub lower_bound: bool,
    #[serde(default)]
    pub server_ms: Option<u64>,
    pub text: Text,
}

#[derive(Default)]
pub struct HitSummary {
    pub total: Option<u64>,
    pub lower_bound: bool,
    pub server_ms: Option<u64>,
}
impl Entry {
    pub fn hit_label(&self) -> String {
        if self.lower_bound && self.total == Some(0) {
            return "总数不确定".into();
        }
        let marker = if self.lower_bound { "≥ " } else { "" };
        self.total
            .map(|n| format!("命中 {marker}{n}"))
            .unwrap_or_default()
    }
    pub fn when(&self) -> String {
        let Ok(at) = OffsetDateTime::from_unix_timestamp(self.started) else {
            return String::new();
        };
        format!(
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02} UTC",
            at.year(),
            u8::from(at.month()),
            at.day(),
            at.hour(),
            at.minute(),
            at.second()
        )
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Favorite {
    pub id: String,
    pub owner: String,
    pub text: Text,
}

impl Library {
    pub(super) fn recover(&mut self) {
        for e in &mut self.history {
            if e.outcome == Outcome::Running {
                e.outcome = Outcome::Interrupted;
            }
        }
    }
    pub fn configure(&mut self, owner: &str, prefs: Preferences) -> Result<()> {
        if prefs.drafts && !self.profile(owner)?.prefs.drafts && !self.drafts(owner).is_empty() {
            return Err(Failure::Changed);
        }
        self.profiles
            .iter_mut()
            .find(|p| p.id == owner)
            .ok_or(Failure::Missing)?
            .prefs = prefs;
        Ok(())
    }
    pub fn drafts(&self, owner: &str) -> &[Text] {
        self.drafts
            .iter()
            .find(|d| d.owner == owner)
            .map(|d| d.tabs.as_slice())
            .unwrap_or(&[])
    }
    pub fn clear_drafts(&mut self, owner: &str) {
        self.drafts.retain(|d| d.owner != owner);
    }
    pub fn history(&self, owner: &str) -> impl Iterator<Item = &Entry> {
        self.history.iter().filter(move |e| e.owner == owner)
    }
    pub fn start(&mut self, owner: &str, mut text: Text) -> Option<String> {
        let mode = self.profile(owner).ok()?.prefs.history;
        if mode == History::Off {
            return None;
        }
        text.condition = None;
        if mode != History::Full || text.validate().is_err() {
            text.body.clear();
            text.title.clear();
        }
        if text.validate().is_err() {
            text.target.clear();
        }
        let id = key();
        self.history.insert(
            0,
            Entry {
                id: id.clone(),
                owner: owner.into(),
                text,
                started: OffsetDateTime::now_utc().unix_timestamp(),
                outcome: Outcome::Running,
                elapsed: 0,
                total: None,
                lower_bound: false,
                server_ms: None,
            },
        );
        let mut size = 0;
        self.history.truncate(RECORDS);
        self.history.retain(|e| {
            size += e.text.size();
            size <= 10 * MIB
        });
        Some(id)
    }
    pub fn finish(
        &mut self,
        record: &str,
        outcome: Outcome,
        elapsed: u64,
        hits: Option<HitSummary>,
    ) {
        if let Some(e) = self
            .history
            .iter_mut()
            .find(|e| e.id == record && e.outcome == Outcome::Running)
        {
            e.outcome = outcome;
            e.elapsed = elapsed;
            if let Some(hits) = hits.filter(|_| outcome == Outcome::Success) {
                e.total = hits.total;
                e.lower_bound = hits.lower_bound && hits.total.is_some();
                e.server_ms = hits.server_ms;
            }
        }
    }
    /// Only IDs in the confirmed view are eligible. New entries, other
    /// profiles and excluded rows remain intact even if a caller mixes IDs.
    pub fn remove_history(&mut self, owner: &str, ids: &[String]) -> Result<usize> {
        self.profile(owner)?;
        if ids.is_empty() || ids.len() > RECORDS {
            return Err(Failure::Invalid);
        }
        let ids = ids.iter().collect::<std::collections::HashSet<_>>();
        let before = self.history.len();
        self.history
            .retain(|e| e.owner != owner || !ids.contains(&e.id));
        Ok(before - self.history.len())
    }
    pub fn clear_history(&mut self, owner: &str, record: Option<&str>) {
        self.history
            .retain(|e| e.owner != owner || record.is_some_and(|id| id != e.id));
    }
    pub fn favorites(&self, owner: &str) -> impl Iterator<Item = &Favorite> {
        self.favorites
            .iter()
            .filter(move |e| e.owner == owner || e.owner.is_empty())
    }
    pub fn favorite(&mut self, owner: &str, id: Option<&str>, mut text: Text) -> Result<String> {
        if !owner.is_empty() {
            self.profile(owner)?;
        }
        text.title = label(&text.title)?;
        text.condition = None;
        text.validate()?;
        if !searchdbpad_transport::parse_input(&text.body)
            .is_ok_and(|v| v.is_object() && v.as_object().is_some_and(|o| !o.is_empty()))
        {
            return Err(Failure::Invalid);
        }
        let mut bytes = text.size();
        let mut found = false;
        for f in &self.favorites {
            if Some(f.id.as_str()) == id && f.owner == owner {
                found = true;
                continue;
            }
            bytes += f.text.size();
            if f.owner == owner && f.text.title.to_lowercase() == text.title.to_lowercase() {
                return Err(Failure::Duplicate);
            }
        }
        if bytes > 8 * MIB || (id.is_none() && self.favorites.len() >= RECORDS) {
            return Err(Failure::Capacity);
        }
        if id.is_some() && !found {
            return Err(Failure::Missing);
        }
        let id = id.map(str::to_owned).unwrap_or_else(key);
        self.favorites.retain(|f| f.id != id);
        self.favorites.insert(
            0,
            Favorite {
                id: id.clone(),
                owner: owner.into(),
                text,
            },
        );
        Ok(id)
    }
    pub fn forget_favorite(&mut self, owner: &str, id: &str) {
        self.favorites.retain(|f| f.owner != owner || f.id != id);
    }
}

/// A recovery operation must not evict unrelated records to make room.
pub(super) fn check_record_capacity(db: &Library) -> Result<()> {
    let mut draft_bytes = 0;
    let mut draft_count = 0;
    for d in &db.drafts {
        db.profile(&d.owner)?;
        for tab in &d.tabs {
            tab.validate()?;
            draft_count += 1;
            draft_bytes += tab.size();
        }
    }
    let mut history_bytes = 0;
    if db.history.len() > RECORDS || db.favorites.len() > RECORDS {
        return Err(Failure::Capacity);
    }
    for record in &db.history {
        db.profile(&record.owner)?;
        record.text.validate()?;
        history_bytes += record.text.size();
    }
    if draft_bytes > super::drafts::DRAFT_BYTES
        || draft_count > super::drafts::MAX_DRAFTS
        || history_bytes > 10 * MIB
    {
        return Err(Failure::Capacity);
    }
    Ok(())
}
