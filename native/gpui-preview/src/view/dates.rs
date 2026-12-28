//! Local wall-clock editing. Only confirmation copies the temporary values
//! to the filter. Network conversion happens when the user applies the form.
use super::*;
use crate::filters::{in_zone, local_date};
use gpui_component::calendar::{Calendar, CalendarEvent, CalendarState, Date};
use jiff::{
    SignedDuration, Timestamp,
    civil::{DateTime, Weekday},
    tz::TimeZone,
};

pub(crate) struct Dates {
    owner: usize,
    anchor: Bounds<Pixels>,
    start: Entity<InputState>,
    end: Option<Entity<InputState>>,
    calendar: Entity<CalendarState>,
    low: Entity<InputState>,
    high: Option<Entity<InputState>>,
    active_end: bool,
    previous: Option<FocusHandle>,
    error: &'static str,
}
const QUICK: [&str; 5] = ["最近 15 分钟", "最近 1 小时", "今天", "昨天", "最近 7 天"];

pub(crate) fn stamp(value: DateTime) -> String {
    value.strftime("%Y-%m-%d %H:%M:%S").to_string()
}

pub(super) fn display(raw: &str) -> String {
    local_date(raw)
        .map(stamp)
        .unwrap_or_else(|_| raw.to_owned())
}

// A cell can supply an exact instant, including sub-seconds or an explicit
// offset during a repeated local hour. Only rewrite an edited endpoint.
fn calendar_value(
    original: &str,
    edited: &str,
    zone: &TimeZone,
) -> crate::filters::Check<(Timestamp, Option<DateTime>)> {
    if let Ok(instant) = in_zone(original, zone)
        && stamp(zone.to_datetime(instant)) == edited
    {
        return Ok((instant, None));
    }
    let instant = in_zone(edited, zone)?;
    Ok((instant, Some(zone.to_datetime(instant))))
}

fn preset(now: Timestamp, zone: &TimeZone, index: usize) -> (DateTime, DateTime) {
    let time = zone.to_datetime(now);
    let today = time.date();
    if index < 2 {
        let before = now - SignedDuration::from_secs(if index == 0 { 900 } else { 3600 });
        return (zone.to_datetime(before), time);
    }
    let first = match index {
        3 => today.yesterday().unwrap_or(today),
        4 => today
            .checked_sub(jiff::Span::new().days(6))
            .unwrap_or(today),
        _ => today,
    };
    let last = if index == 3 { first } else { today };
    (first.at(0, 0, 0, 0), last.at(23, 59, 59, 0))
}

fn put(input: &Entity<InputState>, value: DateTime, w: &mut Window, cx: &mut App) {
    input.update(cx, |e, cx| e.set_value(stamp(value), w, cx));
}

impl Dates {
    pub(super) fn composing(&self, cx: &App) -> bool {
        self.start.read(cx).is_composing()
            || self.end.as_ref().is_some_and(|v| v.read(cx).is_composing())
    }
    fn set_day(&mut self, date: jiff::civil::Date, w: &mut Window, cx: &mut App) {
        let target = if self.active_end {
            self.end.as_ref().unwrap_or(&self.start)
        } else {
            &self.start
        };
        let initial = local_date(&target.read(cx).value())
            .map(|d| date.to_datetime(d.time()))
            .unwrap_or_else(|_| {
                if self.active_end {
                    date.at(23, 59, 59, 0)
                } else {
                    date.at(0, 0, 0, 0)
                }
            });
        put(target, initial, w, cx);
        if !self.active_end
            && let Some(end) = &self.end
        {
            if local_date(&end.read(cx).value()).is_ok_and(|v| v < initial) {
                put(end, date.at(23, 59, 59, 0), w, cx);
            }
            end.update(cx, |e, cx| e.focus(w, cx));
            self.active_end = true;
        }
        self.error = "";
    }
}

