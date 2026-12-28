//! Presentation is owned by one query tab and one target, never the payload.
use super::{Grid, MAX_COLUMNS, column_width};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
pub(super) struct Preferences {
    hidden: BTreeSet<String>,
    preferred: Vec<String>,
    pinned: Vec<String>,
    widths: BTreeMap<String, f32>,
}

#[derive(Clone, Copy)]
pub(crate) enum Adjust {
    Toggle,
    Pin,
    Width(i16),
    Reset,
}

impl Preferences {
    pub(super) fn reset_width(&mut self, key: &str) {
        self.widths.remove(key);
    }
    pub(super) fn set_width(&mut self, key: &str, value: f32) {
        self.widths.insert(key.to_owned(), value.clamp(72., 420.));
    }
}

impl Grid {
    pub(crate) fn clear_result(&mut self) {
        *self = Self {
            prefs: std::mem::take(&mut self.prefs),
            solr: self.solr,
            ..Default::default()
        };
    }
    pub(crate) fn visible_columns(&self) -> usize {
        self.columns.len()
    }
    pub(crate) fn options(&self) -> impl Iterator<Item = (&str, bool, bool, f32)> {
        self.available.iter().map(|name| {
            (
                name.as_str(),
                self.columns.contains(name),
                self.prefs.pinned.iter().any(|k| k == name),
                self.width(name),
            )
        })
    }
    pub(super) fn apply_columns(&mut self) {
        let pinned = &self.prefs.pinned;
        self.columns = pinned
            .iter()
            .filter(|k| self.available.contains(k))
            .chain(
                self.prefs
                    .preferred
                    .iter()
                    .filter(|k| !pinned.contains(k) && self.available.contains(k)),
            )
            .chain(self.available.iter().filter(|c| {
                !pinned.contains(*c)
                    && !self.prefs.hidden.contains(*c)
                    && !self.prefs.preferred.contains(*c)
            }))
            .take(MAX_COLUMNS)
            .cloned()
            .collect();
    }
    pub(crate) fn width(&self, key: &str) -> f32 {
        self.prefs
            .widths
            .get(key)
            .copied()
            .unwrap_or_else(|| column_width(key))
    }
    // The text in unfrozen columns must stay reachable even after a resize,
    // switching to a split view, or opening the document inspector.
    pub(super) fn frozen_at(
        &self,
        offset: f32,
        viewport: f32,
    ) -> impl Iterator<Item = (&str, f32)> {
        self.columns.iter().scan(0., move |used, key| {
            let width = self.width(key);
            if offset <= super::ID_WIDTH
                || !self.prefs.pinned.contains(key)
                || *used + width > viewport - 100.
            {
                return None;
            }
            let position = offset + *used;
            *used += width;
            Some((key.as_str(), position))
        })
    }

    pub(crate) fn adjust(&mut self, name: &str, action: Adjust) {
        if matches!(action, Adjust::Reset) {
            self.prefs = Preferences::default()
        } else if self.available.iter().any(|k| k == name) {
            let pin = self.prefs.pinned.iter().any(|k| k == name);
            match action {
                Adjust::Reset => unreachable!(),
                Adjust::Toggle => {
                    if self.columns.iter().any(|k| k == name) {
                        if pin {
                            self.prefs.pinned.retain(|k| k != name);
                        }
                        self.prefs.hidden.insert(name.to_owned());
                        self.prefs.preferred.retain(|k| k != name);
                    } else {
                        self.prefs.hidden.remove(name);
                        if self.columns.len() >= MAX_COLUMNS {
                            self.prefs.preferred.retain(|k| k != name);
                            self.prefs.preferred.insert(0, name.to_owned());
                            self.prefs.preferred.truncate(MAX_COLUMNS);
                        }
                    }
                }
                Adjust::Pin => {
                    if pin {
                        self.prefs.pinned.retain(|k| k != name);
                    } else {
                        if self.prefs.pinned.len() >= MAX_COLUMNS {
                            self.prefs.pinned.remove(0);
                        }
                        self.prefs.pinned.push(name.to_owned());
                    }
                    self.prefs.hidden.remove(name);
                }
                Adjust::Width(delta) => {
                    let width = (self.width(name) + f32::from(delta)).clamp(72., 420.);
                    self.prefs.widths.insert(name.to_owned(), width);
                }
            }
        }
        self.apply_columns();
        if let Some(selection) = &mut self.selection
            && selection.key != "_id"
            && !self.columns.contains(&selection.key)
        {
            selection.key = "_id".into();
        }
        self.viewport.x.set_offset(gpui::Point::default());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn multiple_pins_shrink_to_leave_unfrozen_content_reachable() {
        let mut g = Grid::default();
        g.set(json!({"hits":[{"fields":{"a":1,"b":2,"c":3}}]}));
        g.adjust("c", Adjust::Pin);
        g.adjust("a", Adjust::Pin);
        assert_eq!(g.columns, ["c", "a", "b"]);
        assert_eq!(
            g.frozen_at(156., 500.).collect::<Vec<_>>(),
            [("c", 156.), ("a", 308.)]
        );
        assert_eq!(g.frozen_at(156., 320.).count(), 1);
        assert_eq!(g.frozen_at(156., 234.).count(), 0);
        assert_eq!(g.frozen_at(23., 500.).count(), 0);
        g.adjust("c", Adjust::Pin);
        assert_eq!(g.frozen_at(210., 500.).collect::<Vec<_>>(), [("a", 210.)]);
    }

    #[test]
    fn choices_survive_page_changes_and_ignore_absent_fields() {
        let payload = json!({"hits":[{"fields":{"a":1,"b":2,"c":3}}]});
        let mut g = Grid::default();
        g.set(payload.clone());
        g.adjust("b", Adjust::Pin);
        g.adjust("c", Adjust::Toggle);
        g.adjust("b", Adjust::Width(32));
        assert_eq!(g.columns, ["b", "a"]);
        assert_eq!(g.frozen_at(150., 400.).next(), Some(("b", 150.)));
        assert_eq!(g.width("b"), 184.);
        assert_eq!(g.payload(), &payload);
        g.clear_result();
        g.set(json!({"hits":[{"fields":{"a":3}}]}));
        assert!(g.frozen_at(150., 400.).next().is_none());
        g.set(payload);
        assert_eq!(g.columns, ["b", "a"]);
        g.adjust("b", Adjust::Toggle);
        assert!(g.frozen_at(150., 400.).next().is_none());
        g.adjust("", Adjust::Reset);
        assert_eq!(g.columns, ["a", "b", "c"]);
    }
}
