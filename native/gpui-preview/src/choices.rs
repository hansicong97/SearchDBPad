//! One keyboard-navigable popup for native toolbar dropdowns, editable
//! suggestions and context actions. The owner input keeps IME focus.
use super::*;
use std::{cell::Cell, rc::Rc};

type Handler = Box<dyn FnOnce(&mut Workbench, &mut Window, &mut Context<Workbench>)>;

pub(crate) struct Choice {
    label: String,
    hint: String,
    checked: bool,
    action: Option<Handler>,
}

impl Choice {
    pub(crate) fn new(
        label: impl Into<String>,
        action: impl FnOnce(&mut Workbench, &mut Window, &mut Context<Workbench>) + 'static,
    ) -> Self {
        Self {
            label: label.into(),
            hint: String::new(),
            checked: false,
            action: Some(Box::new(action)),
        }
    }
    pub(crate) fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = hint.into();
        self
    }
    pub(crate) fn checked(mut self, checked: bool) -> Self {
        self.checked = checked;
        self
    }
    pub(crate) fn enabled(mut self, enabled: bool) -> Self {
        if !enabled {
            self.action = None;
        }
        self
    }
    pub(crate) fn divider() -> Self {
        Self {
            label: String::new(),
            hint: String::new(),
            checked: false,
            action: None,
        }
    }
}

/// Capture the actual layout rectangle, including sidebar, DPI and scrolling.
#[derive(Clone, Default)]
pub(crate) struct Trigger(Rc<Cell<Bounds<Pixels>>>);
impl Trigger {
    pub(crate) fn track(&self) -> impl IntoElement + use<> {
        let rect = self.0.clone();
        canvas(move |bounds, _, _| rect.set(bounds), |_, _, _, _| {})
            .absolute()
            .top_0()
            .left_0()
            .size_full()
    }
    pub(crate) fn bounds(&self) -> Bounds<Pixels> {
        self.0.get()
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ChoiceKind {
    Menu,
    Dropdown,
    Field,
    FilterValue,
    Cell,
}

#[derive(Debug, PartialEq, Eq)]
enum EnterAction {
    Choose(usize),
    ApplyTyped,
    Dismiss,
}

struct Search {
    input: Entity<InputState>,
    _on_edit: Subscription,
    edited: bool,
}

pub(crate) struct Choices {
    anchor: Bounds<Pixels>,
    width: f32,
    caption: String,
    rows: Vec<Choice>,
    index: Option<usize>,
    scroll: ScrollHandle,
    kind: ChoiceKind,
    search: Option<Search>,
    owner: usize,
}

impl Choices {
    fn new(
        anchor: Bounds<Pixels>,
        width: f32,
        rows: Vec<Choice>,
        owner: usize,
        kind: ChoiceKind,
    ) -> Self {
        let checked = rows.iter().position(|r| r.checked && r.action.is_some());
        let scroll = ScrollHandle::new();
        if let Some(index) = checked {
            scroll.scroll_to_item(index);
        }
        Self {
            anchor,
            width,
            rows,
            caption: String::new(),
            // A check mark records the existing value, never a keyboard choice.
            index: checked.filter(|_| kind != ChoiceKind::FilterValue),
            scroll,
            kind,
            search: None,
            owner,
        }
    }

    fn trigger_press(&self, button: MouseButton, position: Point<Pixels>) -> bool {
        self.kind != ChoiceKind::Menu
            && button == MouseButton::Left
            && self.anchor.contains(&position)
    }

    fn toggle(open: &mut Option<Self>, next: Self) {
        let same = open.as_ref().is_some_and(|menu| {
            menu.owner == next.owner && menu.kind == next.kind && menu.anchor == next.anchor
        });
        *open = (!same).then_some(next);
    }

    fn visible(&self, cx: &App) -> Vec<usize> {
        // Opening on an existing choice shows the whole list. A field type
        // typed before opening the dropdown is already a search.
        let Some(search) = &self.search else {
            return self.matching("");
        };
        if search.edited || (self.kind == ChoiceKind::Field && !self.rows.iter().any(|r| r.checked))
        {
            self.matching(&search.input.read(cx).value())
        } else {
            self.matching("")
        }
    }

    fn matching(&self, query: &str) -> Vec<usize> {
        let query = query.trim().to_lowercase();
        self.rows
            .iter()
            .enumerate()
            .filter(|(_, row)| {
                query.is_empty()
                    || row.label.to_lowercase().contains(&query)
                    || (self.kind == ChoiceKind::Field && row.hint.to_lowercase().contains(&query))
            })
            .map(|(i, _)| i)
            .collect()
    }

    fn current(&self, visible: &[usize]) -> Option<usize> {
        let selected = self.index.filter(|i| visible.contains(i));
        if self.kind == ChoiceKind::FilterValue {
            return selected;
        }
        selected.or_else(|| {
            visible
                .iter()
                .copied()
                .find(|i| self.rows[*i].action.is_some())
        })
    }

    fn enter_action(&self, visible: &[usize], input_focused: bool) -> EnterAction {
        match self.current(visible) {
            Some(i) => EnterAction::Choose(i),
            None if self.kind == ChoiceKind::FilterValue && input_focused => {
                EnterAction::ApplyTyped
            }
            None => EnterAction::Dismiss,
        }
    }

    fn hover(&mut self, i: usize) -> bool {
        if self.kind == ChoiceKind::FilterValue || self.index == Some(i) {
            return false;
        }
        self.index = Some(i);
        true
    }

    fn edited(&mut self) {
        if let Some(search) = &mut self.search {
            search.edited = true;
        }
        if self.kind == ChoiceKind::FilterValue {
            self.index = None;
        }
    }

    fn navigate(&mut self, visible: &[usize], up: bool) {
        let rows: Vec<_> = visible
            .iter()
            .copied()
            .filter(|i| self.rows[*i].action.is_some())
            .collect();
        if rows.is_empty() {
            return;
        }
        let next = match self
            .current(visible)
            .and_then(|i| rows.iter().position(|v| *v == i))
        {
            Some(i) => tabs::neighbor(i, rows.len(), up),
            None if up => rows.len() - 1,
            None => 0,
        };
        self.index = Some(rows[next]);
        if let Some(pos) = visible.iter().position(|v| *v == rows[next]) {
            self.scroll.scroll_to_item(pos);
        }
    }
}

impl Workbench {
    pub(crate) fn choices(
        &mut self,
        anchor: Bounds<Pixels>,
        width: f32,
        rows: Vec<Choice>,
        cx: &mut Context<Self>,
    ) {
        self.choices = Some(Choices::new(
            anchor,
            width,
            rows,
            self.tab().id,
            ChoiceKind::Menu,
        ));
        cx.notify();
    }

    pub(crate) fn dropdown(
        &mut self,
        anchor: Bounds<Pixels>,
        width: f32,
        rows: Vec<Choice>,
        kind: ChoiceKind,
        cx: &mut Context<Self>,
    ) {
        let next = Choices::new(anchor, width, rows, self.tab().id, kind);
        Choices::toggle(&mut self.choices, next);
        cx.notify();
    }

    pub(crate) fn suggestions(
        &mut self,
        input: &Entity<InputState>,
        caption: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(menu) = &mut self.choices {
            menu.caption = caption.into();
            let on_edit = cx.subscribe(input, |s, input, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change)
                    && let Some(menu) = &mut s.choices
                    && menu
                        .search
                        .as_ref()
                        .is_some_and(|search| search.input == input)
                {
                    menu.edited();
                    cx.notify();
                }
            });
            menu.search = Some(Search {
                input: input.clone(),
                _on_edit: on_edit,
                edited: false,
            });
            if !input.focus_handle(cx).is_focused(w) {
                input.update(cx, |e, cx| e.focus(w, cx));
            }
        }
    }

