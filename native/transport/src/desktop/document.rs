use super::revision::Stamp;
use super::*;
use reqwest::Url;

pub(super) fn check_id(id: &str, allow_empty: bool) -> Result<(), Value> {
    require(
        (allow_empty || !id.is_empty())
            && id.len() <= 512
            && !matches!(id, "." | "..")
            && !id.chars().any(char::is_control),
    )
}
pub(super) fn solr_document(
    key: &str,
    id: &str,
    mut source: Value,
) -> Result<(String, Value), Value> {
    object(&source)?;
    source.as_object_mut().unwrap().remove("_version_");
    if !id.is_empty() && source.get(key).is_none() {
        source[key] = id.into();
    }
    let value = match &source[key] {
        Value::String(s) => s.to_owned(),
        Value::Number(n) => n.to_string(),
        _ => return Err(invalid()),
    };
    check_id(&value, false)?;
    require(id.is_empty() || id == value)?;
    Ok((value, source))
}

impl Server {
    pub(super) async fn document_type(&self, target: &str) -> Result<String, Value> {
        if !self.es6() {
            return Ok("_doc".into());
        }
        let r = self
            .send(self.get(&format!("/{target}/_mapping")), Op::Job)
            .await?;
        let by_index = r.as_object().ok_or_else(malformed)?;
        if by_index.len() != 1 {
            return Err(unsupported());
        }
        let types = by_index.values().next().unwrap()["mappings"]
            .as_object()
            .ok_or_else(malformed)?;
        if types.len() > 1 {
            return Err(unsupported());
        }
        let name = types.keys().next().map_or("_doc", |s| s.as_str());
        if name != "_doc" {
            self.resource(name)?;
        }
        Ok(name.into())
    }
    pub(super) async fn unique_key(&self, target: &str) -> Result<String, Value> {
        let response = self.schema(target).await?;
        let key = response["payload"]["uniqueKey"]
            .as_str()
            .ok_or_else(unsupported)?;
        require(
            !key.is_empty()
                && key.len() <= 256
                && key
                    .chars()
                    .all(|c| c.is_alphanumeric() || "-_.".contains(c)),
        )?;
        Ok(key.into())
    }
    pub(super) fn update(&self, target: &str, commit: Commit) -> RequestBuilder {
        let req = self.changed(Method::POST, &format!("/{target}/update?wt=json"));
        match commit {
            Commit::Hard => req.query(&[("commit", true)]),
            Commit::Soft => req.query(&[("softCommit", true)]),
            Commit::Server => req,
        }
    }
    pub(super) fn document_url(&self, target: &str, kind: &str, id: &str) -> Result<Url, Value> {
        let mut url =
            Url::parse(&self.route(&format!("/{target}/{kind}"))).map_err(|_| invalid())?;
        if !id.is_empty() {
            url.path_segments_mut().map_err(|_| invalid())?.push(id);
        }
        Ok(url)
    }
    pub(super) async fn write_doc(&self, cmd: Command, permit: Permit<'_>) -> Reply {
        use Action::*;
        if self.solr() {
            let (key, version) = if let Some(r) = &cmd.revision {
                let Stamp::Solr(version) = r.stamp else {
                    return Err(invalid());
                };
                (r.key.clone(), version)
            } else {
                (self.unique_key(&cmd.target).await?, -1)
            };
            let (id, change) = if cmd.action == DeleteDocument {
                (
                    cmd.name.clone(),
                    json!({"delete":{"id":cmd.name,"_version_":version}}),
                )
            } else {
                let (id, mut source) = solr_document(&key, &cmd.name, cmd.body)?;
                source["_version_"] = version.into();
                (id, json!({"add":{"doc":source,"overwrite":true}}))
            };
            let req = self
                .update(&cmd.target, cmd.commit)
                .body(change.to_string());
            self.write(permit, req).await?;
            return Ok(
                json!({"id":id,"uniqueKey":key,"accepted":true,"commit":cmd.commit.label()}),
            );
        }
        let kind = if let Some(r) = &cmd.revision {
            r.key.clone()
        } else {
            self.document_type(&cmd.target).await?
        };
        let url = self.document_url(&cmd.target, &kind, &cmd.name)?;
        let method = match cmd.action {
            DeleteDocument => Method::DELETE,
            CreateDocument if cmd.name.is_empty() => Method::POST,
            _ => Method::PUT,
        };
        let mut req = self
            .client
            .request(method, url)
            .header("content-type", "application/json");
        if cmd.action == CreateDocument && !cmd.name.is_empty() {
            req = req.query(&[("op_type", "create")]);
        }
        if let Some(r) = cmd.revision {
            req = match r.stamp {
                Stamp::Legacy(version) => req.query(&[("version", version)]),
                Stamp::Elastic {
                    seq_no,
                    primary_term,
                } => req.query(&[("if_seq_no", seq_no), ("if_primary_term", primary_term)]),
                Stamp::Solr(_) => return Err(invalid()),
            };
        }
        if cmd.action != DeleteDocument {
            req = req.body(cmd.body.to_string());
        }
        let r = self.write(permit, req).await?;
        if !r["_id"].is_string() {
            return Err(malformed());
        }
        Ok(inspect::select(
            &r,
            &[
                "_index",
                "_id",
                "_version",
                "result",
                "_seq_no",
                "_primary_term",
            ],
        ))
    }
}
