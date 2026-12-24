//! A user-initiated recovery copy uses its own DPAPI purpose. It contains
//! no credential blobs, result payloads or running task handles. Restoration
//! adds missing connections and favorites. It cannot overwrite local drafts.
use super::{Counts, Credential, Failure, Group, Library, Preview, Result, Store, merge_folders};
use crate::{
    file::{Part, validate_destination},
    protection,
    store::{MAX_DISK, MAX_PLAIN, Snapshot, bounded, entries::check_record_capacity, key},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::Write,
    path::Path,
    sync::Arc,
};
use zeroize::Zeroizing;

const ARCHIVE: &str = "account-recovery.v1";

impl Snapshot {
    /// Called from the background executor. Freezing an immutable snapshot
    /// does not block edits or let an old backup replace the working library.
    pub fn backup_to(&self, path: &Path, records: bool) -> Result<Counts> {
        if !path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("sdbpad"))
        {
            return Err(Failure::Format);
        }
        validate_destination(path)?;
        if path.try_exists()? {
            return Err(Failure::Destination);
        }
        let mut db = (*self.db).clone();
        for profile in &mut db.profiles {
            profile.vault = None;
        }
        db.secrets.clear();
        if !records {
            db.history.clear();
            db.drafts.clear();
        }
        db.recover();
        db.check()?;
        check_record_capacity(&db)?;
        let counts = Counts {
            folders: db.folders.len(),
            profiles: db.profiles.len(),
            favorites: db.favorites.len(),
            reenter: db
                .profiles
                .iter()
                .filter(|p| !p.address.username.is_empty())
                .count(),
            history: db.history.len(),
            drafts: db.drafts.iter().map(|d| d.tabs.len()).sum(),
            ..Default::default()
        };
        let raw = Zeroizing::new(serde_json::to_vec(&db).map_err(|_| Failure::Format)?);
        if raw.len() as u64 > MAX_PLAIN {
            return Err(Failure::Capacity);
        }
        let encrypted = protection::seal(&raw, ARCHIVE)?;
        let mut file = Part::create(path.parent().ok_or(Failure::Invalid)?)?;
        file.writer().write_all(&encrypted)?;
        file.finish()?;
        file.publish(path)?;
        Ok(counts)
    }

    pub fn preview_file(&self, path: &Path) -> Result<Preview> {
        self.preview_files(&[path.to_owned()])
    }
    pub fn preview_files(&self, paths: &[std::path::PathBuf]) -> Result<Preview> {
        let view = Store {
            db: self.db.clone(),
            revision: self.revision,
            files: None,
        };
        view.preview_files(paths)
    }
}

impl Store {
    pub(super) fn review_archive(&self, path: &Path) -> Result<Preview> {
        let encrypted = bounded(path, MAX_DISK)?;
        let raw = protection::open(&encrypted, ARCHIVE)?;
        if raw.len() as u64 > MAX_PLAIN {
            return Err(Failure::Capacity);
        }
        let mut source: Library = serde_json::from_slice(&raw).map_err(|_| Failure::Format)?;
        source.check()?;
        check_record_capacity(&source)?;
        source.recover();
        if !source.secrets.is_empty() || source.profiles.iter().any(|p| p.remembered()) {
            return Err(Failure::Format);
        }
        let mut next = (*self.db).clone();
        let mut counts = Counts::default();
        let mut items = vec![];
        let fresh =
            next.profiles.is_empty() && next.folders.is_empty() && next.favorites.is_empty();
        let folders = source
            .folders
            .into_iter()
            .map(|f| Group {
                id: f.id,
                name: f.name,
                parent_id: f.parent,
            })
            .collect();
        let groups = merge_folders(&mut next, folders, &mut counts, &mut items)?;
        let mut owners = BTreeMap::<String, String>::new();
        let mut added = BTreeSet::new();
        for p in source.profiles {
            let mut address = p.address.normalize()?;
            address.folder = address
                .folder
                .map(|id| groups.get(&id).cloned().ok_or(Failure::Format))
                .transpose()?;
            let id =
                if let Some(existing) = next.profiles.iter().find(|item| item.address == address) {
                    counts.duplicates += 1;
                    existing.id.clone()
                } else {
                    counts.profiles += 1;
                    counts.reenter += usize::from(!address.username.is_empty());
                    items.push(format!(
                        "连接  {}  {}  {}",
                        address.name,
                        super::ENGINES[address.engine],
                        address.url
                    ));
                    let id = next.save_profile(None, address, Credential::Forget)?;
                    next.configure(&id, p.prefs)?;
                    added.insert(id.clone());
                    id
                };
            if owners.insert(p.id, id).is_some() {
                return Err(Failure::Format);
            }
        }
        for f in source.favorites.into_iter().rev() {
            let owner = if f.owner.is_empty() {
                ""
            } else {
                owners.get(&f.owner).ok_or(Failure::Format)?.as_str()
            };
            if next
                .favorites
                .iter()
                .any(|item| item.owner == owner && item.text == f.text)
            {
                counts.duplicates += 1;
                continue;
            }
            items.push(format!("收藏  {}  {}", f.text.title, f.text.target));
            next.favorite(owner, None, f.text)?;
            counts.favorites += 1;
        }
        // Never turn recording back on for existing connections, or revive
        // their deleted history. Only newly created owners receive records.
        let mut with_drafts = BTreeSet::new();
        for mut draft in source.drafts {
            let owner = owners.get(&draft.owner).ok_or(Failure::Format)?;
            if !added.contains(owner) {
                counts.duplicates += draft.tabs.len();
                continue;
            }
            if !with_drafts.insert(owner.clone()) {
                return Err(Failure::Format);
            }
            draft.owner = owner.clone();
            counts.drafts += draft.tabs.len();
            next.drafts.push(draft);
        }
        for mut record in source.history {
            let owner = owners.get(&record.owner).ok_or(Failure::Format)?;
            if !added.contains(owner) {
                counts.duplicates += 1;
                continue;
            }
            record.id = key();
            record.owner = owner.clone();
            counts.history += 1;
            next.history.push(record);
        }
        if fresh && (next.geometry != source.geometry || next.theme != source.theme) {
            next.theme = source.theme;
            next.geometry = source.geometry.normalized();
            items.push("恢复备份的主题和分栏".into());
        }
        next.check()?;
        check_record_capacity(&next)?;
        if counts.drafts + counts.history > 0 {
            items.push(format!(
                "新增连接的草稿 {} 项，历史 {} 项",
                counts.drafts, counts.history
            ));
        }
        Ok(Preview {
            next,
            counts,
            items,
            original: Arc::clone(&self.db),
            revision: self.revision,
        })
    }
}
