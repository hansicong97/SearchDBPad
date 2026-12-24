//! File and network work runs on a worker. No file paths or document contents
//! in progress events, fixed public errors, and explicit per-job cancellation.
mod output;
mod rows;
use crate::{Failure, Result};
use searchdbpad_transport::{
    Session,
    desktop::{Commit, Document, ImportMode},
};
use serde_json::{Value, json};
use std::fs::File;
use std::io::{Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};
use tokio::sync::Notify;

const MAX_ROW: usize = 2 * 1024 * 1024;
const BATCH_SIZE: usize = 400;
const BATCH_BYTES: usize = 3 * 1024 * 1024;

#[derive(Default, Clone, Copy, Debug, Eq, PartialEq)]
pub enum Format {
    #[default]
    Json,
    Ndjson,
    Csv,
}
impl Format {
    pub fn from_path(path: &Path) -> Option<Self> {
        match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
            "csv" => Some(Self::Csv),
            "json" => Some(Self::Json),
            "ndjson" | "jsonl" | "bulk" => Some(Self::Ndjson),
            _ => None,
        }
    }
    pub fn extension(self) -> &'static str {
        match self {
            Self::Json => "json",
            Self::Ndjson => "ndjson",
            Self::Csv => "csv",
        }
    }
    fn validate(self, solr: bool) -> Result<()> {
        if solr && self == Self::Ndjson {
            return Err(Failure::Unsupported);
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    #[default]
    Reading,
    Ready,
    Checking,
    Clearing,
    Writing,
    Committing,
    Fetching,
    Converting,
    Done,
}
impl Phase {
    pub fn label(self) -> &'static str {
        match self {
            Self::Reading => "扫描文件",
            Self::Ready => "待确认",
            Self::Checking => "核对文档",
            Self::Clearing => "替换目标",
            Self::Writing => "写入",
            Self::Committing => "提交或刷新",
            Self::Fetching => "读取结果",
            Self::Converting => "生成 CSV",
            Self::Done => "完成",
        }
    }
}

#[derive(Default, Clone)]
pub struct Progress {
    pub phase: Phase,
    pub total: usize,
    pub processed: usize,
    pub success: usize,
    pub failed: usize,
    pub bytes: u64,
    pub cleared: bool,
    pub failed_rows: Vec<usize>,
}
impl Progress {
    fn rejected(&mut self, row: usize) {
        self.failed += 1;
        if self.failed_rows.len() < 20 {
            self.failed_rows.push(row);
        }
    }
    pub fn description(&self) -> String {
        let count = if self.total == 0 {
            self.processed.to_string()
        } else {
            format!("{}/{}", self.processed, self.total)
        };
        format!(
            "{}  {}  ·  成功 {}  ·  失败 {}  ·  {:.1} MiB",
            self.phase.label(),
            count,
            self.success,
            self.failed,
            self.bytes as f64 / 1048576.
        )
    }
}

#[derive(Default)]
pub struct Control {
    stopped: AtomicBool,
    signal: Notify,
    state: Mutex<Progress>,
}
impl Control {
    pub fn cancel(&self) {
        self.stopped.store(true, Ordering::Release);
        self.signal.notify_one();
    }
    pub fn progress(&self) -> Progress {
        self.state.lock().unwrap().clone()
    }
    pub fn cancelled(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }
    fn check(&self) -> Result<()> {
        if self.cancelled() {
            Err(Failure::Cancelled)
        } else {
            Ok(())
        }
    }
    fn post(&self, p: &Progress) {
        *self.state.lock().unwrap() = p.clone();
    }
    pub async fn wait<T>(&self, request: impl std::future::Future<Output = T>) -> Result<T> {
        self.check()?;
        tokio::select! {biased;_ = self.signal.notified()=>Err(Failure::Cancelled),response=request=>Ok(response)}
    }
}

pub struct Reviewed {
    file: File,
    format: Format,
    solr: bool,
    count: usize,
    bytes: u64,
    sample: Value,
}
impl Reviewed {
    pub fn sample(&self) -> &Value {
        &self.sample
    }
    pub fn count(&self) -> usize {
        self.count
    }
    pub fn format(&self) -> Format {
        self.format
    }
    pub fn bytes(&self) -> u64 {
        self.bytes
    }
    fn rows(&mut self) -> Result<rows::Rows<&mut File>> {
        self.file.seek(SeekFrom::Start(0))?;
        rows::Rows::new(&mut self.file, self.format, self.solr)
    }
}

// CSV escaping and long field names can expand the wire representation well
// past the input record limit. Reject that before the user can confirm a replace.
fn measured(doc: Document) -> Result<(Document, usize)> {
    let size = doc.source.to_string().len();
    if size > MAX_ROW {
        Err(Failure::Capacity)
    } else {
        Ok((doc, size))
    }
}

/// Keep the same file handle through preview, validation and import. On Windows
/// deny simultaneous writers and replacement until the reviewed input is dropped.
pub fn preview(path: &Path, format: Format, solr: bool, control: &Control) -> Result<Reviewed> {
    control.check()?;
    format.validate(solr)?;
    let mut options = File::options();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(1);
    }
    let file = options.open(path)?;
    if !file.metadata()?.is_file() {
        return Err(Failure::Invalid);
    }
    let mut state = Progress {
        bytes: file.metadata()?.len(),
        ..Default::default()
    };
    control.post(&state);
    let mut sample = vec![];
    let mut shown = 0;
    for row in rows::Rows::new(&file, format, solr)? {
        control.check()?;
        let (d, size) = row.and_then(measured).inspect_err(|_| {
            state.rejected(state.processed + 1);
            control.post(&state)
        })?;
        state.processed += 1;
        if sample.len() < 10 && shown < 128 * 1024 {
            if shown + size <= 128 * 1024 {
                sample.push(json!({"id":d.id,"fields":d.source}));
            }
            shown += size;
        }
        if state.processed.is_multiple_of(250) {
            control.post(&state);
        }
    }
    if state.processed == 0 {
        return Err(Failure::Source);
    }
    state.total = state.processed;
    state.phase = Phase::Ready;
    control.post(&state);
    Ok(Reviewed {
        file,
        format,
        solr,
        count: state.total,
        bytes: state.bytes,
        sample: Value::Array(sample),
    })
}

