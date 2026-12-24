//! Probe-only simulation at the same editor input boundary that receives
//! GPUI's Windows IME messages. No OS input method or candidate UI is driven.
use super::Workbench;
use gpui::{App, Context, EntityInputHandler, Window};
use serde_json::{Value, json};

impl Workbench {
    // The manual test persists only a comparison with the fixed fixture.
    pub(super) fn input_snapshot(&self, state: &str, cx: &App) -> Value {
        let head = "{\n  \"query\": {\n    \"term\": { \"user.profile.delivery.region\": \"";
        let tail = "\" }\n  },\n  \"sort\": [{ \"created_at\": \"desc\" }]\n}";
        let editor = self.tab().editor.read(cx);
        let body = editor.value();
        let input = match body.strip_prefix(head).and_then(|s| s.strip_suffix(tail)) {
            Some("") => "empty",
            Some("北京") => "expected",
            _ => "other",
        };
        let result = self.tab().grid.payload();
        let ids = [
            "ORD-20716",
            "ORD-20713",
            "ORD-20710",
            "ORD-20707",
            "ORD-20704",
        ];
        let matched = state == "success"
            && result["total"] == 5
            && result["totalRelation"] == "eq"
            && result["hits"].as_array().is_some_and(|items| {
                items.len() == ids.len() && items.iter().zip(ids).all(|(item, id)| item["id"] == id)
            });
        json!({"event":"ui","target":(self.tab().target=="orders").then_some("orders"),
               "state":state,"composing":editor.is_composing(),"sequence":self.active().sequence,
               "input":input,"matches":matched})
    }
    pub(super) fn compose(
        &self,
        op: &str,
        text: &str,
        at_utf16: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.tab().editor.update(cx, |editor, cx| {
            if op == "preedit" {
                if !editor.is_composing() {
                    editor.set_selected_text_range(at_utf16..at_utf16, window, cx);
                }
                // Subsequent updates replace the active mark, not the caret.
                let end = text.encode_utf16().count();
                editor.replace_and_mark_text_in_range(None, text, Some(end..end), window, cx);
            } else if editor.is_composing() {
                // Windows also sends an empty replacement to cancel preedit.
                editor.replace_text_in_range(None, text, window, cx);
            }
        });
    }
}
