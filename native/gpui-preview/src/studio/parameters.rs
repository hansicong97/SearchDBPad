use super::*;
use query::template::{Template, example};

pub(super) struct Parameters {
    pub source: Text,
    pub template: Template,
    pub fields: Vec<Entity<InputState>>,
    pub preview: Option<String>,
}

impl Parameters {
    pub fn new(
        source: Text,
        template: Template,
        owner: u64,
        w: &mut Window,
        cx: &mut Context<Workbench>,
    ) -> Self {
        let fields = template
            .fields()
            .map(|p| {
                let control = input("", "请输入参数值", w, cx);
                set(&control, &p.initial, w, cx);
                let mut previous = control.read(cx).value();
                cx.observe(&control, move |s, input, cx| {
                    // set_value (including a restored field) need not emit a
                    // keyboard Change event. Compare the value on notification.
                    let current = input.read(cx).value();
                    if current == previous {
                        return;
                    }
                    previous = current;
                    if let Some(panel) = s.panel.as_mut().filter(|p| p.id == owner)
                        && let Some(args) = panel.parameters.as_mut()
                    {
                        args.preview = None;
                        panel.result = None;
                        panel.status.clear();
                        panel.error = false;
                        cx.notify();
                    }
                })
                .detach();
                control
            })
            .collect();
        Self {
            source,
            template,
            fields,
            preview: None,
        }
    }
}

impl Workbench {
    pub(super) fn open_template(
        &mut self,
        text: Text,
        template: Template,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_panel(Page::Parameters, w, cx);
        if let Some(p) = self.panel.as_mut().filter(|p| p.page == Page::Parameters) {
            p.status.clear();
            p.error = false;
            p.parameters = Some(Parameters::new(text, template, p.id, w, cx));
            cx.notify();
        }
    }
    pub(super) fn edit_template(&mut self, sample: bool, w: &mut Window, cx: &mut Context<Self>) {
        if self.composing(w, cx) {
            return;
        }
        let source = if sample {
            Text {
                title: "分页模板".into(),
                target: self.tab().target.clone(),
                body: example(self.active().engine == 2),
                active: true,
                ..Text::default()
            }
        } else if let Some(args) = &self.panel().parameters {
            args.source.clone()
        } else {
            return;
        };
        self.apply_text(source, w, cx);
        self.shelf.note = "已在新标签打开模板。编辑后可保存为收藏，填写参数后再运行。".into();
    }
    pub(super) fn fill_template(&mut self, open: bool, w: &mut Window, cx: &mut Context<Self>) {
        if self.composing(w, cx) {
            return;
        }
        let Some(form) = self.panel().parameters.as_ref() else {
            return;
        };
        let values: Vec<String> = form
            .fields
            .iter()
            .map(|f| f.read(cx).value().to_string())
            .collect();
        let error = form
            .template
            .fields()
            .zip(&values)
            .find(|(field, val)| !field.valid(val))
            .map(|(bad, _)| format!("「{}」需要{}，请检查格式和精度", bad.name, bad.kind.label()));
        if let Some(error) = error {
            self.panel_error(error, cx);
            return;
        }
        let rendered = match form.template.render(&values, self.active().engine == 2) {
            Ok(text) => text,
            Err(_) => {
                self.panel_error(
                    "参数生成的请求不符合当前引擎限制，请检查字段、类型或每页条数",
                    cx,
                );
                return;
            }
        };
        if open {
            if form.preview.as_ref() != Some(&rendered) || self.panel().result.is_none() {
                self.panel_error("参数已更改，请重新预览请求", cx);
                return;
            }
            let source = Text {
                body: rendered,
                ..form.source.clone()
            };
            self.apply_text(source, w, cx);
        } else {
            self.panel_mut().show(query::body(&rendered).unwrap());
            self.panel_mut().parameters.as_mut().unwrap().preview = Some(rendered);
            self.message("请核对下方请求，打开后仍需手动运行。", cx);
        }
    }
}
