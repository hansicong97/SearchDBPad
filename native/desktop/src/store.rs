//! Per-account snapshot. A named connection is a security boundary. A change
//! of authority must never repurpose its saved secret, queries or write access.
use crate::{Failure, Result, protection};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use uuid::Uuid;
use zeroize::{Zeroize, Zeroizing};

mod drafts;
pub use drafts::{DraftSession, Saved};
mod entries;
pub use entries::*;
pub mod legacy;

const SNAPSHOT: &str = "library.v1";
const MAX_PLAIN: u64 = 32 * 1024 * 1024;
const MAX_DISK: u64 = MAX_PLAIN + 65536;
const MAX_PROFILES: usize = 256;
pub const ENGINES: [&str; 3] = ["elasticsearch", "opensearch", "solr"];

fn key() -> String {
    Uuid::new_v4().to_string()
}

pub(super) fn bounded(path: &Path, size: u64) -> Result<Zeroizing<Vec<u8>>> {
    let mut data = Zeroizing::new(Vec::new());
    let mut input = File::open(path)?.take(size + 1);
    input.read_to_end(&mut data)?;
    if data.len() as u64 > size {
        return Err(Failure::Capacity);
    }
    Ok(data)
}

fn label(s: &str) -> Result<String> {
    let value = s.trim();
    if value.is_empty() || value.chars().any(char::is_control) || value.chars().count() > 100 {
        return Err(Failure::Invalid);
    }
    if sensitive(value) {
        return Err(Failure::Sensitive);
    }
    Ok(value.into())
}

#[derive(Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Address {
    pub name: String,
    pub engine: usize,
    pub url: String,
    pub username: String,
    pub folder: Option<String>,
}