impl Workbench {
    pub(crate) fn open_calendar(
        &mut self,
        anchor: Bounds<Pixels>,
        low: Entity<InputState>,
        high: Option<Entity<InputState>>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.composing(w, cx) {
            return;
        }
        self.choices = None;
        let (today, tonight) = preset(Timestamp::now(), &TimeZone::system(), 2);
        let initial = local_date(&low.read(cx).value()).unwrap_or(today);
        let start = input("", "年-月-日 时:分:秒", w, cx);
        put(&start, initial, w, cx);
        let end = high.as_ref().map(|e| {
            let next = input("", "年-月-日 时:分:秒", w, cx);
            put(
                &next,
                local_date(&e.read(cx).value()).unwrap_or(tonight),
                w,
                cx,
            );
            next
        });
        let calendar = cx.new(|cx| {
            let mut cal = CalendarState::new(w, cx);
            cal.set_date(Date::Single(Some(initial.date())), w, cx);
            cal
        });
        cx.subscribe_in(&calendar, w, |s, entity, event: &CalendarEvent, w, cx| {
            if let CalendarEvent::Selected(Date::Single(Some(day))) = event
                && let Some(d) = &mut s.calendar
                && d.calendar == *entity
            {
                d.set_day(*day, w, cx);
                cx.notify();
            }
        })
        .detach();
        let previous = w.focused(cx);
        start.update(cx, |e, cx| e.focus(w, cx));
        self.calendar = Some(Dates {
            owner: self.tab().id,
            anchor,
            start,
            end,
            calendar,
            low,
            high,
            active_end: false,
            previous,
            error: "",
        });
        cx.notify();
    }

    pub(super) fn cancel_dates(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(d) = self.calendar.take()
            && let Some(previous) = d.previous
        {
            previous.focus(w, cx);
        }
        cx.notify();
    }

    pub(super) fn apply_dates(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.composing(w, cx) {
            return;
        }
        let Some(d) = &mut self.calendar else {
            return;
        };
        let zone = TimeZone::system();
        let resolve = |source: &Entity<InputState>, field: &Entity<InputState>| {
            calendar_value(&source.read(cx).value(), &field.read(cx).value(), &zone)
        };
        let low = resolve(&d.low, &d.start);
        let high = d
            .high
            .as_ref()
            .zip(d.end.as_ref())
            .map(|(source, field)| resolve(source, field))
            .transpose();
        match (low, high) {
            (Err(e), _) | (_, Err(e)) => d.error = e,
            (Ok((a, _)), Ok(Some((b, _)))) if a > b => d.error = "开始时间不能晚于结束时间。",
            (Ok((_, low)), Ok(high)) => {
                if let Some(value) = low {
                    put(&d.low, value, w, cx);
                }
                if let (Some(input), Some((_, Some(value)))) = (&d.high, high) {
                    put(input, value, w, cx);
                }
                self.cancel_dates(w, cx);
                self.cell_change(cx);
                if let Some(b) = &mut self.tab_mut().browse {
                    b.error.clear();
                }
            }
        }
        cx.notify();
    }

