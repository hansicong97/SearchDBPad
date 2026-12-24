use super::{Control, Document, Failure, Format, Phase, Progress, Result};
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    fs::File,
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
};

use crate::file::{Part, validate_destination};

pub(super) struct Output {
    final_path: PathBuf,
    part: Part,
    spool: Option<Part>,
    format: Format,
    solr: bool,
    target: String,
    keys: BTreeSet<String>,
    first: bool,
}
fn safe_cell(mut text: String) -> String {
    if text.starts_with(['\t', '\r', '\n'])
        || text
            .trim_start()
            .starts_with(['=', '+', '-', '@', '＝', '＋', '－', '＠'])
    {
        text.insert(0, '\'');
    }
    text
}
fn cell(value: &Value) -> String {
    match value {
        Value::String(t) => safe_cell(t.clone()),
        Value::Null => String::new(),
        v => v.to_string(),
    }
}
impl Output {
    pub(super) fn new(dest: &Path, format: Format, solr: bool, target: &str) -> Result<Self> {
        validate_destination(dest)?;
        if dest.try_exists()? {
            return Err(Failure::Destination);
        }
        let parent = dest.parent().ok_or(Failure::Invalid)?;
        let mut part = Part::create(parent)?;
        let spool = match format {
            Format::Csv => Some(Part::create(parent)?),
            Format::Json => {
                part.writer().write_all(b"[\n")?;
                None
            }
            Format::Ndjson => None,
        };
        Ok(Self {
            final_path: dest.into(),
            part,
            spool,
            format,
            solr,
            target: target.into(),
            keys: BTreeSet::new(),
            first: true,
        })
    }
    pub(super) fn append(&mut self, doc: Document) -> Result<usize> {
        let line = match self.format {
            Format::Json => {
                let v = if self.solr {
                    doc.source
                } else {
                    json!({"_id":doc.id,"_source":doc.source})
                };
                if !self.first {
                    self.part.writer().write_all(b",\n")?;
                }
                v.to_string()
            }
            Format::Ndjson => format!(
                "{}\n{}\n",
                json!({"index":{"_index":self.target,"_id":doc.id}}),
                doc.source
            ),
            Format::Csv => {
                for k in doc.source.as_object().ok_or(Failure::Format)?.keys() {
                    if k.len() > 2048 || k.is_empty() || (!self.solr && k == "_id") {
                        return Err(Failure::Invalid);
                    }
                    self.keys.insert(k.clone());
                    if self.keys.len() > 4096 {
                        return Err(Failure::Capacity);
                    }
                }
                format!("{}\n", json!({"id":doc.id,"fields":doc.source}))
            }
        };
        self.first = false;
        self.spool
            .as_mut()
            .unwrap_or(&mut self.part)
            .writer()
            .write_all(line.as_bytes())?;
        Ok(line.len())
    }
    pub(super) fn publish(mut self, control: &Control, progress: &mut Progress) -> Result<u64> {
        if self.format == Format::Json {
            self.part.writer().write_all(b"\n]\n")?;
        }
        if let Some(mut spool) = self.spool.take() {
            spool.finish()?;
            progress.phase = Phase::Converting;
            progress.processed = 0;
            control.post(progress);
            let w = self.part.writer();
            w.write_all(b"\xef\xbb\xbf")?;
            let mut csv = csv::WriterBuilder::new()
                .terminator(csv::Terminator::CRLF)
                .from_writer(w);
            let mut names: Vec<_> = self.keys.iter().cloned().map(safe_cell).collect();
            if !self.solr {
                names.insert(0, "_id".into());
            }
            csv.write_record(names).map_err(|_| Failure::Io)?;
            for line in BufReader::new(File::open(&spool.path)?).lines() {
                control.check()?;
                let row: Value = serde_json::from_str(&line?).map_err(|_| Failure::Format)?;
                let first = (!self.solr).then(|| cell(&row["id"]));
                let values = first
                    .into_iter()
                    .chain(self.keys.iter().map(|k| cell(&row["fields"][k])));
                csv.write_record(values).map_err(|_| Failure::Io)?;
                progress.processed += 1;
                if progress.processed.is_multiple_of(250) {
                    control.post(progress);
                }
            }
            csv.flush()?;
        }
        let bytes = self.part.finish()?;
        control.check()?;
        // The new entry is atomic and never replaces a concurrently created file.
        self.part.publish(&self.final_path)?;
        Ok(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn target() -> PathBuf {
        std::env::temp_dir().join(format!("searchdbpad-{}.csv", uuid::Uuid::new_v4()))
    }
    fn make(dest: &Path) -> Output {
        let mut out = Output::new(dest, Format::Csv, false, "demo").unwrap();
        out.append(Document {
            id: Some("=1+1".into()),
            source: json!({"@name":"　-20+2","total":-45,"place":"北,京\r\n上\"海"}),
        })
        .unwrap();
        out
    }
    #[test]
    fn racing_destination_and_cancellation_preserve_existing_files() {
        for cancelled in [true, false] {
            let path = target();
            let ctl = Control::default();
            let output = make(&path);
            let tmp = output.part.path.clone();
            let spool = output.spool.as_ref().unwrap().path.clone();
            fs::write(&path, b"original").unwrap();
            if cancelled {
                ctl.cancel();
            }
            let result = output.publish(&ctl, &mut Progress::default());
            assert_eq!(
                result,
                Err(if cancelled {
                    Failure::Cancelled
                } else {
                    Failure::Destination
                })
            );
            assert_eq!(fs::read(&path).unwrap(), b"original");
            assert!(!tmp.exists() && !spool.exists());
            fs::remove_file(path).unwrap();
        }
    }
    #[test]
    fn spreadsheet_text_is_escaped_and_numeric_values_are_preserved() {
        for name in [
            "Nul.txt",
            "LPT1.json",
            "CON .data",
            "report:file.csv",
            "data.",
        ] {
            assert_eq!(validate_destination(Path::new(name)), Err(Failure::Invalid));
        }
        let path = target();
        let out = make(&path);
        let tmp = out.part.path.clone();
        let size = out
            .publish(&Control::default(), &mut Progress::default())
            .unwrap();
        assert!(!tmp.exists());
        assert_eq!(size, fs::metadata(&path).unwrap().len());
        let mut reader = csv::Reader::from_path(&path).unwrap();
        assert_eq!(
            reader.headers().unwrap().iter().collect::<Vec<_>>(),
            ["_id", "'@name", "place", "total"]
        );
        let record = reader.records().next().unwrap().unwrap();
        assert_eq!(
            record.iter().collect::<Vec<_>>(),
            ["'=1+1", "'　-20+2", "北,京\r\n上\"海", "-45"]
        );
        drop(reader);
        fs::remove_file(path).unwrap();
    }
}
