//! Workbench edits use Kit's atomic replacement APIs. Setting the value
//! directly would discard the tab's undo history and suppress Change.
use super::model::{MAX_BODY, field_token, validate_body};
use gpui::{Context, Window};
use gpui_component::input::EditorState;
use std::ops::Range;

pub(super) fn format_json(
    editor: &mut EditorState,
    w: &mut Window,
    cx: &mut Context<EditorState>,
) -> Result<bool, String> {
    if !editor.is_editable() || editor.is_composing() {
        return Ok(false);
    }
    let source = editor.value();
    let mut selections = editor.selections();
    let formatted = pretty(&source, &mut selections)?;
    let changed = source.as_ref() != formatted;
    if changed {
        editor.replace_all(formatted, w, cx);
        editor.set_selections(selections, cx);
    }
    editor.focus(w, cx);
    Ok(changed)
}

// After strict N2 validation, rewrite only whitespace outside strings.
// Round-tripping through Value would reorder keys and change number tokens.
fn pretty(source: &str, selections: &mut [(Range<usize>, bool)]) -> Result<String, String> {
    validate_body(source)?;
    indent(source, selections, MAX_BODY).ok_or_else(|| "格式化后超过 256 KiB，已保留原文".into())
}

// Only called with the already validated successful JSON body. Keep the
// original spelling of numeric and string values, including opaque Solr IDs.
// Excessive whitespace expansion falls back to the untouched server body.
pub(super) fn response_text(source: &str) -> String {
    indent(source, &mut [], 16 * 1024 * 1024).unwrap_or_else(|| source.to_owned())
}

fn indent(source: &str, selections: &mut [(Range<usize>, bool)], limit: usize) -> Option<String> {
    // Kit selections are UTF-8 byte offsets. Walk their endpoints in source
    // order, keeping the active selection first and preserving direction.
    let mut anchors = selections
        .iter_mut()
        .flat_map(|(r, _)| [(&mut r.start, true), (&mut r.end, false)])
        .collect::<Vec<_>>();
    anchors.sort_unstable_by_key(|(offset, _)| **offset);
    let mut anchors = anchors.into_iter().peekable();

    let mut result = String::with_capacity(source.len());
    let mut depth: usize = 0;
    let mut previous = '\0';
    let mut quoted = false;
    let mut escaped = false;
    for (i, ch) in source.char_indices() {
        let before = result.len();
        if !quoted {
            if ch.is_ascii_whitespace() {
                continue;
            }
            let opened = matches!(previous, '{' | '[');
            let newline = if matches!(ch, '}' | ']') {
                depth = depth.checked_sub(1)?;
                !opened
            } else {
                opened || previous == ','
            };
            if newline {
                result.push('\n');
                result.extend(std::iter::repeat_n(' ', depth * 2));
            } else if previous == ':' {
                result.push(' ');
            }
            if matches!(ch, '{' | '[') {
                depth += 1;
            }
            previous = ch;
        }
        // Exclude newly inserted indentation from either edge of a selection.
        while let Some((offset, start)) = anchors.next_if(|(offset, _)| **offset <= i) {
            *offset = if start { result.len() } else { before };
        }
        result.push(ch);
        if result.len() > limit {
            return None;
        }
        if ch == '"' && !escaped {
            quoted = !quoted;
        }
        escaped = ch == '\\' && !escaped;
    }
    for (offset, _) in anchors {
        *offset = result.len();
    }
    for (range, _) in selections {
        // Collapsed carets and whitespace-only ranges follow the next token.
        range.end = range.end.max(range.start);
    }
    Some(result)
}

pub(super) fn insert_field(
    editor: &mut EditorState,
    name: &str,
    w: &mut Window,
    cx: &mut Context<EditorState>,
) -> Result<bool, String> {
    if !editor.is_editable() || editor.is_composing() {
        return Ok(false);
    }
    // Kit replaces every cursor with the same token. Different cursors may
    // need different quoting, so never apply the active cursor's rule to all.
    if editor.selections().len() > 1 {
        return Err("插入字段前请保留一个光标或选区".into());
    }
    let text = editor.value();
    let token = replacement(&text, editor.selected_range(), name)?;
    let changed = token.is_some();
    if let Some(token) = token {
        editor.replace(token, w, cx);
    }
    editor.focus(w, cx);
    Ok(changed)
}

fn replacement(text: &str, range: Range<usize>, name: &str) -> Result<Option<String>, String> {
    let selected = text.get(range.clone()).ok_or("请重新选择插入位置")?;
    let token = field_token(&text[..range.start], name);
    if text.len() - selected.len() + token.len() > MAX_BODY {
        return Err("插入字段后超过 256 KiB，已保留原文".into());
    }
    Ok((selected != token).then_some(token))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_literal_spelling_and_formats_empty_containers() {
        let source = r#"  {"z":[ { },[ ],1.00e+2,-0.0],"a":"中文\"} ,:[ \\ \u5317"}  "#;
        let formatted = pretty(source, &mut []).unwrap();
        assert_eq!(
            formatted,
            r#"{
  "z": [
    {},
    [],
    1.00e+2,
    -0.0
  ],
  "a": "中文\"} ,:[ \\ \u5317"
}"#
        );
        assert_eq!(pretty(&formatted, &mut []).unwrap(), formatted);
    }

    #[test]
    fn retains_unicode_selections_and_carets_in_byte_units() {
        let source = "{\r\n\"地区\":\"北😀京\",\"q\":[42] }";
        let emoji = source.find('😀').unwrap();
        let number = source.find("42").unwrap();
        let mut selections = [
            (number..number + 2, true),
            (1..1, false),
            (emoji..emoji + '😀'.len_utf8(), false),
            (source.len()..source.len(), false),
        ];
        let formatted = pretty(source, &mut selections).unwrap();
        assert_eq!(&formatted[selections[0].0.clone()], "42");
        assert!(selections[0].1);
        assert_eq!(selections[1].0, 4..4);
        assert_eq!(&formatted[selections[2].0.clone()], "😀");
        assert_eq!(selections[3].0, formatted.len()..formatted.len());
    }

    #[test]
    fn rejects_invalid_or_expanded_queries() {
        for text in [
            "[]",
            "{",
            r#"{"a":1,"\u0061":2}"#,
            r#"{"n":9007199254740993}"#,
            r#"{"n":0.1234567890123456789}"#,
        ] {
            assert!(pretty(text, &mut []).is_err());
        }
        let compact = format!(r#"{{"q":"{}"}}"#, "a".repeat(MAX_BODY - 8));
        assert_eq!(compact.len(), MAX_BODY);
        assert!(validate_body(&compact).is_ok());
        assert!(pretty(&compact, &mut []).is_err());
    }

    #[test]
    fn field_tokens_respect_unicode_selection_and_quoting() {
        let text = r#"{"地区😀":"旧"}"#;
        let start = text.find('旧').unwrap();
        let end = start + '旧'.len_utf8();
        let name = "😀.北\"京";
        assert_eq!(
            replacement(text, start..end, name).unwrap().unwrap(),
            r#"😀.北\"京"#
        );
        assert_eq!(
            replacement(text, start - 1..end + 1, name)
                .unwrap()
                .unwrap(),
            r#""😀.北\"京""#
        );
        assert!(replacement(text, start..end, "旧").unwrap().is_none());
        assert!(replacement(text, start + 1..end, name).is_err());
    }
}
