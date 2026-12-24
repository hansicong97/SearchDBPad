use super::*;

pub(super) fn validate(cmd: &Command) -> Result<(), Value> {
    use Action::*;
    let b = &cmd.body;
    match cmd.action {
        CreateIndex => only(b, &["settings", "mappings", "aliases"])?,
        Merge => {
            only(b, &["max_num_segments", "only_expunge_deletes", "flush"])?;
            require(
                b.get("max_num_segments")
                    .is_none_or(|n| n.as_u64().is_some_and(|n| n > 0 && n <= i32::MAX as u64)),
            )?;
            for k in ["only_expunge_deletes", "flush"] {
                require(b.get(k).is_none_or(Value::is_boolean))?;
            }
        }
        ClearCache => {
            only(b, &["query", "fielddata", "request"])?;
            require(b.as_object().unwrap().values().all(Value::is_boolean))?;
        }
        Settings | Mapping => require(!b.as_object().unwrap().is_empty())?,
        MoveShard | CancelAllocation => {
            let node = |k: &str| {
                b[k].as_str().is_some_and(|s| {
                    !s.is_empty() && s.len() <= 256 && !s.chars().any(char::is_control)
                })
            };
            require(b["shard"].as_u64().is_some_and(|n| n <= i32::MAX as u64))?;
            if cmd.action == MoveShard {
                only(b, &["shard", "from_node", "to_node"])?;
                require(node("from_node") && node("to_node") && b["from_node"] != b["to_node"])?;
            } else {
                only(b, &["shard", "node", "allow_primary"])?;
                require(node("node") && b.get("allow_primary").is_none_or(Value::is_boolean))?;
            }
        }
        AddAlias => only(
            b,
            &[
                "filter",
                "routing",
                "index_routing",
                "search_routing",
                "is_write_index",
                "is_hidden",
            ],
        )?,
        PutTemplate | PutLegacyTemplate => {
            require(b["index_patterns"].as_array().is_some_and(|a| {
                !a.is_empty() && a.iter().all(|v| v.as_str().is_some_and(|s| !s.is_empty()))
            }))?;
        }
        _ => {}
    }
    Ok(())
}

fn template(mut v: Value) -> Value {
    if v.get("template").is_none() {
        let mut inner = json!({});
        for key in ["settings", "mappings", "aliases"] {
            if let Some(value) = v.as_object_mut().unwrap().remove(key) {
                inner[key] = value;
            }
        }
        v["template"] = inner;
    }
    v
}
fn typed(v: &mut Value) {
    if v.get("mappings").is_some_and(|m| {
        m.get("properties").is_some()
            || m.get("dynamic").is_some()
            || m.get("dynamic_templates").is_some()
    }) {
        v["mappings"] = json!({"_doc":v["mappings"].take()});
    }
}

impl Server {
    pub(super) async fn manage(&self, cmd: Command, permit: Permit<'_>) -> Reply {
        use Action::*;
        let index = &cmd.target;
        let name = &cmd.name;
        let post = |path: &str| self.changed(Method::POST, &format!("/{index}/{path}"));
        let mut b = cmd.body;
        let request = match cmd.action {
            CreateIndex => {
                if self.es6() {
                    typed(&mut b);
                }
                self.changed(Method::PUT, &format!("/{index}"))
                    .body(b.to_string())
            }
            DeleteIndex => self.changed(Method::DELETE, &format!("/{index}")),
            OpenIndex => post("_open"),
            CloseIndex => post("_close"),
            Refresh => post("_refresh"),
            Flush => post("_flush"),
            Settings => self
                .changed(Method::PUT, &format!("/{index}/_settings"))
                .body(b.to_string()),
            Mapping => {
                let path = if self.es6() {
                    format!("/{index}/_mapping/{}", self.document_type(index).await?)
                } else {
                    format!("/{index}/_mapping")
                };
                self.changed(Method::PUT, &path).body(b.to_string())
            }
            Merge | ClearCache => {
                let params: Vec<_> = b
                    .as_object()
                    .unwrap()
                    .iter()
                    .map(|(k, v)| (k, v.to_string()))
                    .collect();
                let path = if cmd.action == Merge {
                    "_forcemerge"
                } else {
                    "_cache/clear"
                };
                post(path)
                    .query(&params)
                    .timeout(std::time::Duration::from_secs(300))
            }
            AddAlias | RemoveAlias => {
                let action = if cmd.action == AddAlias {
                    "add"
                } else {
                    "remove"
                };
                b["index"] = index.clone().into();
                b["alias"] = name.clone().into();
                self.changed(Method::POST, "/_aliases")
                    .body(json!({"actions":[{(action):b}]}).to_string())
            }
            PutTemplate | PutLegacyTemplate | DeleteTemplate | DeleteLegacyTemplate => {
                let path = if cmd.action.legacy() {
                    "_template"
                } else {
                    "_index_template"
                };
                let path = format!("/{path}/{name}");
                match cmd.action {
                    PutTemplate => self
                        .changed(Method::PUT, &path)
                        .body(template(b).to_string()),
                    PutLegacyTemplate => {
                        if self.es6() {
                            typed(&mut b);
                        }
                        self.changed(Method::PUT, &path).body(b.to_string())
                    }
                    _ => self.changed(Method::DELETE, &path),
                }
            }
            MoveShard | CancelAllocation => {
                let mode = if cmd.action == MoveShard {
                    "move"
                } else {
                    "cancel"
                };
                b["index"] = index.clone().into();
                self.changed(Method::POST, "/_cluster/reroute?filter_path=acknowledged")
                    .body(json!({"commands":[{(mode):b}]}).to_string())
            }
            _ => return Err(unsupported()),
        };
        let raw = self.write(permit, request).await?;
        if raw["acknowledged"] != true && !raw["_shards"]["successful"].is_u64() {
            return Err(malformed());
        }
        let mut res = inspect::select(&raw, &["acknowledged", "shards_acknowledged", "index"]);
        if let Some(shards) = raw.get("_shards") {
            res["_shards"] = inspect::select(shards, &["total", "successful", "failed", "skipped"]);
        }
        Ok(res)
    }
}
