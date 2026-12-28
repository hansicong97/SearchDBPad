//! Explicit, additive import of selected metadata files. No source directory
//! discovery, probing or credential copy. Keep the reviewed snapshot in memory.
use super::{Address, Credential, ENGINES, Failure, Library, Result, Store, Text, Theme, bounded};
use serde::Deserialize;
mod archive;
mod workbench;
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::Arc,
};

#[derive(Deserialize, Default)]
struct Backup {
    folders: Option<Vec<Group>>,
    connections: Option<Vec<Endpoint>>,
    favorites: Option<Vec<Saved>>,
    theme: Option<Theme>,
    state: Option<Appearance>,
    version: Option<u32>,
    #[serde(rename = "schemaVersion")]
    schema_version: Option<u32>,
    drafts: Option<Vec<workbench::Tab>>,
    history: Option<Vec<workbench::Record>>,
    preferences: Option<Vec<workbench::Settings>>,
}
#[derive(Deserialize)]
struct Appearance {
    mode: Theme,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Group {
    id: String,
    name: String,
    parent_id: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Endpoint {
    id: Option<String>,
    name: String,
    engine_type: Option<String>,
    url: String,
    auth_type: String,
    username: Option<String>,
    folder_id: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Saved {
    name: String,
    index_name: String,
    dsl: String,
}

#[derive(Default, Clone, Debug, PartialEq, Eq)]
pub struct Counts {
    pub profiles: usize,
    pub folders: usize,
    pub favorites: usize,
    pub duplicates: usize,
    pub reenter: usize,
    pub drafts: usize,
    pub history: usize,
}
pub struct Preview {
    next: Library,
    original: Arc<Library>,
    revision: u64,
    pub counts: Counts,
    pub items: Vec<String>,
}
impl Preview {
    pub fn changes_appearance(&self) -> bool {
        self.next.display != self.original.display
            || self.next.theme != self.original.theme
            || self.next.geometry != self.original.geometry
    }
}

pub struct Undo {
    original: Arc<Library>,
    applied: Arc<Library>,
    revision: u64,
}
fn merge_folders(
    next: &mut Library,
    mut groups: Vec<Group>,
    stats: &mut Counts,
    items: &mut Vec<String>,
) -> Result<BTreeMap<String, String>> {
    let mut ids = BTreeMap::<String, String>::new();
    if groups.len() > 256 {
        return Err(Failure::Capacity);
    }
    while !groups.is_empty() {
        let i = groups
            .iter()
            .position(|g| g.parent_id.as_ref().is_none_or(|p| ids.contains_key(p)))
            .ok_or(Failure::Format)?;
        let group = groups.remove(i);
        let parent = group.parent_id.map(|id| ids[&id].clone());
        let id = if let Some(f) = next
            .folders
            .iter()
            .find(|f| f.parent == parent && f.name == group.name.trim())
        {
            stats.duplicates += 1;
            f.id.clone()
        } else {
            stats.folders += 1;
            let id = next.save_folder(None, &group.name, parent.as_deref())?;
            items.push(format!("分组  {}", next.breadcrumb(Some(&id))));
            id
        };
        if group.id.is_empty() || ids.insert(group.id, id).is_some() {
            return Err(Failure::Format);
        }
    }
    Ok(ids)
}

impl Store {
    pub fn preview_file(&self, path: &Path) -> Result<Preview> {
        self.preview_files(&[path.to_owned()])
    }
    pub fn preview_files(&self, paths: &[PathBuf]) -> Result<Preview> {
        if !(1..=4).contains(&paths.len()) {
            return Err(Failure::Format);
        }
        let mut backup = Backup::default();
        let mut remaining = 24 * 1024 * 1024u64;
        for path in paths {
            if path
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("sdbpad"))
            {
                if paths.len() != 1 {
                    return Err(Failure::Format);
                }
                return self.review_archive(path);
            }
            if !path.is_file() {
                return Err(Failure::Io);
            }
            let buf = bounded(path, remaining.min(16 * 1024 * 1024))?;
            remaining -= buf.len() as u64;
            backup.add(&buf)?;
        }
        self.review(backup)
    }
    pub fn preview(&self, input: &[u8]) -> Result<Preview> {
        if input.len() > 16 * 1024 * 1024 {
            return Err(Failure::Capacity);
        }
        let mut backup = Backup::default();
        backup.add(input)?;
        self.review(backup)
    }
    fn review(&self, mut backup: Backup) -> Result<Preview> {
        let mut next = (*self.db).clone();
        let mut stats = Counts::default();
        let mut items = vec![];
        let ids = merge_folders(
            &mut next,
            backup.folders.unwrap_or_default(),
            &mut stats,
            &mut items,
        )?;
        let mut mapping = BTreeMap::new();
        for e in backup.connections.unwrap_or_default() {
            let username = match e.auth_type.as_str() {
                "basic" => e
                    .username
                    .filter(|s| !s.trim().is_empty())
                    .ok_or(Failure::Format)?,
                "none" => String::new(),
                _ => return Err(Failure::Unsupported),
            };
            let engine = e.engine_type.as_deref().unwrap_or(ENGINES[0]);
            let address = Address {
                name: e.name,
                engine: ENGINES
                    .iter()
                    .position(|v| *v == engine)
                    .ok_or(Failure::Unsupported)?,
                url: e.url,
                username,
                folder: e
                    .folder_id
                    .map(|id| ids.get(&id).cloned().ok_or(Failure::Format))
                    .transpose()?,
            }
            .normalize()?;
            let owner = if next.profiles.iter().any(|p| p.address == address) {
                stats.duplicates += 1;
                None
            } else {
                stats.profiles += 1;
                stats.reenter += usize::from(!address.username.is_empty());
                items.push(format!(
                    "连接  {}  {}  {}{}",
                    address.name,
                    engine,
                    address.url,
                    if address.needs_http_consent() {
                        if address.username.is_empty() {
                            "  ·  每次连接需确认未加密通信"
                        } else {
                            "  ·  Basic 需改用 HTTPS"
                        }
                    } else {
                        ""
                    }
                ));
                Some(next.save_profile(None, address, Credential::Forget)?)
            };
            if let Some(id) = e.id
                && (id.trim().is_empty() || mapping.insert(id, owner).is_some())
            {
                return Err(Failure::LegacyOwner);
            }
        }
        for f in backup.favorites.unwrap_or_default() {
            let text = Text {
                title: f.name.trim().to_owned(),
                target: f.index_name,
                body: f.dsl,
                active: false,
                ..Text::default()
            };
            if next.favorites("").any(|f| f.text == text) {
                stats.duplicates += 1;
                continue;
            }
            stats.favorites += 1;
            items.push(format!("收藏  {}  {}", text.title, text.target));
            next.favorite("", None, text)?;
        }
        workbench::restore(
            &mut next,
            &mapping,
            backup.preferences.take(),
            backup.drafts.take(),
            backup.history.take(),
            &mut stats,
        )?;
        if stats.history + stats.drafts > 0 {
            items.push(format!(
                "新增连接的草稿 {} 项、历史 {} 项。不会开启自动保存或历史记录。",
                stats.drafts, stats.history
            ));
        }
        if let Some(theme) = backup.theme
            && next.theme != theme
        {
            items.push(format!("外观  {theme:?}"));
            next.theme = theme;
        }
        Ok(Preview {
            next,
            counts: stats,
            items,
            original: self.db.clone(),
            revision: self.revision,
        })
    }
    pub fn copy_preview(&mut self, preview: Preview) -> Result<Undo> {
        if self.revision != preview.revision || !Arc::ptr_eq(&self.db, &preview.original) {
            return Err(Failure::Changed);
        }
        self.transaction(|db| {
            *db = preview.next;
            Ok(())
        })?;
        Ok(Undo {
            original: preview.original,
            applied: self.db.clone(),
            revision: self.revision,
        })
    }
    pub fn can_undo(&self, undo: &Undo) -> bool {
        self.revision == undo.revision && Arc::ptr_eq(&self.db, &undo.applied)
    }
    pub fn undo_copy(&mut self, undo: &Undo) -> Result<()> {
        if !self.can_undo(undo) {
            return Err(Failure::Changed);
        }
        self.transaction(|db| {
            *db = (*undo.original).clone();
            Ok(())
        })
    }
}