    pub(super) fn date_view(&self, p: Palette, cx: &Context<Self>) -> Option<AnyElement> {
        let d = self.calendar.as_ref()?;
        if d.owner != self.tab().id {
            return None;
        }
        let input_box = |v: &Entity<InputState>, label: &'static str, last: bool| {
            div()
                .flex_1()
                .min_w_0()
                .child(div().mb(px(4.)).text_color(p.muted).child(label))
                .child(Input::new(v).aria_label(label))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |s, _, w, cx| {
                        if let Some(d) = &mut s.calendar {
                            d.active_end = last;
                            let e = if last {
                                d.end.as_ref().unwrap_or(&d.start)
                            } else {
                                &d.start
                            };
                            if let Ok(dt) = local_date(&e.read(cx).value()) {
                                d.calendar.update(cx, |cal, cx| {
                                    cal.set_date(Date::Single(Some(dt.date())), w, cx)
                                });
                            }
                        }
                    }),
                )
        };
        let panel = column()
            .id("dates")
            .occlude()
            .p(px(12.))
            .gap(px(10.))
            .w(px(if d.end.is_some() { 442. } else { 330. }))
            .bg(p.raised)
            .border_1()
            .border_color(p.border)
            .rounded(px(10.))
            .shadow_lg()
            .on_mouse_down_out(cx.listener(|s, _, _, cx| {
                s.calendar = None;
                cx.notify();
            }))
            .child(
                row()
                    .gap(px(8.))
                    .child(input_box(
                        &d.start,
                        if d.end.is_some() {
                            "开始"
                        } else {
                            "日期和时间"
                        },
                        false,
                    ))
                    .when_some(d.end.as_ref(), |r, v| r.child(input_box(v, "结束", true))),
            )
            .child(
                row()
                    .items_start()
                    .gap(px(9.))
                    .when(d.end.is_some(), |r| {
                        r.child(column().gap(px(4.)).pt(px(6.)).children(
                            QUICK.iter().enumerate().map(|(i, label)| {
                                row()
                                    .id(("date-range", i))
                                    .h(px(30.))
                                    .w(px(108.))
                                    .px(px(6.))
                                    .rounded(px(4.))
                                    .cursor_pointer()
                                    .hover(move |d| d.bg(p.soft).text_color(p.accent))
                                    .child(*label)
                                    .on_click(cx.listener(move |s, _, w, cx| {
                                        if let Some(d) = &mut s.calendar
                                            && let Some(end) = &d.end
                                        {
                                            let (a, b) =
                                                preset(Timestamp::now(), &TimeZone::system(), i);
                                            put(&d.start, a, w, cx);
                                            put(end, b, w, cx);
                                            d.calendar.update(cx, |cal, cx| {
                                                cal.set_date(Date::Single(Some(a.date())), w, cx)
                                            });
                                            d.active_end = false;
                                            d.error = "";
                                            cx.notify();
                                        }
                                    }))
                            }),
                        ))
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(Calendar::new(&d.calendar).first_day_of_week(Weekday::Monday)),
                    ),
            )
            .child(
                row()
                    .gap(px(7.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(12.))
                            .text_color(if d.error.is_empty() {
                                p.muted
                            } else {
                                p.danger
                            })
                            .child(if d.error.is_empty() {
                                "本地时间"
                            } else {
                                d.error
                            }),
                    )
                    .child(
                        p.button("cancel-date")
                            .child("取消")
                            .on_click(cx.listener(|s, _, w, cx| s.cancel_dates(w, cx))),
                    )
                    .child(
                        p.primary_button("accept-date")
                            .child("确定")
                            .on_click(cx.listener(|s, _, w, cx| s.apply_dates(w, cx))),
                    ),
            );
        Some(
            deferred(
                anchored()
                    .attach(d.anchor, Anchor::BottomLeft)
                    .offset(point(px(0.), px(4.)))
                    .snap_to_window_with_margin(px(5.))
                    .child(panel),
            )
            .with_priority(4)
            .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{TimeZone, calendar_value, display, local_date, preset, stamp};
    use crate::filters::{Clause, Kind, Op, Sort, build};

    #[test]
    fn filter_label_matches_calendar_without_rounding_the_exact_range() {
        let raw = "2026-12-28T03:47:34.123456789Z";
        let label = display(raw);
        assert_eq!(label, stamp(local_date(raw).unwrap()));
        assert_eq!(label.len(), 19);
        assert_eq!(display("invalid"), "invalid");
        let (instant, change) = calendar_value(raw, &label, &TimeZone::system()).unwrap();
        assert!(change.is_none());
        assert_eq!(instant.to_string(), raw);
        let clause = Clause {
            field: "created_at".into(),
            kind: Kind::Date,
            op: Op::Between,
            low: raw.into(),
            high: raw.into(),
        };
        let body = build(&[clause], false, &Sort::default(), 50).unwrap();
        let request: serde_json::Value = serde_json::from_str(&body).unwrap();
        let range = &request["query"]["range"]["created_at"];
        assert_eq!(range["gte"], raw);
        assert_eq!(range["lte"], raw);
    }

    #[test]
    fn confirming_dates_updates_only_changed_endpoints_in_local_time() {
        let zone = TimeZone::fixed(jiff::tz::offset(8));
        let raw = "2026-12-31T18:00:01.125+02:00";
        let (a, unchanged) = calendar_value(raw, "2027-01-01 00:00:01", &zone).unwrap();
        assert!(unchanged.is_none());
        assert_eq!(a.to_string(), "2026-12-31T16:00:01.125Z");
        let (b, changed) = calendar_value(raw, "2027-01-01 00:00:02", &zone).unwrap();
        assert_eq!(stamp(changed.unwrap()), "2027-01-01 00:00:02");
        assert_eq!(b.to_string(), "2026-12-31T16:00:02Z");
        assert!(calendar_value(raw, "2027-01-01 24:00:01", &zone).is_err());
    }
    #[test]
    fn quick_ranges_are_in_local_days_and_end_at_second_precision() {
        let t = "2026-12-31T16:02:03Z".parse().unwrap();
        let zone = TimeZone::fixed(jiff::tz::offset(8));
        let (a, b) = preset(t, &zone, 0);
        assert_eq!(stamp(a), "2026-12-31 23:47:03");
        assert_eq!(stamp(b), "2027-01-01 00:02:03");
        let (a, b) = preset(t, &zone, 4);
        assert_eq!(stamp(a), "2026-12-26 00:00:00");
        assert_eq!(stamp(b), "2027-01-01 23:59:59");
    }
}
