use searchdbpad_transport::parse_input;
use serde_json::{Value, json};

pub const DSL: &str = "{\n  \"query\": {\n    \"match_all\": {}\n  },\n  \"size\": 20\n}";
pub const SOLR: &str = "{\n  \"q\": \"*:*\",\n  \"fq\": [],\n  \"rows\": 20\n}";
pub const ENGINES: [&str; 3] = ["elasticsearch", "opensearch", "solr"];
pub const TITLES: [&str; 3] = ["Elasticsearch", "OpenSearch", "Solr"];
pub fn field_token(prefix: &str, name: &str) -> String {
    let mut inside = false;
    let mut escaped = false;
    for c in prefix.chars() {
        if !escaped && c == '"' {
            inside = !inside;
        }
        escaped = c == '\\' && !escaped;
    }
    let encoded = Value::String(name.to_string()).to_string();
    if inside {
        encoded[1..encoded.len() - 1].to_owned()
    } else {
        encoded
    }
}

pub const MAX_BODY: usize = 256 * 1024;

// Only a fresh catalog browse can schedule a query. Neither a DSL editor
// nor a filter draft can supply the contents of this one-shot request.
pub(super) struct FirstPage {
    connection: String,
    target: String,
    engine: usize,
    pub(super) body: String,
}

impl FirstPage {
    pub(super) fn new(
        connection: String,
        target: &str,
        engine: usize,
        page: u64,
    ) -> Result<Self, &'static str> {
        Ok(Self {
            connection,
            target: target.to_owned(),
            engine,
            body: crate::filters::build(&[], engine == 2, &Default::default(), page)?,
        })
    }

    pub(super) fn matches(
        &self,
        connection: &Value,
        target: &str,
        engine: usize,
        editor: &str,
    ) -> bool {
        !self.connection.is_empty()
            && connection["connectionId"] == self.connection
            && self.target == target
            && self.engine == engine
            && self.body == editor
    }

    pub(super) fn take_next<'a>(
        running: Option<usize>,
        mut tabs: impl Iterator<Item = (usize, &'a mut Option<Self>)>,
    ) -> Option<(usize, Self)> {
        if running.is_some() {
            return None;
        }
        tabs.find_map(|(index, slot)| slot.take().map(|first| (index, first)))
    }
}

pub(super) fn matches_response(
    payload: &Value,
    connection: &Value,
    target: &str,
    sequence: u64,
) -> bool {
    payload["requestSeq"] == sequence
        && payload["connectionId"] == connection["connectionId"]
        && payload["resourceName"] == target
}

fn parsed_body(text: &str) -> Result<Value, String> {
    if text.len() > MAX_BODY {
        return Err("查询超过 256 KiB".into());
    }
    parse_input(text)
        .ok()
        .filter(Value::is_object)
        .ok_or_else(|| "查询需为完整 JSON 对象，请检查语法、重复键或数字精度".into())
}
pub fn validate_body(text: &str) -> Result<(), String> {
    parsed_body(text).map(|_| ())
}

pub fn request(
    id: &str,
    target: &str,
    seq: u64,
    solr: bool,
    text: &str,
) -> Result<(String, String), String> {
    // Validate before embedding, leaving the original tokens intact for N2.
    let parsed = parsed_body(text)?;
    if searchdbpad_transport::desktop::unresolved(&parsed) {
        return Err("查询含未填写参数，请先在「查询模板」中生成请求".into());
    }
    searchdbpad_transport::desktop::validate_query(&parsed, solr)
        .map_err(|error| public_error(&error))?;
    let mut key = json!({"connectionId":id, "resourceName":target, "requestSeq":seq});
    let cancel = json!({"version":1,"kind":"cancel","payload":key}).to_string();
    key["queryLanguage"] = if solr { "solr" } else { "elasticsearch-dsl" }.into();
    let mut head = key.to_string();
    head.pop();
    Ok((
        format!(r#"{{"version":1,"kind":"query","payload":{head},"query":{text}}}}}"#),
        cancel,
    ))
}

pub fn public_error(reply: &Value) -> String {
    let code = reply["payload"]["code"].as_str().unwrap_or("unknown");
    let message = match code {
        "forbidden" | "permission_denied" => "无权访问，请检查资源权限",
        "unauthorized" | "authentication_failed" | "auth_failed" => {
            "认证或权限不足，请核对账号、密码和访问授权"
        }
        "invalid_request" => "参数不符合当前操作要求，请核对目标、字段和 JSON",
        "network_error" => "无法连接，请检查地址、服务状态和 HTTPS 证书",
        _ => reply["payload"]["message"]
            .as_str()
            .unwrap_or("请求失败，请重试"),
    };
    format!("{message} · {code}")
}

/// Query failures may be shown next to business data. Only pass through
/// known codes, never text from a server, URL or authentication header.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct QueryFailure {
    pub code: &'static str,
    pub message: &'static str,
    pub invalidated: bool,
}

