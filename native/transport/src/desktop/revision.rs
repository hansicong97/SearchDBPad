//! Do not seed full-document replacements with projections from a search.
//! A revision is returned only by a direct, same-session document read.
use super::*;

#[derive(Clone)]
pub struct Revision {
    server: Weak<Server>,
    target: String,
    id: String,
    pub(super) key: String,
    pub(super) stamp: Stamp,
}
#[derive(Clone, Copy)]
pub(super) enum Stamp {
    Elastic { seq_no: u64, primary_term: u64 },
    Legacy(u64),
    Solr(i64),
}

impl Revision {
    pub fn matches(&self, target: &str, id: &str) -> bool {
        self.target == target && self.id == id
    }
    pub(super) fn check(&self, server: &Server, cmd: &Command) -> Result<(), Value> {
        require(std::ptr::eq(self.server.as_ptr(), server) && self.matches(&cmd.target, &cmd.name))
    }
}

pub struct CurrentDocument {
    pub source: Value,
    pub revision: Revision,
}

impl Session {
    pub async fn document(
        &self,
        id: &str,
        target: &str,
        name: &str,
    ) -> Result<CurrentDocument, Value> {
        let server = self.desk(id)?;
        server.resource(target)?;
        document::check_id(name, false)?;
        let (source, key, stamp) = if server.solr() {
            let key = server.unique_key(target).await?;
            let req = server.get(&format!("/{target}/get")).query(&[
                ("id", name),
                ("fl", "*,_version_"),
                ("wt", "json"),
            ]);
            let mut doc = server.send(req, Op::Job).await?["doc"].take();
            if doc.is_null() {
                return Err(error(Code::ResourceNotFound, Op::Job));
            }
            let version = doc["_version_"]
                .as_i64()
                .filter(|n| *n > 1)
                .ok_or_else(unsupported)?;
            require(doc.get(&key).is_some())?;
            let (_, source) = document::solr_document(&key, name, doc.take())?;
            (source, key, Stamp::Solr(version))
        } else {
            let kind = server.document_type(target).await?;
            let url = server.document_url(target, &kind, name)?;
            let mut raw = server.send(server.client.get(url), Op::Job).await?;
            if raw["found"] != true {
                return Err(error(Code::ResourceNotFound, Op::Job));
            }
            // Aliases with routing, projections and disabled _source cannot
            // safely identify a complete, replaceable record here.
            if raw["_index"] != target
                || raw["_id"] != name
                || raw.get("_routing").is_some()
                || !raw["_source"].is_object()
            {
                return Err(unsupported());
            }
            let stamp = if server.es6() {
                Stamp::Legacy(
                    raw["_version"]
                        .as_u64()
                        .filter(|n| *n > 0)
                        .ok_or_else(malformed)?,
                )
            } else {
                Stamp::Elastic {
                    seq_no: raw["_seq_no"].as_u64().ok_or_else(malformed)?,
                    primary_term: raw["_primary_term"]
                        .as_u64()
                        .filter(|n| *n > 0)
                        .ok_or_else(malformed)?,
                }
            };
            (raw["_source"].take(), kind, stamp)
        };
        self.current(&server, Value::Null)?;
        Ok(CurrentDocument {
            source,
            revision: Revision {
                server: Arc::downgrade(&server),
                target: target.into(),
                id: name.into(),
                key,
                stamp,
            },
        })
    }
}
