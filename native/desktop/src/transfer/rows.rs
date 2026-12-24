//! Stream arrays, newline-delimited JSON (including index/create pairs), or
//! strict UTF-8 CSV. Keep a hard ceiling on each record, including broken quotes.
use super::{Document, Failure, Format, MAX_ROW, Result};
use searchdbpad_transport::desktop::parse_document;
use serde_json::{Value, json};
use std::collections::HashSet;
use std::io::{self, BufRead, BufReader, Read};

pub(super) struct Rows<R: Read> {
    stream: Reader<R>,
    native: bool,
    finished: bool,
}
enum Reader<R: Read> {
    Array {
        data: BufReader<R>,
        started: bool,
    },
    Lines {
        data: BufReader<R>,
        bulk: Option<bool>,
    },
    Csv {
        data: Box<csv::Reader<StrictCsv<BufReader<R>>>>,
        keys: Vec<String>,
    },
}

fn id(v: Option<&Value>) -> Result<Option<String>> {
    match v {
        Some(Value::String(s)) if !s.is_empty() => Ok(Some(s.clone())),
        None | Some(Value::Null) => Ok(None),
        _ => Err(Failure::Invalid),
    }
}

fn record(bytes: &[u8]) -> Result<Value> {
    if bytes.len() > MAX_ROW {
        return Err(Failure::Capacity);
    }
    let text = std::str::from_utf8(bytes).map_err(|_| Failure::Format)?;
    parse_document(text)
        .ok()
        .filter(Value::is_object)
        .ok_or(Failure::Format)
}
fn object(mut obj: Value, native: bool) -> Result<Document> {
    if native {
        return Ok(Document {
            id: None,
            source: obj,
        });
    }
    let mut key = id(obj.get("_id"))?;
    let source = if obj.get("_source").is_some() {
        obj["_source"].take()
    } else if obj["id"].is_string() && obj.get("fields").is_some() {
        key = id(obj.get("id"))?;
        obj["fields"].take()
    } else {
        obj.as_object_mut().unwrap().remove("_id");
        obj
    };
    if !source.is_object() {
        return Err(Failure::Format);
    }
    Ok(Document { id: key, source })
}
fn one<R: Read>(data: &mut BufReader<R>) -> Result<Option<u8>> {
    let mut b = [0];
    if data.read(&mut b)? == 0 {
        Ok(None)
    } else {
        Ok(Some(b[0]))
    }
}
fn nonspace<R: Read>(data: &mut BufReader<R>) -> Result<Option<u8>> {
    loop {
        match one(data)? {
            Some(b' ' | b'\r' | b'\n' | b'\t') => {}
            c => return Ok(c),
        }
    }
}
fn array<R: Read>(data: &mut BufReader<R>, started: &mut bool) -> Result<Option<Value>> {
    let mut c = nonspace(data)?;
    if c == Some(b']') {
        if nonspace(data)?.is_some() {
            return Err(Failure::Format);
        }
        return Ok(None);
    }
    if *started {
        if c != Some(b',') {
            return Err(Failure::Format);
        }
        c = nonspace(data)?;
    }
    if c != Some(b'{') {
        return Err(Failure::Format);
    }
    *started = true;
    let mut bytes = vec![b'{'];
    let mut depth = 1usize;
    let mut quoted = false;
    let mut escape = false;
    loop {
        let chunk = data.fill_buf()?;
        if chunk.is_empty() {
            return Err(Failure::Format);
        }
        let mut take = 0;
        for &ch in chunk {
            take += 1;
            if quoted {
                if escape {
                    escape = false;
                } else if ch == b'\\' {
                    escape = true;
                } else if ch == b'"' {
                    quoted = false;
                }
            } else {
                match ch {
                    b'"' => quoted = true,
                    b'{' => depth += 1,
                    b'}' => {
                        depth -= 1;
                        if depth == 0 {
                            break;
                        }
                    }
                    _ => {}
                }
            }
        }
        if bytes.len() + take > MAX_ROW {
            return Err(Failure::Capacity);
        }
        bytes.extend_from_slice(&chunk[..take]);
        data.consume(take);
        if depth == 0 {
            return record(&bytes).map(Some);
        }
    }
}
fn line<R: Read>(data: &mut BufReader<R>) -> Result<Option<Value>> {
    let mut buf = vec![];
    loop {
        if data.take(MAX_ROW as u64 + 1).read_until(b'\n', &mut buf)? == 0 {
            return Ok(None);
        }
        if buf.len() > MAX_ROW {
            return Err(Failure::Capacity);
        }
        if !buf.iter().all(u8::is_ascii_whitespace) {
            return record(&buf).map(Some);
        }
        buf.clear()
    }
}
fn ndjson<R: Read>(data: &mut BufReader<R>, bulk: &mut Option<bool>) -> Result<Option<Document>> {
    let Some(mut head) = line(data)? else {
        return Ok(None);
    };
    let action = head
        .as_object()
        .unwrap()
        .keys()
        .next()
        .cloned()
        .filter(|s| {
            matches!(s.as_str(), "create" | "index" | "delete" | "update")
                && head.as_object().unwrap().len() == 1
        });
    if !*bulk.get_or_insert(action.is_some()) {
        if action.is_some() {
            return Err(Failure::Format);
        }
        return object(head, false).map(Some);
    }
    let action = action.ok_or(Failure::Format)?;
    if !matches!(action.as_str(), "index" | "create") {
        return Err(Failure::Unsupported);
    }
    let meta = head[&action].take();
    if !meta.is_object() {
        return Err(Failure::Format);
    }
    // Discard all source routing, index, type and pipeline metadata.
    let key = id(meta.get("_id"))?;
    let mut doc = object(line(data)?.ok_or(Failure::Format)?, false)?;
    if key.is_some() {
        doc.id = key;
    }
    Ok(Some(doc))
}

