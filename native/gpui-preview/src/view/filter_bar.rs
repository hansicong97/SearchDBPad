mod controls;
use super::*;
use crate::filters::{self, CellFilter, Clause, Kind, Op, Sort};

struct Condition {
    solr: bool,
    field: Entity<InputState>,
    low: Entity<InputState>,
    high: Entity<InputState>,
    op: Option<Op>,
}
pub(crate) struct Browse {
    pub(super) visible: bool,
    pub(crate) page: u64,
    pub(crate) first_page: Option<FirstPage>,
    rows: Vec<Condition>,
    editing: Option<EntityId>,
    sort: Entity<InputState>,
    desc: bool,
    pub(crate) order: Sort,
    applied: Vec<Clause>,
    pub(super) error: String,
}

fn edit(hint: &'static str, w: &mut Window, cx: &mut Context<Workbench>) -> Entity<InputState> {
    let field = input("", hint, w, cx);
    cx.subscribe(&field, |s, input, event: &InputEvent, cx| {
        if let Some(b) = &mut s.tab_mut().browse {
            if matches!(event, InputEvent::Focus) {
                // The field picker can take focus. Remember the row, not its
                // position, so removing a preceding condition cannot retarget it.
                if input == b.sort {
                    b.editing = None;
                } else if let Some(row) = b
                    .rows
                    .iter()
                    .find(|r| input == r.field || input == r.low || input == r.high)
                {
                    b.editing = Some(row.field.entity_id());
                }
            } else if matches!(event, InputEvent::Change) {
                b.error.clear();
                cx.notify();
            }
        }
    })
    .detach();
    field
}

impl QueryTab {
    pub(crate) fn field_type(&self, key: &str) -> &str {
        self.schema["fields"]
            .as_array()
            .and_then(|fields| fields.iter().find(|field| field["name"] == key))
            .and_then(|field| field["type"].as_str())
            .unwrap_or("")
    }
    pub(crate) fn kind(&self, key: &str) -> Kind {
        Kind::for_field(key, self.field_type(key))
    }

    pub(crate) fn candidates(&self, sort: bool, solr: bool) -> Vec<(String, String)> {
        let mut names = std::collections::BTreeMap::new();
        if !solr && !sort {
            names.insert("_id".to_owned(), "ID".to_owned());
        }
        for field in self.schema["fields"].as_array().into_iter().flatten() {
            if let Some(key) = field["name"].as_str() {
                names.insert(key.into(), field["type"].as_str().unwrap_or("").into());
            }
        }
        for (key, _, _, _) in self.grid.options() {
            if !key.contains(['"', '[', ']']) {
                names.entry(key.to_owned()).or_default();
            }
        }
        names
            .into_iter()
            .filter(|(name, kind)| !sort || Kind::for_field(name, kind).sortable(name))
            .collect()
    }
}

impl Condition {
    fn new(solr: bool, w: &mut Window, cx: &mut Context<Workbench>) -> Self {
        let field = edit(if solr { "*:*" } else { "字段" }, w, cx);
        cx.subscribe_in(&field, w, |s, field, event: &InputEvent, w, cx| {
            if matches!(event, InputEvent::Change)
                && s.active().engine != 2
                && let Some(b) = &mut s.tab_mut().browse
                && let Some(row) = b.rows.iter_mut().find(|r| r.field == *field)
            {
                row.op = None;
                row.low.update(cx, |e, cx| e.set_value("", w, cx));
                row.high.update(cx, |e, cx| e.set_value("", w, cx));
                cx.notify();
            }
        })
        .detach();
        Self {
            solr,
            field,
            low: edit(if solr { "如 status:failed" } else { "值" }, w, cx),
            high: edit("最大值", w, cx),
            op: None,
        }
    }

    fn clause(&self, tab: &QueryTab, cx: &App) -> Clause {
        let field = self.field.read(cx).value().trim().to_owned();
        let kind = if self.solr {
            Kind::Unknown
        } else {
            tab.kind(&field)
        };
        let op = self.op.unwrap_or(kind.operations()[0]);
        Clause {
            field,
            kind,
            op,
            low: if op == Op::Exists {
                String::new()
            } else {
                self.low.read(cx).value().to_string()
            },
            high: if op == Op::Between {
                self.high.read(cx).value().to_string()
            } else {
                String::new()
            },
        }
    }

