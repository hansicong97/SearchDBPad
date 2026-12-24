use super::*;

pub(super) fn validate(s: &Server, cmd: &Command) -> Result<(), Value> {
    let b = &cmd.body;
    if cmd.action == Action::Reindex {
        only(
            b,
            &[
                "source",
                "dest",
                "script",
                "conflicts",
                "max_docs",
                "requests_per_second",
            ],
        )?;
        only(
            &b["source"],
            &["index", "query", "_source", "size", "slice"],
        )?;
        only(
            &b["dest"],
            &["index", "op_type", "version_type", "pipeline", "routing"],
        )?;
        require(
            b["source"].get("index").is_none_or(|v| v == &cmd.target)
                && b["source"].get("query").is_none_or(Value::is_object),
        )?;
        let dest = b["dest"]["index"].as_str().ok_or_else(invalid)?;
        s.resource(dest)?;
        require(dest != cmd.target)?;
        require(
            b.get("conflicts")
                .is_none_or(|v| v == "abort" || v == "proceed"),
        )?;
    } else {
        if cmd.action == Action::UpdateByQuery {
            only(b, &["query", "script", "max_docs", "requests_per_second"])?
        } else {
            only(b, &["query", "max_docs", "requests_per_second"])?
        }
        object(&b["query"])?;
    }
    if let Some(rate) = b.get("requests_per_second") {
        require(
            rate.as_f64()
                .is_some_and(|n| (0.01..=1_000_000.).contains(&n)),
        )?;
    }
    if let Some(script) = b.get("script") {
        require(script["source"].is_string() || script["id"].is_string())?;
    }
    require(
        b.get("max_docs")
            .is_none_or(|v| v.as_u64().is_some_and(|n| n > 0 && n <= i32::MAX as u64)),
    )
}
const COUNTS: &[&str] = &[
    "total",
    "updated",
    "created",
    "deleted",
    "batches",
    "version_conflicts",
    "noops",
    "throttled_millis",
    "requests_per_second",
    "took",
    "timed_out",
];

pub(super) fn summary(raw: &Value) -> Value {
    let mut result = inspect::select(
        raw,
        &[
            "node",
            "id",
            "type",
            "action",
            "running_time_in_nanos",
            "start_time_in_millis",
            "cancellable",
            "cancelled",
        ],
    );
    result["status"] = inspect::select(&raw["status"], COUNTS);
    result
}

pub(super) fn status(raw: &Value) -> Value {
    let r = &raw["response"];
    // Older versions expose a string reason under response.canceled.
    // Export only the flag, never error text, task headers or a cancellation reason.
    let cancelled = raw["task"]["cancelled"] == true
        || raw["task"]["status"]["canceled"].is_string()
        || r["canceled"].is_string()
        || r["cancelled"].is_string()
        || raw["error"]["type"] == "task_cancelled_exception";
    json!({"completed":raw["completed"],"failed":raw.get("error").is_some(),"cancelled":cancelled,"task":summary(&raw["task"]),
           "counts":inspect::select(r,COUNTS),"failureCount":r["failures"].as_array().map_or(0,Vec::len)})
}
impl Server {
    pub(super) async fn task(&self, cmd: Command, permit: Permit<'_>) -> Reply {
        if cmd.action == Action::CancelTask {
            let q = self.changed(Method::POST, &format!("/_tasks/{}/_cancel", cmd.name));
            let res = self.write(permit, q).await?;
            let failed = res["task_failures"]
                .as_array()
                .is_some_and(|v| !v.is_empty())
                || res["node_failures"]
                    .as_array()
                    .is_some_and(|v| !v.is_empty());
            if failed {
                return Err(super::failed());
            }
            return Ok(json!({"task":cmd.name,"cancelRequested":true,"completed":null}));
        }
        let mut b = cmd.body;
        let (mut path, limit) = match cmd.action {
            Action::Reindex => {
                b["source"]["index"] = cmd.target.into();
                ("/_reindex".to_owned(), true)
            }
            Action::UpdateByQuery => (format!("/{}/_update_by_query", cmd.target), false),
            Action::DeleteByQuery => (format!("/{}/_delete_by_query", cmd.target), false),
            _ => return Err(unsupported()),
        };
        path.push_str("?wait_for_completion=false&refresh=false");
        if let Some(rate) = b.as_object_mut().unwrap().remove("requests_per_second") {
            path.push_str(&format!("&requests_per_second={rate}"));
        }
        if let Some(n) = b.as_object_mut().unwrap().remove("max_docs") {
            let key = if self.es6() { "size" } else { "max_docs" };
            if limit {
                b[key] = n
            } else {
                path.push_str(&format!("&{key}={n}"))
            }
        }
        let res = self
            .write(
                permit,
                self.changed(Method::POST, &path).body(b.to_string()),
            )
            .await?;
        let task = res["task"].as_str().ok_or_else(malformed)?;
        validate_task(task).map_err(|_| malformed())?;
        Ok(json!({"task":task,"completed":false}))
    }
}