#[derive(Default)]
enum Quote {
    #[default]
    Start,
    Value,
    Quoted,
    After,
}
struct StrictCsv<R> {
    source: R,
    state: Quote,
    size: usize,
}
impl<R: Read> Read for StrictCsv<R> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        use Quote::*;
        let n = self.source.read(out)?;
        let bad = || io::Error::from(io::ErrorKind::InvalidData);
        if n == 0 && matches!(self.state, Quoted) {
            return Err(bad());
        }
        for &b in &out[..n] {
            self.size += 1;
            if self.size > MAX_ROW {
                return Err(bad());
            }
            match (&self.state, b) {
                (Start | After, b'"') => self.state = Quoted,
                (Quoted, b'"') => self.state = After,
                (Quoted, _) => {}
                (_, b'\r' | b'\n') => {
                    self.size = 0;
                    self.state = Start;
                }
                (_, b',') => self.state = Start,
                (Value, b'"') | (After, _) => return Err(bad()),
                _ => self.state = Value,
            }
        }
        Ok(n)
    }
}
impl<R: Read> Rows<R> {
    pub(super) fn new(source: R, format: Format, native: bool) -> Result<Self> {
        let mut data = BufReader::with_capacity(65536, source);
        if data.fill_buf()?.starts_with(b"\xef\xbb\xbf") {
            data.consume(3);
        }
        let stream = match format {
            Format::Json => {
                if nonspace(&mut data)? != Some(b'[') {
                    return Err(Failure::Format);
                }
                Reader::Array {
                    data,
                    started: false,
                }
            }
            Format::Ndjson if native => return Err(Failure::Unsupported),
            Format::Ndjson => Reader::Lines { data, bulk: None },
            Format::Csv => {
                let mut data = Box::new(csv::ReaderBuilder::new().flexible(false).from_reader(
                    StrictCsv {
                        source: data,
                        state: Quote::Start,
                        size: 0,
                    },
                ));
                let keys = data
                    .headers()
                    .map_err(|_| Failure::Format)?
                    .iter()
                    .map(|s| s.trim().to_owned())
                    .collect::<Vec<_>>();
                if keys.is_empty()
                    || keys.len() > 4096
                    || keys.iter().any(|k| k.is_empty() || k.len() > 2048)
                    || keys.iter().collect::<HashSet<_>>().len() != keys.len()
                {
                    return Err(Failure::Format);
                }
                Reader::Csv { data, keys }
            }
        };
        Ok(Self {
            stream,
            native,
            finished: false,
        })
    }
    fn read(&mut self) -> Result<Option<Document>> {
        match &mut self.stream {
            Reader::Array { data, started } => array(data, started)?
                .map(|v| object(v, self.native))
                .transpose(),
            Reader::Lines { data, bulk } => ndjson(data, bulk),
            Reader::Csv { data, keys } => {
                let mut record = csv::StringRecord::new();
                if !data.read_record(&mut record).map_err(|_| Failure::Format)? {
                    return Ok(None);
                }
                let mut source = json!({});
                let mut id = None;
                for (key, value) in keys.iter().zip(record.iter()) {
                    if !self.native && key == "_id" {
                        if !value.is_empty() {
                            id = Some(value.into());
                        }
                    } else {
                        source[key] = value.into();
                    }
                }
                Ok(Some(Document { id, source }))
            }
        }
    }
}
impl<R: Read> Iterator for Rows<R> {
    type Item = Result<Document>;
    fn next(&mut self) -> Option<Self::Item> {
        if self.finished {
            return None;
        }
        let next = self.read();
        self.finished = !matches!(next, Ok(Some(_)));
        next.transpose()
    }
}