    fn fill(&mut self, key: &str, op: Option<Op>, value: &str, w: &mut Window, cx: &mut App) {
        self.field
            .update(cx, |e, cx| e.set_value(key.to_owned(), w, cx));
        self.op = op;
        self.low
            .update(cx, |e, cx| e.set_value(value.to_owned(), w, cx));
        self.high.update(cx, |e, cx| {
            e.set_value(
                if op == Some(Op::Between) {
                    value.to_owned()
                } else {
                    String::new()
                },
                w,
                cx,
            )
        });
    }
}

impl Browse {
    pub(super) fn new(page: u64, solr: bool, w: &mut Window, cx: &mut Context<Workbench>) -> Self {
        Self {
            page,
            first_page: None,
            visible: false,
            rows: vec![Condition::new(solr, w, cx)],
            editing: None,
            sort: edit("排序字段", w, cx),
            desc: true,
            order: Sort::default(),
            applied: vec![],
            error: String::new(),
        }
    }
    pub(super) fn composing(&self, cx: &App) -> bool {
        self.sort.read(cx).is_composing()
            || self.rows.iter().any(|r| {
                [&r.field, &r.low, &r.high]
                    .iter()
                    .any(|e| e.read(cx).is_composing())
            })
    }
    fn draft(&self, tab: &QueryTab, cx: &App) -> Vec<Clause> {
        let mut clauses: Vec<_> = self.rows.iter().map(|r| r.clause(tab, cx)).collect();
        if clauses.len() == 1 && clauses[0].empty() {
            clauses.clear();
        }
        clauses
    }
    fn sort(&self, cx: &App) -> Sort {
        Sort {
            key: self.sort.read(cx).value().trim().to_owned(),
            desc: self.desc,
        }
    }
    pub(crate) fn dirty(&self, tab: &QueryTab, cx: &App) -> bool {
        self.sort(cx) != self.order || self.draft(tab, cx) != self.applied
    }
    fn sync_sort(&mut self, order: &Sort, w: &mut Window, cx: &mut App) {
        self.sort
            .update(cx, |e, cx| e.set_value(order.key.clone(), w, cx));
        self.desc = order.desc;
    }
    pub(crate) fn room(&self, tab: &QueryTab, cx: &App) -> bool {
        self.rows.len() < 4 || self.rows.iter().any(|r| r.clause(tab, cx).empty())
    }
    pub(super) fn focused(&self, w: &Window, cx: &App) -> bool {
        self.visible
            && (self.sort.focus_handle(cx).is_focused(w)
                || self.rows.iter().any(|r| {
                    [&r.field, &r.low, &r.high]
                        .iter()
                        .any(|e| e.focus_handle(cx).is_focused(w))
                }))
    }
}

fn field_row<T: Eq>(rows: impl Iterator<Item = (T, bool)>, editing: Option<T>) -> Option<usize> {
    let mut last = None;
    let mut blank = None;
    for (i, (id, empty)) in rows.enumerate() {
        if editing.as_ref() == Some(&id) {
            return Some(i);
        }
        if empty {
            blank = Some(i);
        }
        last = Some(i);
    }
    blank.or(last)
}

impl Workbench {
    pub(super) fn open_browse(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let ws = self.active_mut();
        let connection = ws.connection_id();
        let tab = &mut ws.tabs[ws.current];
        let Some(browse) = &mut tab.browse else {
            return;
        };
        if tab.favorites
            || tab.state != Status::Idle
            || browse.first_page.is_some()
            || !ws.catalog.contains(&tab.target)
        {
            return;
        }
        match FirstPage::new(connection, &tab.target, ws.engine, browse.page) {
            Ok(first) => {
                tab.editor
                    .update(cx, |e, cx| e.set_value(first.body.clone(), w, cx));
                browse.first_page = Some(first);
            }
            Err(err) => tab.state = Status::Error(err.into()),
        }
        self.start_next_browse(self.selected, w, cx);
        cx.notify();
    }