impl Address {
    pub fn normalize(mut self) -> Result<Self> {
        self.name = label(&self.name)?;
        self.url = self.url.trim().trim_end_matches('/').to_owned();
        self.username = self.username.trim().to_owned();
        let engine = *ENGINES.get(self.engine).ok_or(Failure::Invalid)?;
        if self.url.len() > 2048
            || self.username.len() > 1024
            || self.username.contains(':')
            || self.username.chars().any(char::is_control)
            || !searchdbpad_transport::valid_endpoint(engine, &self.url)
        {
            return Err(Failure::Invalid);
        }
        Ok(self)
    }
    pub fn needs_http_consent(&self) -> bool {
        searchdbpad_transport::requires_http_confirmation(&self.url)
    }
    pub fn same_server(&self, other: &Self) -> bool {
        self.engine == other.engine && self.url == other.url && self.username == other.username
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub id: String,
    pub address: Address,
    pub prefs: Preferences,
    vault: Option<String>,
}

impl Profile {
    pub fn remembered(&self) -> bool {
        self.vault.is_some()
    }
    fn purpose(&self) -> String {
        format!(
            "basic/{}/{}/{}/{}/{}/{}",
            self.id,
            self.address.engine,
            self.address.url.len(),
            self.address.url,
            self.address.username,
            self.vault.as_deref().unwrap_or("")
        )
    }
}

pub enum Credential<'a> {
    Keep,
    Forget,
    Remember(&'a str),
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Folder {
    pub id: String,
    pub name: String,
    pub parent: Option<String>,
}

#[derive(Clone, Default, Copy, PartialEq, Eq, Serialize, Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "serde_json::Value")]
pub struct DisplaySettings {
    pub density: usize,
    pub types: bool,
    pub page: u64,
    pub icons: bool,
    /// None follows the server. i32::MAX prefers exact Solr 9 counts.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub solr_count: Option<u32>,
}
impl DisplaySettings {
    pub const EXACT: u32 = i32::MAX as u32;

    pub fn threshold(input: &str) -> Option<u32> {
        if !input.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        input.parse().ok().filter(|n| (1..Self::EXACT).contains(n))
    }

    pub fn browse_count(&self, solr: bool, version: &str) -> Option<u32> {
        (solr && version.split('.').next() == Some("9") && version.contains('.'))
            .then_some(self.solr_count)
            .flatten()
    }
}
impl Default for DisplaySettings {
    fn default() -> Self {
        Self {
            density: 1,
            types: true,
            page: 50,
            icons: false,
            solr_count: None,
        }
    }
}

impl From<serde_json::Value> for DisplaySettings {
    fn from(raw: serde_json::Value) -> Self {
        let defaults = Self::default();
        Self {
            density: raw["density"]
                .as_u64()
                .filter(|n| *n <= 2)
                .map(|n| n as usize)
                .unwrap_or(defaults.density),
            page: raw["page"]
                .as_u64()
                .filter(|n| matches!(*n, 20 | 50 | 100))
                .unwrap_or(defaults.page),
            types: raw["types"].as_bool().unwrap_or(defaults.types),
            icons: raw["icons"].as_bool().unwrap_or(defaults.icons),
            solr_count: raw["solr_count"]
                .as_u64()
                .filter(|n| (1..=u64::from(Self::EXACT)).contains(n))
                .map(|n| n as u32),
        }
    }
}

fn read_theme<'de, D: serde::Deserializer<'de>>(input: D) -> std::result::Result<Theme, D::Error> {
    Ok(serde_json::from_value(serde_json::Value::deserialize(input)?).unwrap_or_default())
}

/// Window geometry in logical pixels. Persist only the split positions and
/// user visibility preferences. Small-window drawers are transient.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Geometry {
    pub left: u16,
    pub right: u16,
    pub split: u16,
    pub hide_left: bool,
    pub hide_right: bool,
}
impl Default for Geometry {
    fn default() -> Self {
        Self {
            left: 242,
            right: 310,
            split: 590,
            hide_left: false,
            hide_right: true,
        }
    }
}
impl Geometry {
    pub fn normalized(self) -> Self {
        Self {
            left: self.left.clamp(184, 380),
            right: self.right.clamp(184, 380),
            split: self.split.clamp(240, 760),
            ..self
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Library {
    format: u32,
    pub profiles: Vec<Profile>,
    pub folders: Vec<Folder>,
    #[serde(default, deserialize_with = "read_theme")]
    pub theme: Theme,
    #[serde(default)]
    pub display: DisplaySettings,
    #[serde(default)]
    pub geometry: Geometry,
    pub vertical: bool,
    secrets: BTreeMap<String, Vec<u8>>,
    drafts: Vec<Draft>,
    history: Vec<Entry>,
    favorites: Vec<Favorite>,
}

impl Default for Library {
    fn default() -> Self {
        Self {
            format: 1,
            profiles: vec![],
            folders: vec![],
            theme: Theme::default(),
            display: DisplaySettings::default(),
            geometry: Geometry::default(),
            vertical: false,
            secrets: BTreeMap::new(),
            drafts: vec![],
            history: vec![],
            favorites: vec![],
        }
    }
}

impl Library {
    pub fn profile(&self, id: &str) -> Result<&Profile> {
        self.profiles
            .iter()
            .find(|p| p.id == id)
            .ok_or(Failure::Missing)
    }
    pub fn folder(&self, id: &str) -> Result<&Folder> {
        self.folders
            .iter()
            .find(|f| f.id == id)
            .ok_or(Failure::Missing)
    }
    pub fn breadcrumb<'a>(&'a self, mut id: Option<&'a str>) -> String {
        let mut labels = vec![];
        while let Some(value) = id {
            let Ok(f) = self.folder(value) else { break };
            labels.push(f.name.as_str());
            if labels.len() >= 12 {
                break;
            }
            id = f.parent.as_deref();
        }
        labels.reverse();
        labels.join(" / ")
    }
    pub fn unlock(&self, id: &str) -> Result<Option<Zeroizing<String>>> {
        let p = self.profile(id)?;
        let Some(k) = &p.vault else { return Ok(None) };
        let bytes = self.secrets.get(k).ok_or(Failure::Protection)?;
        let raw = protection::open(bytes, &p.purpose())?;
        let text = std::str::from_utf8(&raw).map_err(|_| Failure::Protection)?;
        Ok(Some(Zeroizing::new(text.to_owned())))
    }
    // Credential references and sealed values change together in one snapshot.
    pub fn save_profile(
        &mut self,
        id: Option<&str>,
        address: Address,
        credential: Credential<'_>,
    ) -> Result<String> {
        let address = address.normalize()?;
        if let Some(f) = &address.folder {
            self.folder(f)?;
        }
        if self.profiles.iter().any(|p| {
            Some(p.id.as_str()) != id
                && p.address.folder == address.folder
                && p.address.name.to_lowercase() == address.name.to_lowercase()
        }) {
            return Err(Failure::Duplicate);
        }
        let mut profile = match id {
            Some(existing) => {
                let p = self.profile(existing)?;
                if !p.address.same_server(&address) {
                    return Err(Failure::Changed);
                }
                p.clone()
            }
            None => {
                if self.profiles.len() >= MAX_PROFILES {
                    return Err(Failure::Capacity);
                }
                Profile {
                    id: key(),
                    address: address.clone(),
                    prefs: Preferences::default(),
                    vault: None,
                }
            }
        };
        profile.address = address;
        let old = profile.vault.clone();
        match credential {
            Credential::Keep => {}
            Credential::Forget => profile.vault = None,
            Credential::Remember(s) => {
                if profile.address.needs_http_consent()
                    || profile.address.username.is_empty()
                    || s.is_empty()
                    || s.len() > 8192
                    || s.chars().any(char::is_control)
                {
                    return Err(Failure::Invalid);
                }
                let pass_key = key();
                profile.vault = Some(pass_key.clone());
                let mut sealed = protection::seal(s.as_bytes(), &profile.purpose())?;
                self.secrets.insert(pass_key, std::mem::take(&mut *sealed));
            }
        }
        if let Some(old) = old.filter(|k| Some(k) != profile.vault.as_ref()) {
            self.secrets.remove(&old);
        }
        let id = profile.id.clone();
        if let Some(p) = self.profiles.iter_mut().find(|p| p.id == id) {
            *p = profile
        } else {
            self.profiles.push(profile)
        }
        Ok(id)
    }
    pub fn remove_profile(&mut self, id: &str) -> Result<()> {
        if let Some(vault) = self.profile(id)?.vault.clone() {
            self.secrets.remove(&vault);
        }
        self.history.retain(|e| e.owner != id);
        self.clear_drafts(id);
        self.favorites.retain(|e| e.owner != id);
        self.profiles.retain(|p| p.id != id);
        Ok(())
    }
    pub fn save_folder(
        &mut self,
        id: Option<&str>,
        name: &str,
        parent: Option<&str>,
    ) -> Result<String> {
        let name = label(name)?;
        if let Some(k) = id {
            self.folder(k)?;
        }
        if self.folders.iter().any(|f| {
            Some(f.id.as_str()) != id
                && f.parent.as_deref() == parent
                && f.name.to_lowercase() == name.to_lowercase()
        }) {
            return Err(Failure::Duplicate);
        }
        if id.is_none() && self.folders.len() >= MAX_PROFILES {
            return Err(Failure::Capacity);
        }
        let id = id.map(str::to_owned).unwrap_or_else(key);
        let item = Folder {
            id: id.clone(),
            name,
            parent: parent.map(str::to_owned),
        };
        let mut test = self.folders.clone();
        if let Some(f) = test.iter_mut().find(|f| f.id == id) {
            *f = item
        } else {
            test.push(item)
        }
        validate_tree(&test)?;
        self.folders = test;
        Ok(id)
    }
    pub fn remove_folder(&mut self, id: &str) -> Result<()> {
        self.folder(id)?;
        if self
            .profiles
            .iter()
            .any(|p| p.address.folder.as_deref() == Some(id))
            || self.folders.iter().any(|f| f.parent.as_deref() == Some(id))
        {
            return Err(Failure::Changed);
        }
        self.folders.retain(|f| f.id != id);
        Ok(())
    }
    fn check(&self) -> Result<()> {
        if self.format != 1
            || self.folders.len() > MAX_PROFILES
            || self.profiles.len() > MAX_PROFILES
        {
            return Err(Failure::Format);
        }
        validate_tree(&self.folders)?;
        for p in &self.profiles {
            if p.address.engine >= ENGINES.len() || p.id.is_empty() {
                return Err(Failure::Format);
            }
            if let Some(f) = &p.address.folder {
                self.folder(f)?;
            }
        }
        Ok(())
    }
}

fn validate_tree(items: &[Folder]) -> Result<()> {
    for f in items {
        let mut node = f;
        let mut depth = 1;
        while let Some(parent) = &node.parent {
            depth += 1;
            if depth > 12 || *parent == f.id {
                return Err(Failure::Invalid);
            }
            node = items
                .iter()
                .find(|x| x.id == *parent)
                .ok_or(Failure::Missing)?;
        }
    }
    Ok(())
}

struct Files {
    path: PathBuf,
    _lock: File,
    saved: Mutex<u64>,
}

impl Files {
    fn load(root: &Path) -> Result<(Self, Library)> {
        fs::create_dir_all(root)?;
        let file = File::options()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(root.join("library.lock"))?;
        file.try_lock().map_err(|_| Failure::Busy)?;
        let path = root.join("library.secure");
        let mut data = if path.try_exists()? {
            let bytes = bounded(&path, MAX_DISK)?;
            let raw = protection::open(&bytes, SNAPSHOT)?;
            let db: Library = serde_json::from_slice(&raw).map_err(|_| Failure::Format)?;
            db.check()?;
            db
        } else {
            Library::default()
        };
        data.recover();
        Ok((
            Self {
                path,
                _lock: file,
                saved: Mutex::new(0),
            },
            data,
        ))
    }
    fn commit(&self, revision: u64, db: &Library) -> Result<()> {
        let mut last = self.saved.lock().map_err(|_| Failure::Busy)?;
        if *last >= revision {
            return Ok(());
        }
        db.check()?;
        let mut raw = Zeroizing::new(serde_json::to_vec(db).map_err(|_| Failure::Format)?);
        if raw.len() as u64 > MAX_PLAIN {
            return Err(Failure::Capacity);
        }
        let data = protection::seal(&raw, SNAPSHOT)?;
        raw.zeroize();
        let temp = self.path.with_extension(format!("{}.new", key()));
        let mut file = File::options().write(true).create_new(true).open(&temp)?;
        let result = (|| -> Result<()> {
            file.write_all(&data)?;
            file.sync_all()?;
            drop(file);
            fs::rename(&temp, &self.path)?;
            Ok(())
        })();
        if result.is_err() {
            let _ = fs::remove_file(&temp);
        }
        result?;
        *last = revision;
        Ok(())
    }
}

/// Clone only pointers on the UI thread. Workers commit in revision order,
/// skipping superseded writes. Closing a window flushes the latest revision.
pub struct Snapshot {
    db: Arc<Library>,
    revision: u64,
    files: Arc<Files>,
}
impl Snapshot {
    pub fn save(self) -> Result<u64> {
        self.files.commit(self.revision, &self.db)?;
        Ok(self.revision)
    }
}

pub struct Store {
    files: Option<Arc<Files>>,
    db: Arc<Library>,
    revision: u64,
}
impl Store {
    pub fn open(root: &Path) -> Result<Self> {
        let (files, db) = Files::load(root)?;
        Ok(Self {
            files: Some(Arc::new(files)),
            db: Arc::new(db),
            revision: 0,
        })
    }
    pub fn volatile() -> Self {
        Self {
            files: None,
            db: Arc::default(),
            revision: 0,
        }
    }
    pub fn persistent(&self) -> bool {
        self.files.is_some()
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn read(&self) -> &Library {
        &self.db
    }
    pub fn edit(&mut self) -> &mut Library {
        self.revision += 1;
        Arc::make_mut(&mut self.db)
    }
    pub fn snapshot(&self) -> Option<Snapshot> {
        Some(Snapshot {
            db: self.db.clone(),
            revision: self.revision,
            files: self.files.clone()?,
        })
    }
    pub fn flush(&self) -> Result<()> {
        if let Some(snapshot) = self.snapshot() {
            snapshot.save()?;
        }
        Ok(())
    }
    /// Persist before publishing a replacement. A failed save leaves the
    /// currently visible snapshot and the file at the old revision.
    pub fn transaction<T>(&mut self, change: impl FnOnce(&mut Library) -> Result<T>) -> Result<T> {
        let mut next = (*self.db).clone();
        let result = change(&mut next)?;
        if let Some(files) = &self.files {
            files.commit(self.revision + 1, &next)?;
        }
        self.db = Arc::new(next);
        self.revision += 1;
        Ok(result)
    }
}
impl Drop for Store {
    fn drop(&mut self) {
        let _ = self.flush();
    }
}
