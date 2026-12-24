//! Bounded batches only. Neither the file nor the caller can supply a route,
//! index or action for an individual row. Reject partial scroll/clear replies.
use super::*;
use crate::query::{desktop_filter, solr_params};
use std::time::Duration;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum ImportMode {
    #[default]
    Append,
    Replace,
}

pub struct Document {
    pub id: Option<String>,
    pub source: Value,
}
pub struct BatchResult {
    pub success: usize,
    /// Zero-based positions in this batch, never server error text.
    pub failed: Vec<usize>,
}

pub struct Import {
    session: Arc<Session>,
    server: Arc<Server>,
    grant: Weak<()>,
    target: String,
    key: String,
    replace: bool,
    commit: Commit,
    sent: bool,
    cleared: bool,
}
pub struct Download {
    session: Arc<Session>,
    server: Arc<Server>,
    target: String,
    query: Value,
    cursor: Option<String>,
    key: String,
    remaining: usize,
    total: Option<u64>,
    received: usize,
}

impl Session {
    pub async fn begin_import(
        self: &Arc<Self>,
        id: &str,
        target: &str,
        mode: ImportMode,
        commit: Commit,
        confirmation: &str,
    ) -> Result<Import, Value> {
        let server = self.desk(id)?;
        server.resource(target)?;
        require(target == confirmation && (server.solr() || commit == Commit::Server))?;
        let grant = server.access.acquire()?;
        let key = if server.solr() {
            server.unique_key(target).await?
        } else {
            server.document_type(target).await?
        };
        self.current(&server, Value::Null)?;
        Ok(Import {
            session: self.clone(),
            server,
            grant,
            target: target.into(),
            key,
            replace: mode == ImportMode::Replace,
            commit,
            sent: false,
            cleared: false,
        })
    }
    pub async fn download(
        self: &Arc<Self>,
        id: &str,
        target: &str,
        mut query: Value,
        limit: usize,
    ) -> Result<Download, Value> {
        let server = self.desk(id)?;
        server.read_target(target)?;
        require((1..=10000).contains(&limit))?;
        object(&query)?;
        let key = if server.solr() {
            solr_params(&query).map_err(|_| invalid())?;
            let key = server.unique_key(target).await?;
            let mut sort = query["sort"].as_str().unwrap_or("").trim().to_owned();
            if !sort
                .split(',')
                .any(|clause| clause.split_whitespace().next() == Some(&key))
            {
                if !sort.is_empty() {
                    sort.push(',');
                }
                sort.push_str(&format!("{key} asc"));
            }
            query["sort"] = sort.into();
            query["start"] = 0.into();
            if let Some(fl) = query["fl"].as_str() {
                if !fl.split([',', ' ']).any(|f| f == "*" || f == key) {
                    query["fl"] = format!("{fl},{key}").into();
                }
            }
            key
        } else {
            desktop_filter(&query).map_err(|_| invalid())?;
            require(
                query.get("search_after").is_none()
                    && query.get("collapse").is_none()
                    && query.get("terminate_after").is_none()
                    && query["_source"] != false,
            )?;
            for key in [
                "from",
                "size",
                "track_total_hits",
                "aggs",
                "aggregations",
                "highlight",
                "suggest",
                "profile",
                "explain",
            ] {
                query.as_object_mut().unwrap().remove(key);
            }
            if query.get("sort").is_none() {
                query["sort"] = json!(["_doc"]);
            }
            if !server.es6() {
                query["track_total_hits"] = true.into();
            }
            String::new()
        };
        self.current(&server, Value::Null)?;
        Ok(Download {
            session: self.clone(),
            server,
            query,
            target: target.into(),
            cursor: None,
            key,
            remaining: limit,
            total: None,
            received: 0,
        })
    }
}

