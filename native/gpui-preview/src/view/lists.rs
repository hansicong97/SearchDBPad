//! Keep list elements proportional to the viewport. With no filter even a
//! very large catalog needs no matching-index allocation on a query edit.
use super::*;
use std::ops::Range;

pub(crate) struct Matches {
    pub len: usize,
    rows: Option<Vec<usize>>,
}

impl Matches {
    pub fn matching<T>(items: &[T], query: &str, matches: impl Fn(&T, &str) -> bool) -> Self {
        let query = query.trim().to_lowercase();
        let rows = (!query.is_empty()).then(|| {
            items
                .iter()
                .enumerate()
                .filter_map(|(i, item)| matches(item, &query).then_some(i))
                .collect::<Vec<_>>()
        });
        Self {
            len: rows.as_ref().map_or(items.len(), Vec::len),
            rows,
        }
    }
    pub fn index(&self, pos: usize) -> usize {
        self.rows.as_ref().map_or(pos, |indices| indices[pos])
    }
}

impl Workbench {
    pub(super) fn resource_list(&self, names: Matches, p: Palette, cx: &Context<Self>) -> Div {
        let owner = self.active().id;
        let mut body = column().flex_1().px(px(8.));
        if self.active().collapsed {
            return body.hidden();
        }
        if names.len == 0 {
            if !self.active().restricted() {
                body = body.child(hint("没有匹配的资源", p));
            }
            return body;
        }
        let expanded =
            self.active().expanded_name.as_ref().and_then(|n| {
                (0..names.len).position(|i| self.active().catalog[names.index(i)] == *n)
            });
        let rows = uniform_list(
            ("resource-tree", owner),
            names.len + usize::from(expanded.is_some()),
            cx.processor(move |app, range: Range<usize>, _, cx| {
                range
                    .filter_map(|i| {
                        let index = i - usize::from(expanded.is_some_and(|j| j < i));
                        let name = app.active().catalog.get(names.index(index))?.clone();
                        if expanded.is_some_and(|j| i == j + 1) {
                            let count = app.favorite_count(&name, cx);
                            return Some(
                                row()
                                    .id(("saved", i))
                                    .h(px(33.))
                                    .w_full()
                                    .pl(px(62.))
                                    .rounded(px(6.))
                                    .cursor_pointer()
                                    .hover(move |b| b.bg(p.soft))
                                    .child(format!("☆  收藏（{count}）"))
                                    .on_click(cx.listener(move |s, _, w, cx| {
                                        s.open_resource(name.clone(), true, w, cx)
                                    })),
                            );
                        }
                        let expanded_here = expanded == Some(i);
                        let target = name.clone();
                        let entry = row()
                            .id(("name", i))
                            .tab_index(0)
                            .focus_visible(move |b| b.bg(p.soft));
                        #[cfg(feature = "probe")]
                        let entry = studio::driver::mark(entry, &("catalog-row", i).into());
                        Some(
                            entry
                                .tooltip(full_name(name.clone()))
                                .on_mouse_down(MouseButton::Left, |_, w, _| w.prevent_default())
                                .h(px(33.))
                                .w_full()
                                .gap(px(8.))
                                .pl(px(30.))
                                .pr(px(6.))
                                .rounded(px(5.))
                                .cursor_pointer()
                                .when(app.tab().target == name, |b| {
                                    b.bg(p.soft)
                                        .text_color(p.accent)
                                        .font_weight(FontWeight::SEMIBOLD)
                                })
                                .hover(move |s| s.bg(p.soft))
                                .child(
                                    div()
                                        .id(("expand", i))
                                        .child(if expanded_here {
                                            I::ChevronDown
                                        } else {
                                            I::ChevronRight
                                        })
                                        .on_click(cx.listener(move |s, _, _, cx| {
                                            cx.stop_propagation();
                                            s.active_mut().expanded_name =
                                                (!expanded_here).then(|| target.clone());
                                            cx.notify()
                                        })),
                                )
                                .child(I::FileText)
                                .child(div().min_w_0().truncate().child(name.clone()))
                                .on_click(cx.listener(move |s, _, w, cx| {
                                    if s.active().id == owner {
                                        s.open_resource(name.clone(), false, w, cx)
                                    }
                                })),
                        )
                    })
                    .collect()
            }),
        )
        .with_sizing_behavior(ListSizingBehavior::Auto)
        .size_full();
        body.child(rows)
    }

    pub(super) fn field_list(
        &self,
        fields: Matches,
        message: String,
        p: Palette,
        cx: &Context<Self>,
    ) -> Div {
        let body = column().flex_1().px(px(6.));
        if fields.len == 0 {
            return body.child(hint(message, p));
        }
        let tab = self.tab().id;
        let schema = self.tab().schema.clone();
        let rows = uniform_list(
            ("schema", tab),
            fields.len,
            cx.processor(move |_, range: Range<usize>, _, cx| {
                range
                    .map(|i| {
                        let f = &schema["fields"][fields.index(i)];
                        let name = f["name"].as_str().unwrap_or_default().to_owned();
                        let kind = f["type"].as_str().unwrap_or_default();
                        let key = if schema["uniqueKey"] == name {
                            "主键 · "
                        } else {
                            ""
                        };
                        let entry = row().id(("field", i));
                        #[cfg(feature = "probe")]
                        let entry = studio::driver::mark(entry, &("schema-row", i).into());
                        entry
                            .tooltip(full_name(format!("{name}    {key}{kind}")))
                            .on_mouse_down(MouseButton::Left, |_, w, _| w.prevent_default())
                            .h(px(33.))
                            .w_full()
                            .gap(px(5.))
                            .px(px(8.))
                            .rounded(px(4.))
                            .cursor_pointer()
                            .hover(move |s| s.bg(p.soft).text_color(p.accent))
                            .child(div().flex_1().min_w_0().truncate().child(name.clone()))
                            .child(
                                div()
                                    .text_color(p.muted)
                                    .text_size(px(12.))
                                    .child(format!("{key}{kind}")),
                            )
                            .on_click(cx.listener(move |s, _, w, cx| {
                                if s.tab().id == tab {
                                    if s.tab().browse.is_some() {
                                        s.filter_field(&name, w, cx)
                                    } else {
                                        s.edit_json(Some(&name), w, cx)
                                    }
                                }
                            }))
                    })
                    .collect()
            }),
        )
        .with_sizing_behavior(ListSizingBehavior::Auto)
        .size_full();
        body.child(rows)
    }
}

#[cfg(test)]
mod tests {
    use super::Matches;
    #[test]
    fn unfiltered_lookup_is_lazy_and_filter_keeps_original_positions() {
        let all = Matches::matching(&[0; 10000], "  ", |_, _| panic!());
        assert_eq!((all.len, all.index(9999)), (10000, 9999));
        let data = ["foo", "北京.City", "bar", "南京.city"];
        let two = Matches::matching(&data, " CiTY ", |s, query| s.to_lowercase().contains(query));
        assert_eq!((two.len, two.index(0), two.index(1)), (2, 1, 3));
        let one = Matches::matching(&data, "南京", |s, q| s.contains(q));
        assert_eq!((one.len, one.index(0)), (1, 3));
    }
}