    pub(super) fn filter_field(&mut self, name: &str, w: &mut Window, cx: &mut Context<Self>) {
        if self.composing(w, cx) {
            return;
        }
        let Some(b) = &self.tab().browse else {
            return;
        };
        let rows = b
            .rows
            .iter()
            .map(|r| (r.field.entity_id(), r.clause(self.tab(), cx).empty()));
        let Some(index) = field_row(rows, b.editing) else {
            return;
        };
        if self.active().engine == 2 {
            self.choose_field(index, &format!("{name}:*"), w, cx);
        } else {
            self.choose_field(index, name, w, cx);
        }
        self.tab_mut().drawer = false;
        cx.notify();
    }

    fn choose_field(&mut self, index: usize, name: &str, w: &mut Window, cx: &mut Context<Self>) {
        let kind = self.tab().kind(name);
        if let Some(b) = &mut self.tab_mut().browse
            && let Some(row) = b.rows.get_mut(index)
        {
            b.visible = true;
            b.error.clear();
            b.editing = Some(row.field.entity_id());
            if row.field.read(cx).value() != name {
                row.fill(name, None, "", w, cx);
            }
            if matches!(kind, Kind::Date | Kind::Unsupported) {
                row.field.update(cx, |e, cx| e.focus(w, cx));
            } else {
                row.low.update(cx, |e, cx| e.focus(w, cx));
            }
        }
        cx.notify();
    }

    pub(super) fn apply_filters(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.composing(w, cx) || self.panel.is_some() || self.confirm.is_some() {
            return;
        }
        let Some(b) = &self.tab().browse else {
            return;
        };
        if !self.can_run() {
            if self.running().is_some() {
                self.shelf.note = Self::APPLY_BUSY.into();
            }
            cx.notify();
            return;
        }
        let clauses = b.draft(self.tab(), cx);
        let sort = b.sort(cx);
        let built = if !sort.key.is_empty() && !self.tab().kind(&sort.key).sortable(&sort.key) {
            Err("该字段不支持排序，请选择其他字段。")
        } else {
            filters::build(&clauses, self.active().engine == 2, &sort, b.page)
        };
        let b = self.tab_mut().browse.as_mut().unwrap();
        match built {
            Ok(body) => {
                b.error.clear();
                b.order = sort;
                b.applied = clauses;
                self.shelf.note.clear();
                self.tab()
                    .editor
                    .update(cx, |e, cx| e.set_value(body, w, cx));
                self.run(w, cx)
            }
            Err(err) => {
                b.error = err.into();
                b.visible = true;
                cx.notify();
            }
        }
    }

    pub(crate) fn sort_browse(&mut self, order: Sort, w: &mut Window, cx: &mut Context<Self>) {
        if !self.can_run() || self.composing(w, cx) || self.panel.is_some() {
            return;
        }
        let Some(b) = &self.tab().browse else {
            return;
        };
        let Ok(body) = filters::ordered(
            &self.tab().editor.read(cx).value(),
            self.active().engine == 2,
            &order,
            b.page,
        ) else {
            self.shelf.note = "当前请求无法排序。".into();
            cx.notify();
            return;
        };
        let b = self.tab_mut().browse.as_mut().unwrap();
        if b.sort(cx) == b.order {
            b.sync_sort(&order, w, cx);
        }
        b.order = order;
        self.tab()
            .editor
            .update(cx, |e, cx| e.set_value(body, w, cx));
        self.run(w, cx)
    }

    pub(crate) fn filter_cell(
        &mut self,
        key: String,
        value: String,
        action: CellFilter,
        anchor: Bounds<Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(b) = &self.tab().browse else {
            return;
        };
        if action != CellFilter::Append && b.dirty(self.tab(), cx) {
            self.choices(
                anchor,
                236.,
                vec![
                    Choice::new("替换未应用的筛选并查询", move |s, w, cx| {
                        s.use_value(&key, &value, action, w, cx)
                    }),
                    Choice::new("取消，保留原条件", |_, _, _| {}),
                ],
                cx,
            );
            return;
        }
        self.use_value(&key, &value, action, w, cx)
    }