    fn choose(&mut self, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        if self.composing(w, cx) {
            return;
        }
        let Some(mut choices) = self.choices.take() else {
            return;
        };
        if choices.owner == self.tab().id
            && self.panel.is_none()
            && self.confirm.is_none()
            && let Some(action) = choices.rows.get_mut(index).and_then(|r| r.action.take())
        {
            action(self, w, cx);
        }
        cx.notify();
    }

    pub(crate) fn menu_key(&mut self, key: &str, w: &mut Window, cx: &mut Context<Self>) -> bool {
        let owner = self.tab().id;
        let Some(menu) = &mut self.choices else {
            return false;
        };
        match key {
            "escape" | "tab" => {
                self.choices = None;
                cx.notify();
                return key == "escape";
            }
            "enter" => {
                let focused = menu.owner == owner
                    && menu
                        .search
                        .as_ref()
                        .is_some_and(|search| search.input.focus_handle(cx).is_focused(w));
                match menu.enter_action(&menu.visible(cx), focused) {
                    EnterAction::Choose(i) => self.choose(i, w, cx),
                    action => {
                        self.choices = None;
                        cx.notify();
                        // Let target_enter apply the focused input on this same key.
                        return action != EnterAction::ApplyTyped;
                    }
                }
            }
            "up" | "down" => {
                let visible = menu.visible(cx);
                menu.navigate(&visible, key == "up");
                cx.notify();
            }
            _ => return false,
        }
        true
    }