#[derive(Clone)]
pub struct Destination {
    pub session: Arc<Session>,
    pub id: String,
    pub target: String,
    pub solr: bool,
}

fn request_failure(e: Value) -> Failure {
    match e["payload"]["code"].as_str() {
        Some("auth_failed") => Failure::Forbidden,
        Some("unsupported_capability") => Failure::Unsupported,
        Some("conflict" | "connection_not_found") => Failure::Changed,
        Some("payload_too_large") => Failure::Capacity,
        Some("cancelled") => Failure::Cancelled,
        _ => Failure::Request,
    }
}
impl Destination {
    pub async fn import(
        &self,
        mut review: Reviewed,
        mode: ImportMode,
        commit: Commit,
        typed: &str,
        control: &Control,
    ) -> Result<Progress> {
        if review.solr != self.solr {
            return Err(Failure::Changed);
        }
        let mut p = Progress {
            phase: Phase::Checking,
            total: review.count,
            bytes: review.bytes,
            ..Default::default()
        };
        control.post(&p);
        let mut job = control
            .wait(
                self.session
                    .begin_import(&self.id, &self.target, mode, commit, typed),
            )
            .await?
            .map_err(request_failure)?;
        // Revalidate the complete input against the live schema before clearing.
        // Append can skip bad ids. A replace with an invalid row never starts.
        if mode == ImportMode::Replace {
            for doc in review.rows()? {
                control.check()?;
                let (doc, _) = doc.and_then(measured).inspect_err(|_| {
                    p.rejected(p.processed + 1);
                    control.post(&p);
                })?;
                if job.check(&doc).is_err() {
                    p.rejected(p.processed + 1);
                    control.post(&p);
                    return Err(Failure::Source);
                }
                p.processed += 1;
                if p.processed.is_multiple_of(250) {
                    control.post(&p);
                }
            }
            if p.processed != p.total {
                return Err(Failure::Changed);
            }
            p.processed = 0;
        }
        let mut docs = review.rows()?.enumerate().peekable();
        let mut pending = None;
        while pending.is_some() || docs.peek().is_some() {
            control.check()?;
            let mut batch = vec![];
            let mut lines = vec![];
            let mut bytes = 0;
            while batch.len() < BATCH_SIZE {
                control.check()?;
                let Some((index, value)) = pending.take().or_else(|| docs.next()) else {
                    break;
                };
                let (doc, size) = measured(value?)?;
                if job.check(&doc).is_err() {
                    if mode == ImportMode::Replace {
                        return Err(Failure::Source);
                    }
                    p.rejected(index + 1);
                    p.processed += 1;
                    continue;
                }
                if bytes + size > BATCH_BYTES {
                    pending = Some((index, Ok(doc)));
                    break;
                }
                bytes += size;
                batch.push(doc);
                lines.push(index + 1);
            }
            if batch.is_empty() {
                control.post(&p);
                continue;
            }
            p.phase = if mode == ImportMode::Replace && !p.cleared {
                Phase::Clearing
            } else {
                Phase::Writing
            };
            control.post(&p);
            let response = control.wait(job.send(batch)).await;
            p.cleared = job.cleared();
            control.post(&p);
            let completed = response?.map_err(request_failure)?;
            p.success += completed.success;
            for position in completed.failed {
                p.rejected(lines[position]);
            }
            p.processed += lines.len();
            p.phase = Phase::Writing;
            control.post(&p);
        }
        if p.processed != p.total {
            return Err(Failure::Changed);
        }
        if p.success == 0 {
            return Err(Failure::Source);
        }
        p.phase = Phase::Committing;
        control.post(&p);
        control.wait(job.finish()).await?.map_err(request_failure)?;
        p.phase = Phase::Done;
        control.post(&p);
        Ok(p)
    }
    pub async fn export(&self, request: Export, control: &Control) -> Result<Progress> {
        request.format.validate(self.solr)?;
        control.check()?;
        let mut output =
            output::Output::new(&request.path, request.format, self.solr, &self.target)?;
        let mut state = Progress {
            phase: Phase::Fetching,
            ..Default::default()
        };
        control.post(&state);
        let mut job = control
            .wait(
                self.session
                    .download(&self.id, &self.target, request.query, request.limit),
            )
            .await?
            .map_err(request_failure)?;
        let streamed = async {
            loop {
                let docs = control.wait(job.page()).await?.map_err(request_failure)?;
                if docs.is_empty() {
                    break;
                }
                state.total = job.total().unwrap_or(0).min(request.limit as u64) as usize;
                for doc in docs {
                    control.check()?;
                    state.bytes += output.append(doc)? as u64;
                    state.processed += 1;
                    state.success += 1;
                }
                control.post(&state);
            }
            Ok::<(), Failure>(())
        }
        .await;
        // Scroll release is independent of the job signal, including cancellation.
        let cleanup = job.close().await;
        streamed?;
        cleanup.map_err(request_failure)?;
        control.check()?;
        state.bytes = output.publish(control, &mut state)?;
        state.phase = Phase::Done;
        control.post(&state);
        Ok(state)
    }
}

pub struct Export {
    pub path: PathBuf,
    pub format: Format,
    pub limit: usize,
    pub query: Value,
}