pub(crate) fn query_failure(reply: &Value) -> QueryFailure {
    let code = reply["payload"]["code"].as_str().unwrap_or_default();
    let (code, message) = match code {
        "auth_failed"
        | "permission_denied"
        | "forbidden"
        | "authentication_failed"
        | "unauthorized" => (
            "auth_failed",
            "无法继续读取，请核对账号和访问权限，或联系管理员。",
        ),
        "resource_not_found" => (
            "resource_not_found",
            "找不到该数据集，请刷新目录后重新打开。",
        ),
        "connection_not_found" => ("connection_not_found", "连接已失效，请重新连接。"),
        "timeout" => ("timeout", "查询超时。请稍后重试，或缩小查询范围。"),
        "network_error" => ("network_error", "暂时无法连接，请核对地址、网络和证书。"),
        "http_error" => ("http_error", "本次查询未成功，无法确认结果是否完整。"),
        "operation_failed" => ("operation_failed", "本次查询未成功，无法确认结果是否完整。"),
        "unsupported_capability" => ("unsupported_capability", "当前服务不支持此查询。"),
        "invalid_request" => ("invalid_request", "请检查字段和条件。"),
        "parse_error" => ("parse_error", "无法读取请求或响应，请检查查询格式。"),
        "payload_too_large" => ("payload_too_large", "请求或结果过大，请缩小范围。"),
        "rate_limited" => ("rate_limited", "查询过于频繁，请稍后重试。"),
        "conflict" => ("conflict", "当前操作有冲突，请核对任务状态。"),
        "cancelled" => ("cancelled", "已停止等待。服务器可能仍在处理这次查询。"),
        _ => ("unknown", "查询未完成，请检查连接后重试。"),
    };
    QueryFailure {
        code,
        message,
        invalidated: matches!(
            code,
            "auth_failed" | "resource_not_found" | "connection_not_found"
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn query_failures_do_not_echo_server_or_unknown_code() {
        for code in [
            "auth_failed",
            "resource_not_found",
            "connection_not_found",
            "http_error",
            "timeout",
            "private data",
        ] {
            let failure = query_failure(&json!({"payload":{"code":code,"message":"private data"}}));
            assert!(!format!("{failure:?}").contains("private"));
            assert_eq!(
                failure.invalidated,
                matches!(
                    code,
                    "auth_failed" | "resource_not_found" | "connection_not_found"
                )
            );
            if code == "http_error" {
                assert!(!failure.message.contains("分片"));
            }
        }
    }

    #[test]
    fn quoted_and_unquoted_fields() {
        assert_eq!(field_token("{", "字段"), "\"字段\"");
        assert_eq!(field_token(r#"{"a":"x\""#, "a\"b"), "a\\\"b");
        assert_eq!(field_token(r#"{"a":"x\\","#, "b"), "\"b\"");
    }
    #[test]
    fn requests_bound_to_one_target() {
        let (body, cancel) = request("con1", "orders", 7, false, DSL).unwrap();
        let parsed = parse_input(&body).unwrap();
        let key = parse_input(&cancel).unwrap();
        assert_eq!(parsed["payload"]["query"]["size"], 20);
        for k in ["connectionId", "resourceName", "requestSeq"] {
            assert_eq!(parsed["payload"][k], key["payload"][k]);
        }
        assert_eq!(key["kind"], "cancel");
        let solr = request("con2", "core", 8, true, SOLR).unwrap().0;
        assert_eq!(
            parse_input(&solr).unwrap()["payload"]["queryLanguage"],
            "solr"
        );
    }
    #[test]
    fn rejects_invalid_or_lossy_body() {
        for s in [
            "[]",
            "null",
            "{}",
            r#"{"q":1,"q":2}"#,
            r#"{"size":9007199254740993}"#,
            "{} }",
        ] {
            assert_eq!(request("c", "a", 1, false, s).is_ok(), s == "{}");
        }
    }
}