impl Import {
    pub fn check(&self, doc: &Document) -> Result<(), Value> {
        object(&doc.source)?;
        if let Some(id) = &doc.id {
            document::check_id(id, false)?;
        }
        if self.server.solr() {
            document::solr_document(
                &self.key,
                doc.id.as_deref().unwrap_or(""),
                doc.source.clone(),
            )?;
        }
        Ok(())
    }
    pub fn cleared(&self) -> bool {
        self.cleared
    }
    async fn clear(&mut self) -> Result<(), Value> {
        let s = &self.server;
        let permit = Permit(&self.grant);
        if s.solr() {
            s.write(
                permit,
                s.update(&self.target, Commit::Server)
                    .body(json!({"delete":{"query":"*:*"}}).to_string()),
            )
            .await?;
        } else {
            let path = format!(
                "/{}/_delete_by_query?refresh=true&conflicts=abort",
                self.target
            );
            let req = s
                .changed(Method::POST, &path)
                .timeout(Duration::from_secs(300))
                .body(json!({"query":{"match_all":{}}}).to_string());
            let r = s.write(permit, req).await?;
            if !r["total"].is_u64()
                || r["total"] != r["deleted"]
                || r["timed_out"] != false
                || r["version_conflicts"] != 0
                || !r["failures"].as_array().is_some_and(Vec::is_empty)
            {
                return Err(failed());
            }
        }
        self.cleared = true;
        Ok(())
    }
    pub async fn send(&mut self, documents: Vec<Document>) -> Result<BatchResult, Value> {
        self.session.current(&self.server, Value::Null)?;
        let n = documents.len();
        require((1..=500).contains(&n))?;
        let mut bytes = 0;
        for doc in &documents {
            self.check(doc)?;
            bytes += doc.source.to_string().len();
            if bytes > 4 * 1024 * 1024 {
                return Err(error(Code::PayloadTooLarge, Op::Job));
            }
        }
        if self.replace && !self.cleared {
            self.clear().await?;
        }
        let s = &self.server;
        let permit = Permit(&self.grant);
        let mut failures = vec![];
        if s.solr() {
            let mut batch = vec![];
            for doc in documents {
                batch.push(
                    document::solr_document(
                        &self.key,
                        doc.id.as_deref().unwrap_or(""),
                        doc.source,
                    )?
                    .1,
                );
            }
            s.write(
                permit,
                s.update(&self.target, Commit::Server)
                    .body(Value::Array(batch).to_string()),
            )
            .await?;
        } else {
            let mut lines = String::with_capacity(bytes + 128 * n);
            for doc in documents {
                let mut action = json!({"_index":self.target});
                if let Some(id) = doc.id {
                    action["_id"] = id.into();
                }
                if s.es6() {
                    action["_type"] = self.key.clone().into();
                }
                lines.push_str(&json!({"index":action}).to_string());
                lines.push('\n');
                lines.push_str(&doc.source.to_string());
                lines.push('\n');
            }
            let q = s
                .client
                .post(s.route("/_bulk"))
                .header("content-type", "application/x-ndjson")
                .body(lines);
            let response = s.write(permit, q).await?;
            let items = response["items"].as_array().ok_or_else(malformed)?;
            if items.len() != n {
                return Err(malformed());
            }
            for (i, item) in items.iter().enumerate() {
                let op = &item["index"];
                if !op["status"]
                    .as_u64()
                    .is_some_and(|n| (200..300).contains(&n))
                    || op.get("error").is_some()
                {
                    failures.push(i);
                }
            }
        }
        self.sent = true;
        Ok(BatchResult {
            success: n - failures.len(),
            failed: failures,
        })
    }
    pub async fn finish(self) -> Result<(), Value> {
        if !self.sent {
            return Err(invalid());
        }
        self.session.current(&self.server, Value::Null)?;
        let s = &self.server;
        let permit = Permit(&self.grant);
        if s.solr() {
            if self.commit != Commit::Server {
                s.write(
                    permit,
                    s.update(&self.target, Commit::Server).body(
                        json!({"commit":{"softCommit":self.commit==Commit::Soft}}).to_string(),
                    ),
                )
                .await?;
            }
        } else {
            s.write(
                permit,
                s.changed(Method::POST, &format!("/{}/_refresh", self.target)),
            )
            .await?;
        }
        Ok(())
    }
}