    fn use_value(
        &mut self,
        key: &str,
        value: &str,
        action: CellFilter,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let add = action == CellFilter::Append;
        if self.composing(w, cx) || (!add && !self.can_run()) {
            return;
        }
        let tab = self.tab();
        let Some(b) = &tab.browse else {
            return;
        };
        let kind = tab.kind(key);
        let op = if kind == Kind::Date {
            Op::Between
        } else if action == CellFilter::Exclude {
            Op::NotEqual
        } else {
            Op::Equal
        };
        let at = if add {
            b.rows
                .iter()
                .position(|r| r.clause(tab, cx).empty())
                .unwrap_or(b.rows.len())
        } else {
            0
        };
        if at >= 4 {
            return;
        }
        let b = self.tab_mut().browse.as_mut().unwrap();
        if !add {
            b.rows.truncate(1);
            b.sync_sort(&b.order.clone(), w, cx);
        }
        if at == b.rows.len() {
            b.rows.push(Condition::new(false, w, cx));
        }
        b.rows[at].fill(key, Some(op), value, w, cx);
        b.editing = add.then(|| b.rows[at].field.entity_id());
        b.visible = true;
        b.error.clear();
        if add {
            if kind != Kind::Date {
                b.rows[at].low.update(cx, |e, cx| e.focus(w, cx));
            }
            cx.notify();
        } else {
            self.apply_filters(w, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Clause, Kind, Op, Sort, field_row, filters};
    use serde_json::json;

    #[test]
    fn field_panel_prefers_the_edited_condition_then_the_newest_blank() {
        let mut rows = vec![(10, false)];
        for id in [20, 30, 40] {
            rows.push((id, true));
            assert_eq!(
                field_row(rows.iter().copied(), Some(id)),
                Some(rows.len() - 1)
            );
            assert_eq!(field_row(rows.iter().copied(), None), Some(rows.len() - 1));
        }
        rows[1].1 = false;
        assert_eq!(field_row(rows.iter().copied(), Some(20)), Some(1));
        rows.remove(1);
        assert_eq!(field_row(rows.iter().copied(), Some(30)), Some(1));
        assert_eq!(field_row(rows.iter().copied(), Some(20)), Some(2));
        rows[2].1 = false;
        assert_eq!(field_row(rows.iter().copied(), None), Some(1));
        rows[1].1 = false;
        assert_eq!(field_row(rows.iter().copied(), None), Some(2));
    }

    #[test]
    fn choosing_a_date_in_the_middle_preserves_status_and_the_last_condition() {
        let kind = Kind::for_field("created_at", "date");
        let mut rows = [
            Clause {
                field: "status".into(),
                kind: Kind::Keyword,
                op: Op::Equal,
                low: "failed".into(),
                high: String::new(),
            },
            Clause {
                field: String::new(),
                kind: Kind::Unknown,
                op: Op::Equal,
                low: String::new(),
                high: String::new(),
            },
            Clause {
                field: "amount".into(),
                kind: Kind::Number,
                op: Op::Greater,
                low: "5".into(),
                high: String::new(),
            },
        ];
        let i = field_row(
            rows.iter().enumerate().map(|(i, r)| (i, r.empty())),
            Some(1),
        )
        .unwrap();
        rows[i] = Clause {
            field: "created_at".into(),
            kind,
            op: kind.operations()[0],
            low: "2026-12-27T00:00:00Z".into(),
            high: "2026-12-28T00:00:00Z".into(),
        };
        let body = filters::build(&rows, false, &Sort::default(), 50).unwrap();
        let q = searchdbpad_transport::parse_input(&body).unwrap();
        assert_eq!(
            q["query"]["bool"]["must"],
            json!([
                {"term":{"status":"failed"}},
                {"range":{"created_at":{"gte":"2026-12-27T00:00:00Z","lte":"2026-12-28T00:00:00Z"}}},
                {"range":{"amount":{"gt":5}}}
            ])
        );
    }
}