    pub(crate) fn choice_view(&self, p: Palette, cx: &Context<Self>) -> Option<AnyElement> {
        let menu = self.choices.as_ref()?;
        if menu.owner != self.tab().id {
            return None;
        }
        let visible = menu.visible(cx);
        let current = menu.current(&visible);
        let height = if menu.search.is_some() { 244. } else { 350. };
        let list = div()
            .id("dropdown-list")
            .max_h(px(height))
            .overflow_y_scroll()
            .track_scroll(&menu.scroll)
            .when(visible.is_empty(), |b| {
                b.child(
                    div()
                        .text_color(p.muted)
                        .p(px(8.))
                        .child("无匹配项，可手动输入"),
                )
            })
            .children(visible.iter().map(|&i| {
                let choice = &menu.rows[i];
                if choice.label.is_empty() && choice.action.is_none() {
                    return div().h(px(1.)).bg(p.border).my(px(4.)).into_any_element();
                }
                let enabled = choice.action.is_some();
                div()
                    .id(("option", i))
                    .flex()
                    .items_center()
                    .h(px(30.))
                    .px(px(9.))
                    .gap(px(9.))
                    .rounded(px(4.))
                    .when(!enabled, |d| d.opacity(0.46))
                    .when(enabled, |d| {
                        d.cursor_pointer()
                            .when(current == Some(i), |d| d.bg(p.soft))
                            .hover(move |d| d.bg(p.soft))
                            .on_mouse_move(cx.listener(move |s, _, _, cx| {
                                if let Some(menu) = &mut s.choices
                                    && menu.hover(i)
                                {
                                    cx.notify();
                                }
                            }))
                            .on_click(cx.listener(move |s, _, w, cx| s.choose(i, w, cx)))
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(choice.label.clone()),
                    )
                    .when(!choice.hint.is_empty(), |d| {
                        d.child(
                            div()
                                .text_size(px(12.))
                                .text_color(p.muted)
                                .truncate()
                                .child(choice.hint.clone()),
                        )
                    })
                    .when(choice.checked, |d| {
                        d.child(
                            div()
                                .text_color(p.accent)
                                .child(gpui_component::IconName::Check),
                        )
                    })
                    .into_any_element()
            }));
        let body = div()
            .id("dropdown")
            .occlude()
            .w(px(menu.width))
            .p(px(4.))
            .bg(p.raised)
            .rounded(px(8.))
            .shadow_lg()
            .border_1()
            .border_color(p.border)
            .text_color(p.ink)
            .text_size(px(13.))
            .on_mouse_down(MouseButton::Left, |_, w, cx| {
                w.prevent_default();
                cx.stop_propagation();
            })
            .on_mouse_down_out(cx.listener(|s, e: &MouseDownEvent, _, cx| {
                // Outside presses run in capture, before the trigger can toggle.
                if s.choices
                    .as_ref()
                    .is_some_and(|menu| menu.trigger_press(e.button, e.position))
                {
                    return;
                }
                s.choices = None;
                cx.notify();
            }))
            .when(!menu.caption.is_empty(), |d| {
                d.child(
                    div()
                        .px(px(9.))
                        .py(px(4.))
                        .text_color(p.muted)
                        .text_size(px(12.))
                        .child(menu.caption.clone()),
                )
            })
            .child(list);
        Some(
            deferred(
                anchored()
                    .attach(menu.anchor, Anchor::BottomLeft)
                    .offset(point(px(0.), px(3.)))
                    .snap_to_window_with_margin(px(5.))
                    .child(body),
            )
            .with_priority(4)
            .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{Bounds, Choice, ChoiceKind, Choices, EnterAction};
    use crate::filters::{Clause, Kind, Op, Sort, build};
    use gpui::{MouseButton, point, px, size};
    use serde_json::{Value, json};

    fn menu(kind: ChoiceKind) -> Choices {
        let rows = vec![
            Choice::new("failed", |_, _, _| {})
                .checked(true)
                .hint("keyword"),
            Choice::new("failure", |_, _, _| {}).hint("text"),
            Choice::new("123", |_, _, _| {}).hint("long"),
        ];
        let anchor = Bounds::new(point(px(20.), px(20.)), size(px(160.), px(32.)));
        Choices::new(anchor, 200., rows, 1, kind)
    }

    #[test]
    fn trigger_press_survives_capture_then_second_click_only_closes_the_popup() {
        let arrow = point(px(170.), px(36.));
        for kind in [
            ChoiceKind::Field,
            ChoiceKind::FilterValue,
            ChoiceKind::Cell,
            ChoiceKind::Dropdown,
        ] {
            let mut open = None;
            Choices::toggle(&mut open, menu(kind));
            let current = open.as_ref().unwrap();
            assert!(current.trigger_press(MouseButton::Left, arrow));
            assert!(current.trigger_press(MouseButton::Left, current.anchor.center()));
            assert!(!current.trigger_press(MouseButton::Right, arrow));
            assert!(!current.trigger_press(MouseButton::Left, point(px(181.), px(36.))));
            Choices::toggle(&mut open, menu(kind));
            assert!(open.is_none());
        }
        assert!(!menu(ChoiceKind::Menu).trigger_press(MouseButton::Left, arrow));
        let mut open = Some(menu(ChoiceKind::Field));
        let mut other = menu(ChoiceKind::Field);
        other.owner = 2;
        Choices::toggle(&mut open, other);
        assert_eq!(open.unwrap().owner, 2);
    }

    #[test]
    fn enter_applies_typed_literals_even_with_a_checked_or_hovered_match() {
        let mut menu = menu(ChoiceKind::FilterValue);
        assert_eq!(
            menu.enter_action(&menu.matching(""), true),
            EnterAction::ApplyTyped
        );
        for (raw, kind, expected) in [
            ("FAILED", Kind::Keyword, json!("FAILED")),
            ("fail", Kind::Keyword, json!("fail")),
            ("ail", Kind::Keyword, json!("ail")),
            ("failed", Kind::Keyword, json!("failed")),
            ("未匹配", Kind::Keyword, json!("未匹配")),
            (" failed ", Kind::Keyword, json!(" failed ")),
            ("12", Kind::Number, json!(12)),
        ] {
            menu.edited();
            let visible = menu.matching(raw);
            if let Some(&i) = visible.first() {
                assert!(!menu.hover(i));
            }
            assert_eq!(menu.enter_action(&visible, true), EnterAction::ApplyTyped);
            let clause = Clause {
                field: "field".into(),
                kind,
                op: Op::Equal,
                low: raw.into(),
                high: String::new(),
            };
            let body = build(&[clause], false, &Sort::default(), 50).unwrap();
            let body: Value = serde_json::from_str(&body).unwrap();
            assert_eq!(body["query"]["term"]["field"], expected);
        }
        assert_eq!(menu.enter_action(&[], false), EnterAction::Dismiss);
    }

    #[test]
    fn keyboard_choice_is_explicit_and_expires_on_the_next_edit() {
        let mut menu = menu(ChoiceKind::FilterValue);
        let visible = menu.matching("fa");
        menu.navigate(&visible, false);
        assert_eq!(menu.enter_action(&visible, true), EnterAction::Choose(0));
        assert!(!menu.hover(1));
        assert_eq!(menu.enter_action(&visible, true), EnterAction::Choose(0));
        menu.navigate(&visible, false);
        assert_eq!(menu.enter_action(&visible, true), EnterAction::Choose(1));
        menu.edited();
        assert_eq!(
            menu.enter_action(&menu.matching("fai"), true),
            EnterAction::ApplyTyped
        );
        menu.navigate(&visible, true);
        assert_eq!(menu.enter_action(&visible, true), EnterAction::Choose(1));
        menu.edited();
        menu.navigate(&[], true);
        assert_eq!(menu.enter_action(&[], true), EnterAction::ApplyTyped);
    }

    #[test]
    fn only_fields_search_types_and_other_dropdowns_keep_keyboard_selection() {
        let field = menu(ChoiceKind::Field);
        assert_eq!(field.matching(" KEYword "), vec![0]);
        assert_eq!(field.matching("ext"), vec![1]);
        assert_eq!(field.matching("FAI"), vec![0, 1]);
        assert_eq!(
            field.enter_action(&field.matching("long"), true),
            EnterAction::Choose(2)
        );
        assert!(menu(ChoiceKind::FilterValue).matching("keyword").is_empty());
        for kind in [
            ChoiceKind::Field,
            ChoiceKind::Cell,
            ChoiceKind::Dropdown,
            ChoiceKind::Menu,
        ] {
            let mut menu = menu(kind);
            let visible = menu.matching("");
            assert_eq!(menu.enter_action(&visible, true), EnterAction::Choose(0));
            menu.navigate(&visible, true);
            assert_eq!(menu.enter_action(&visible, true), EnterAction::Choose(2));
            menu.navigate(&visible, false);
            assert_eq!(menu.enter_action(&visible, true), EnterAction::Choose(0));
            assert_eq!(menu.enter_action(&[], true), EnterAction::Dismiss);
        }
    }
}
