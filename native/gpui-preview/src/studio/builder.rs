//! A partially edited form belongs to one tab and one version of its DSL.
//! Only opted-in drafts persist pending fields. History records the submitted editor.
use super::*;

use store::Condition;

#[derive(PartialEq, Eq)]
pub(crate) struct FormDraft {
    source: SharedString,
    fields: Condition,
}
impl QueryTab {
    pub(crate) fn pending_condition(&self, cx: &App) -> Option<&Condition> {
        self.condition
            .as_ref()
            .filter(|c| c.source == self.editor.read(cx).value())
            .map(|c| &c.fields)
    }
}
impl FormDraft {
    pub(crate) fn restore(source: SharedString, fields: Condition) -> Option<Self> {
        (fields.operator < query::OPERATORS.len()).then_some(Self { source, fields })
    }
}
impl Panel {
    fn apply_condition(&mut self, fields: &Condition, w: &mut Window, cx: &mut Context<Workbench>) {
        self.operator = fields.operator;
        set(&self.principal, &fields.field, w, cx);
        set(&self.field, &fields.value, w, cx);
        set(&self.count, &fields.count, w, cx);
        set(&self.aux, &fields.order, w, cx);
        self.editor = cx.new(|cx| {
            EditorState::new(w, cx)
                .line_number(true)
                .default_value(fields.filters.clone())
        });
    }
    fn from_query(tab: &QueryTab, solr: bool, cx: &App) -> Condition {
        let source = tab.editor.read(cx).value();
        let q = query::body(&source).unwrap_or_default();
        let count = q[if solr { "rows" } else { "size" }]
            .as_u64()
            .unwrap_or(20)
            .to_string();
        if solr {
            let filters = match &q["fq"] {
                Value::Array(a) => a
                    .iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join("\n"),
                Value::String(s) => s.clone(),
                _ => String::new(),
            };
            Condition {
                field: q["q"].as_str().unwrap_or("*:*").to_owned(),
                value: q["start"].as_u64().unwrap_or(0).to_string(),
                order: q["sort"].as_str().unwrap_or_default().to_owned(),
                operator: 0,
                count,
                filters,
            }
        } else {
            let filter = query::simple_filter(&q);
            let (field, operator, value) = if let Some(condition) = filter {
                (condition.field, condition.operator, condition.value)
            } else {
                let first = tab.schema["fields"][0]["name"].as_str().unwrap_or_default();
                (first.to_owned(), 0, String::new())
            };
            Condition {
                field,
                operator,
                value,
                count,
                order: String::new(),
                filters: String::new(),
            }
        }
    }
}
impl Workbench {
    pub(crate) fn remember_condition(&mut self, cx: &mut Context<Self>) {
        let Some(p) = self.panel.as_ref().filter(|p| p.page == Builder) else {
            return;
        };
        if p.editor.read(cx).is_composing()
            || [&p.principal, &p.field, &p.aux, &p.count]
                .iter()
                .any(|input| input.read(cx).is_composing())
        {
            return;
        }
        let fields = Condition {
            field: p.principal.read(cx).value().to_string(),
            operator: p.operator,
            value: p.field.read(cx).value().to_string(),
            order: p.aux.read(cx).value().to_string(),
            count: p.count.read(cx).value().to_string(),
            filters: p.editor.read(cx).value().to_string(),
        };
        let next = (p.original_condition.as_ref() != Some(&fields)).then(|| FormDraft {
            source: self.tab().editor.read(cx).value(),
            fields,
        });
        if self.tab().condition != next {
            self.tab_mut().condition = next;
            self.edited(self.active().id, cx);
        }
    }
    pub(super) fn prepare_builder(&self, ui: &mut Panel, w: &mut Window, cx: &mut Context<Self>) {
        let tab = self.tab();
        let baseline = Panel::from_query(tab, self.active().engine == 2, cx);
        ui.apply_condition(tab.pending_condition(cx).unwrap_or(&baseline), w, cx);
        ui.original_condition = Some(baseline);
        let id = ui.id;
        for input in [&ui.principal, &ui.count, &ui.aux, &ui.field] {
            let mut previous = input.read(cx).value();
            cx.observe(input, move |s, input, cx| {
                let current = input.read(cx).value();
                if previous != current {
                    previous = current;
                    s.condition_edited(id, cx);
                }
            })
            .detach();
        }
        let mut previous = ui.editor.read(cx).value();
        cx.observe(&ui.editor, move |s, input, cx| {
            let current = input.read(cx).value();
            if previous != current {
                previous = current;
                s.condition_edited(id, cx);
            }
        })
        .detach();
    }

    pub(super) fn condition_edited(&mut self, id: u64, cx: &mut Context<Self>) {
        if let Some(p) = self.panel.as_mut().filter(|p| p.id == id) {
            p.result = None;
            p.status.clear();
            p.error = false;
            self.remember_condition(cx);
            cx.notify();
        }
    }
    pub(super) fn reset_condition(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let draft = Panel::from_query(self.tab(), self.active().engine == 2, cx);
        let ui = self.panel_mut();
        // Retain the observed entities, including the fq editor.
        ui.original_condition = Some(draft.clone());
        ui.operator = draft.operator;
        set(&ui.principal, draft.field, w, cx);
        set(&ui.field, draft.value, w, cx);
        set(&ui.count, draft.count, w, cx);
        set(&ui.aux, draft.order, w, cx);
        ui.editor
            .update(cx, |editor, cx| editor.set_value(draft.filters, w, cx));
        self.condition_edited(self.panel().id, cx);
    }

    pub(super) fn run_condition(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.can_run() || self.composing(w, cx) {
            self.panel_error("请选择目标并等待当前查询结束", cx);
            return;
        }
        let body = match self.builder(None, cx) {
            Ok(body) => body,
            Err(err) => {
                self.panel_error(
                    if err == Failure::Invalid {
                        "请核对字段、条件值和每页条数"
                    } else {
                        err.message()
                    },
                    cx,
                );
                return;
            }
        };
        let target = self.tab().target.clone();
        let previous = self.tab().id;
        self.apply_text(
            Text {
                title: "条件查询".into(),
                target: target.clone(),
                body,
                active: true,
                from_form: true,
                ..Text::default()
            },
            w,
            cx,
        );
        if self.tab().id != previous && self.tab().target == target {
            self.run(w, cx);
        }
    }
}