impl Download {
    pub fn total(&self) -> Option<u64> {
        self.total
    }
    pub async fn page(&mut self) -> Result<Vec<Document>, Value> {
        self.session.current(&self.server, Value::Null)?;
        if self.remaining == 0 {
            return Ok(vec![]);
        }
        let s = &self.server;
        let mut rows = vec![];
        let size = self.remaining.min(128);
        if s.solr() {
            self.query["rows"] = size.into();
            let mut params = solr_params(&self.query).map_err(|_| invalid())?;
            let cursor = self.cursor.as_deref().unwrap_or("*");
            params.push(("cursorMark".into(), cursor.into()));
            let mut r = s
                .send(
                    s.get(&format!("/{}/select", self.target)).query(&params),
                    Op::Job,
                )
                .await?;
            if r["responseHeader"]["partialResults"] == true
                || r["response"]["numFoundExact"] == false
            {
                return Err(failed());
            }
            let next = r["nextCursorMark"]
                .as_str()
                .ok_or_else(malformed)?
                .to_owned();
            self.total = Some(r["response"]["numFound"].as_u64().ok_or_else(malformed)?);
            for doc in r["response"]["docs"].as_array_mut().ok_or_else(malformed)? {
                let (id, source) = document::solr_document(&self.key, "", doc.take())?;
                rows.push(Document {
                    id: Some(id),
                    source,
                });
            }
            if !rows.is_empty() && next == cursor {
                return Err(failed());
            }
            self.cursor = Some(next);
        } else {
            let req = if let Some(cursor) = &self.cursor {
                s.changed(Method::POST, "/_search/scroll")
                    .body(json!({"scroll":"1m","scroll_id":cursor}).to_string())
            } else {
                self.query["size"] = size.into();
                s.search(&self.target, &self.query)
                    .query(&[("scroll", "1m")])
            };
            let mut r = s.send(req, Op::Job).await?;
            if let Some(cursor) = r["_scroll_id"].as_str() {
                self.cursor = Some(cursor.into());
            }
            if r["timed_out"] == true
                || r["terminated_early"] == true
                || r["_shards"]["failed"].as_u64().is_some_and(|v| v > 0)
            {
                return Err(failed());
            }
            let total = &r["hits"]["total"];
            if self.total.is_none() {
                self.total = Some(
                    total
                        .as_u64()
                        .or_else(|| total["value"].as_u64())
                        .ok_or_else(malformed)?,
                );
            }
            for h in r["hits"]["hits"]
                .as_array_mut()
                .ok_or_else(malformed)?
                .iter_mut()
                .take(self.remaining)
            {
                if !h["_source"].is_object() {
                    return Err(malformed());
                }
                rows.push(Document {
                    id: Some(h["_id"].as_str().ok_or_else(malformed)?.into()),
                    source: h["_source"].take(),
                });
            }
        }
        self.session.current(s, Value::Null)?;
        if rows.len() > self.remaining {
            return Err(malformed());
        }
        self.received += rows.len();
        self.remaining -= rows.len();
        if self.total == Some(self.received as u64) {
            self.remaining = 0;
        }
        if self.remaining > 0 && (rows.is_empty() || self.cursor.is_none()) {
            return Err(failed());
        }
        Ok(rows)
    }
    pub async fn close(mut self) -> Result<(), Value> {
        if !self.server.solr() {
            if let Some(cursor) = self.cursor.take() {
                let req = self
                    .server
                    .changed(Method::DELETE, "/_search/scroll")
                    .timeout(Duration::from_secs(5))
                    .body(json!({"scroll_id":[cursor]}).to_string());
                let r = self.server.send(req, Op::Job).await?;
                if r["succeeded"] != true {
                    return Err(failed());
                }
            }
        }
        Ok(())
    }
}
