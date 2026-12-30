use super::{Check, Clause, Op, Sort};
use searchdbpad_desktop::store::sensitive;
use std::ops::Range;

/// Empty means the historical all-AND behavior, including arbitrary native
/// Solr fq lines. With OR, keep the arity so edits cannot silently drop a join.
#[derive(Clone, Default, Debug, PartialEq, Eq)]
pub(crate) struct Logic {
    or_before: Vec<bool>,
}

impl Logic {
    pub(crate) fn has_or(&self) -> bool {
        !self.or_before.is_empty()
    }

    pub(crate) fn is_or(&self, row: usize) -> bool {
        row > 0 && self.or_before.get(row - 1) == Some(&true)
    }

    pub(crate) fn set(&mut self, row: usize, count: usize, or: bool) {
        if row == 0 || row >= count || count > 4 {
            return;
        }
        self.or_before.resize(count - 1, false);
        self.or_before[row - 1] = or;
        if !self.or_before.contains(&true) {
            self.or_before.clear();
        }
    }

    pub(crate) fn append(&mut self) {
        if self.has_or() {
            self.or_before.push(false);
        }
    }

    pub(crate) fn remove(&mut self, row: usize) {
        let link = row.saturating_sub(1);
        if link < self.or_before.len() {
            self.or_before.remove(link);
            if !self.or_before.contains(&true) {
                self.or_before.clear();
            }
        }
    }

    pub(crate) fn groups(&self, count: usize) -> Check<Vec<Range<usize>>> {
        if self.has_or() && count != self.or_before.len() + 1 {
            return Err("条件行数已改变，请核对关系或恢复逐行相且。");
        }
        let mut groups = vec![];
        let mut start = 0;
        for i in 1..count {
            if self.is_or(i) {
                groups.push(start..i);
                start = i;
            }
        }
        if count > 0 {
            groups.push(start..count);
        }
        Ok(groups)
    }

    fn join(&self, parts: &[String], and: &str, or: &str) -> Check<String> {
        let groups = self.groups(parts.len())?;
        let mixed = groups.len() > 1;
        Ok(groups
            .into_iter()
            .map(|range| {
                let wrap = mixed && range.len() > 1;
                let text = parts[range].join(and);
                if wrap { format!("({text})") } else { text }
            })
            .collect::<Vec<_>>()
            .join(or))
    }

    pub(crate) fn solr(&self, raw: &str) -> Check<String> {
        if !self.has_or() {
            return Ok(raw.to_owned());
        }
        let parts = fq_lines(raw);
        if !simple_fq(&parts) || raw.len() > 65536 {
            return Err("仅简单的“字段:值”可组合，请核对各行或恢复逐行相且。");
        }
        let parts: Vec<_> = parts.into_iter().map(str::to_owned).collect();
        self.join(&parts, " AND ", " OR ")
    }
}

pub(crate) fn fq_lines(raw: &str) -> Vec<&str> {
    raw.lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect()
}

pub(crate) fn simple_fq(parts: &[&str]) -> bool {
    fn word(s: &str) -> bool {
        !s.is_empty()
            && s.chars().all(|c| c.is_alphanumeric() || c == '_')
            && !matches!(s.to_ascii_uppercase().as_str(), "AND" | "OR" | "NOT")
    }
    (2..=4).contains(&parts.len())
        && parts.iter().all(|s| {
            s.split_once(':').is_some_and(|(name, v)| {
                word(name) && word(v) && !matches!(name, "_query_" | "_val_")
            })
        })
}

pub(crate) fn concise(text: &str) -> String {
    if sensitive(text) || text.contains("://") && text.contains('?') {
        return "••••".into();
    }
    let mut chars = text
        .chars()
        .map(|ch| if ch.is_control() { ' ' } else { ch });
    let mut out: String = chars.by_ref().take(48).collect();
    if chars.next().is_some() {
        out.push('…');
    }
    out
}

fn clause_label(c: &Clause) -> String {
    let key = if c.field.is_empty() {
        "未选字段".into()
    } else {
        concise(&c.field)
    };
    let value = |s: &str| {
        if sensitive(&c.field) {
            "••••".into()
        } else if s.is_empty() {
            "未填值".into()
        } else {
            concise(s)
        }
    };
    match c.op {
        Op::Exists => format!("{key} 存在"),
        Op::Between => format!("{key} 介于 {} 至 {}", value(&c.low), value(&c.high)),
        _ => format!("{key} {} {}", c.op.symbol(), value(&c.low)),
    }
}

#[derive(Clone, Default, Debug, PartialEq, Eq)]
pub(crate) struct FilterSet {
    pub clauses: Vec<Clause>,
    pub logic: Logic,
    pub order: Sort,
}

impl FilterSet {
    /// Compare the controls that the user can change. A mapping can arrive
    /// after a successful request. Its inferred type is not another edit.
    pub(crate) fn same_input(&self, other: &Self, solr: bool) -> bool {
        if self.order != other.order || self.logic != other.logic {
            return false;
        }
        if solr {
            fn effective(input: &FilterSet) -> (&str, Vec<&str>) {
                let Some(c) = input.clauses.first() else {
                    return ("*:*", vec![]);
                };
                let q = c.field.trim();
                (if q.is_empty() { "*:*" } else { q }, fq_lines(&c.low))
            }
            return effective(self) == effective(other);
        }
        self.clauses.len() == other.clauses.len()
            && self.clauses.iter().zip(&other.clauses).all(|(a, b)| {
                a.field == b.field && a.op == b.op && a.low == b.low && a.high == b.high
            })
    }

    pub(crate) fn count(&self, solr: bool) -> usize {
        if solr {
            self.clauses.first().map_or(0, |c| {
                usize::from(!matches!(c.field.trim(), "" | "*:*")) + fq_lines(&c.low).len()
            })
        } else {
            self.clauses.len()
        }
    }

    pub(crate) fn summary(&self, solr: bool) -> String {
        let mut text = if solr {
            let mut labels = vec![];
            if let Some(c) = self.clauses.first() {
                if !matches!(c.field.trim(), "" | "*:*") {
                    labels.push(format!("q = {}", concise(&c.field)));
                }
                let lines = fq_lines(&c.low);
                let mut fq = lines
                    .iter()
                    .take(4)
                    .map(|line| concise(line))
                    .collect::<Vec<_>>();
                if lines.len() > 4 {
                    fq.push(format!("另 {} 条", lines.len() - 4));
                }
                if self.logic.has_or()
                    && (!simple_fq(&lines) || self.logic.groups(lines.len()).is_err())
                {
                    labels.push("fq 关系待核对".into());
                } else if !fq.is_empty() {
                    let inner = self.logic.join(&fq, " 且 ", " 或 ").unwrap_or_default();
                    labels.push(if !labels.is_empty() && self.logic.has_or() {
                        format!("fq = ({inner})")
                    } else {
                        format!("fq = {inner}")
                    });
                }
            }
            labels.join(" 且 ")
        } else {
            self.logic
                .join(
                    &self.clauses.iter().map(clause_label).collect::<Vec<_>>(),
                    " 且 ",
                    " 或 ",
                )
                .unwrap_or_else(|_| "请核对条件关系".into())
        };
        if text.is_empty() {
            text = "全部记录".into();
        }
        if !self.order.key.is_empty() {
            text.push_str(&format!(
                "  ·  {} {}",
                concise(&self.order.key),
                if self.order.desc { "降序" } else { "升序" }
            ));
        }
        text
    }
}
