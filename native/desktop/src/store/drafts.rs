//! Draft retention is explicit. Session IDs exist only in memory and let us
//! preserve the previous safe text of the same open tab after a reorder or a
//! close. They never identify a tab from a different connection.
use super::{Draft, Failure, Library, Result, Text};
use std::collections::HashSet;

pub(super) const MAX_DRAFTS: usize = 100;
pub(super) const DRAFT_BYTES: usize = 2 * 1024 * 1024;

#[derive(Clone, Default, Copy, PartialEq, Eq, Debug)]
pub struct Saved {
    pub saved: usize,
    pub omitted: usize,
    pub retained: usize,
}

#[derive(Default)]
pub struct DraftSession {
    owner: String,
    slots: Vec<usize>,
}

impl DraftSession {
    /// The host installs the binding immediately after restoring all editors,
    /// or atomically committing a merge of paused drafts and visible editors.
    pub fn restored(owner: &str, slots: impl Iterator<Item = usize>) -> Self {
        Self {
            owner: owner.into(),
            slots: slots.collect(),
        }
    }

    pub fn save(
        &mut self,
        db: &mut Library,
        owner: &str,
        edits: Vec<(usize, Text)>,
    ) -> Result<Saved> {
        if !db.profile(owner)?.prefs.drafts || edits.is_empty() {
            return Err(Failure::Invalid);
        }
        let previous = db.drafts(owner);
        if !previous.is_empty() && (self.owner != owner || self.slots.len() != previous.len()) {
            return Err(Failure::Changed);
        }
        let mut saved = Saved::default();
        let mut seen = HashSet::new();
        let mut slots = Vec::new();
        let mut tabs = Vec::new();
        for (id, mut tab) in edits {
            if !seen.insert(id) {
                return Err(Failure::Duplicate);
            }
            if tab.validate().is_err() {
                saved.omitted += 1;
                let Some(old) = self
                    .slots
                    .iter()
                    .position(|&slot| slot == id)
                    .and_then(|i| previous.get(i))
                else {
                    continue;
                };
                let active = tab.active;
                tab = old.clone();
                tab.active = active;
                saved.retained += 1;
            } else {
                saved.saved += 1;
            }
            slots.push(id);
            tabs.push(tab);
        }
        db.replace_drafts(owner, tabs)?;
        self.owner = owner.into();
        self.slots = slots;
        Ok(saved)
    }
}

impl Library {
    /// Return the extra records that need new editors. Match all text fields
    /// except selection. Two same-text tabs are two records, not one.
    pub fn resume_drafts(&mut self, owner: &str, mut current: Vec<Text>) -> Result<Vec<Text>> {
        let profile = self
            .profiles
            .iter()
            .position(|p| p.id == owner)
            .ok_or(Failure::Missing)?;
        if self.profiles[profile].prefs.drafts {
            return Err(Failure::Changed);
        }
        // A just-opened connection can have a single, unused placeholder.
        // In that case the caller restores the original selection as well.
        if current.is_empty() {
            let restored = self.drafts(owner).to_vec();
            if restored.is_empty() {
                return Err(Failure::Invalid);
            }
            self.profiles[profile].prefs.drafts = true;
            return Ok(restored);
        }
        if current.len() > MAX_DRAFTS {
            return Err(Failure::Capacity);
        }
        let mut used = vec![false; current.len()];
        let mut missing = Vec::new();
        for old in self.drafts(owner) {
            let found = current.iter().enumerate().position(|(i, tab)| {
                !used[i]
                    && old.target == tab.target
                    && old.body == tab.body
                    && old.title == tab.title
                    && old.from_form == tab.from_form
                    && old.condition == tab.condition
            });
            if let Some(i) = found {
                used[i] = true;
            } else {
                let mut extra = old.clone();
                extra.active = false;
                missing.push(extra);
            }
        }
        for tab in &current {
            tab.validate()?
        }
        current.extend(missing.iter().cloned());
        self.replace_drafts(owner, current)?;
        // The owner was checked above. No other field, including history,
        // changes while resuming drafts.
        self.profiles[profile].prefs.drafts = true;
        Ok(missing)
    }

    /// Callers without stable editor identities may initially filter unsafe
    /// tabs but must never guess which earlier text could be discarded.
    pub fn save_drafts(&mut self, owner: &str, mut tabs: Vec<Text>) -> Result<Saved> {
        if !self.profile(owner)?.prefs.drafts || tabs.is_empty() {
            return Err(Failure::Invalid);
        }
        let count = tabs.len();
        tabs.retain(|t| t.validate().is_ok());
        let omitted = count - tabs.len();
        if omitted > 0 && !self.drafts(owner).is_empty() {
            return Ok(Saved {
                saved: 0,
                omitted,
                retained: self.drafts(owner).len(),
            });
        }
        let saved = tabs.len();
        self.replace_drafts(owner, tabs)?;
        Ok(Saved {
            saved,
            omitted,
            retained: 0,
        })
    }

    fn replace_drafts(&mut self, owner: &str, mut tabs: Vec<Text>) -> Result<()> {
        let mut count = tabs.len();
        let mut bytes = tabs.iter().map(Text::size).sum::<usize>();
        for draft in self.drafts.iter().filter(|d| d.owner != owner) {
            count += draft.tabs.len();
            bytes += draft.tabs.iter().map(Text::size).sum::<usize>();
        }
        if count > MAX_DRAFTS || bytes > DRAFT_BYTES {
            return Err(Failure::Capacity);
        }
        let active = tabs.iter().position(|t| t.active).unwrap_or_default();
        for (i, tab) in tabs.iter_mut().enumerate() {
            tab.active = i == active;
        }
        self.clear_drafts(owner);
        if !tabs.is_empty() {
            self.drafts.insert(
                0,
                Draft {
                    owner: owner.into(),
                    tabs,
                },
            );
        }
        Ok(())
    }
}
