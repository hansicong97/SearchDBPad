//! Only built with --features probe for a disposable loopback test node.
//! Start/stop clocks run in the application. Driver polling is timed separately.
use super::*;
use std::{
    env,
    fs::{File, OpenOptions},
    io::{BufRead, BufReader, Write},
    path::PathBuf,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

static PHASES: std::sync::Mutex<Vec<(&str, f64)>> = std::sync::Mutex::new(Vec::new());
pub fn phase(name: &'static str) {
    PHASES.lock().unwrap().push((name, now()));
}
pub struct Probe {
    pub manual_input: bool,
    out: File,
    url: String,
    boot: bool,
    ready: bool,
    run_after_schema: bool,
    wait_loading: bool,
    action: Option<Timing>,
    snapshot: bool,
}
struct Timing {
    start: Instant,
    worker: Option<Instant>,
    settled: Instant,
    loading_rendered: bool,
    snapshot_at_stop: bool,
    via: &'static str,
}
fn now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs_f64()
        * 1000.
}
impl Probe {
    pub fn open(w: &Window, cx: &mut Context<Workbench>) -> Option<Self> {
        let dir = PathBuf::from(env::var_os("SDBP_GP_DIR")?);
        let run = PathBuf::from(env::var_os("SDBP_LIVE_DIR")?);
        let url = env::var("SDBP_GP_URL").ok()?;
        if !dir.is_absolute()
            || dir.parent() != Some(run.as_path())
            || !url
                .strip_prefix("http://127.0.0.1:")?
                .parse::<u16>()
                .is_ok_and(|p| p > 1024)
        {
            return None;
        }
        let out = OpenOptions::new()
            .append(true)
            .open(dir.join("events.jsonl"))
            .ok()?;
        let mut input = BufReader::new(File::open(dir.join("cmd.jsonl")).ok()?);
        let (tx, mut rx) = tokio::sync::mpsc::channel(4);
        std::thread::spawn(move || {
            let mut line = String::new();
            while !tx.is_closed() {
                match input.read_line(&mut line) {
                    Ok(0) => std::thread::sleep(Duration::from_millis(3)),
                    Ok(_) if line.ends_with('\n') => {
                        if let Ok(v) = serde_json::from_str::<Value>(&line) {
                            let _ = tx.blocking_send(v);
                        }
                        line.clear();
                    }
                    Ok(_) => {}
                    Err(_) => break,
                }
            }
        });
        cx.spawn_in(w, async move |this, cx| {
            while let Some(v) = rx.recv().await {
                if this.update_in(cx, |s, w, cx| s.command(v, w, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        Some(Self {
            manual_input: matches!(
                env::var("SDBP_GP_MODE").as_deref(),
                Ok("input" | "inputcheck")
            ),
            out,
            url,
            boot: true,
            ready: false,
            run_after_schema: false,
            wait_loading: false,
            action: None,
            snapshot: false,
        })
    }
    fn send(&mut self, mut event: Value, at: f64) {
        event["at"] = at.into();
        writeln!(self.out, "{event}").unwrap();
    }
}
impl Workbench {
    pub(super) fn sample(&mut self, job: &super::Active, via: &'static str) {
        if let Some(probe) = self.probe.as_mut().filter(|p| !p.manual_input) {
            probe.action = Some(Timing {
                start: job.start,
                worker: job.finished.get().copied(),
                settled: Instant::now(),
                loading_rendered: job.snapshot.is_some(),
                snapshot_at_stop: job.snapshot_at_stop,
                via,
            })
        }
    }
    pub(super) fn on_schema(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(probe) = &mut self.probe {
            if std::mem::take(&mut probe.run_after_schema) {
                self.run(w, cx)
            } else {
                probe.ready = true;
            }
        }
    }
    // Arm callbacks from Render, not from the transport task: the frame
    // must actually contain the corresponding result and enabled button.
    pub(super) fn observe_render(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(probe) = &mut self.probe else { return };
        if std::mem::take(&mut probe.boot) {
            phase("render");
            cx.on_next_frame(w,|s,w,cx|{
                let at=now();
                let p=s.probe.as_mut().unwrap();
                let info=w.gpu_specs().map(|v|json!({"device":v.device_name,"driver":v.driver_name,"software":v.is_software_emulated}));
                p.send(json!({"event":"frame","phases":*PHASES.lock().unwrap(),"gpu":info,"scale":w.scale_factor(),"width":f32::from(w.viewport_size().width),"height":f32::from(w.viewport_size().height)}),at);
                let focused=s.editor.focus_handle(cx).is_focused(w);
                assert!(focused);
                p.send(json!({"event":"editor","focused":focused}),now());
                s.url.update(cx,|e,cx|e.set_value(p.url.clone(),w,cx));
                s.connect(w,cx);
            });
        }
        if std::mem::take(&mut probe.ready) {
            cx.on_next_frame(w, |s, w, cx| {
                assert!(s.can_run() && s.editor.focus_handle(cx).is_focused(w));
                s.probe.as_mut().unwrap().send(
                    json!({"event":"ready","target":s.target,"schema":s.schema_error.is_empty()}),
                    now(),
                )
            });
        }
        if self.state == Status::Running && std::mem::take(&mut probe.wait_loading) {
            let start = self.pending.as_ref().unwrap().start;
            cx.on_next_frame(w, move |s, _, cx| {
                let readonly = s
                    .pending
                    .as_ref()
                    .and_then(|p| p.snapshot.as_ref())
                    .is_some_and(|e| !e.read(cx).is_editable());
                let ms = start.elapsed().as_secs_f64() * 1000.;
                assert!(s.pending.is_some() && readonly);
                s.probe.as_mut().unwrap().send(
                    json!({"event":"loading","ms":ms,"readonly":readonly}),
                    now(),
                )
            });
        }
        if let Some(Timing {
            start,
            worker,
            settled,
            loading_rendered,
            snapshot_at_stop,
            via,
        }) = probe.action.take()
        {
            let rendered = Instant::now();
            let active = w.is_window_active();
            let visible = w.is_visible();
            let refresh = w.refresh_interval(cx).map(|d| d.as_secs_f64() * 1000.);
            cx.on_next_frame(w,move|s,_,cx|{
                let at=now();
                let ms=start.elapsed().as_secs_f64()*1000.;
                assert!(s.can_run() && s.editor.read(cx).is_editable());
                let data=s.grid.payload();
                let hits=data["hits"].as_array().map(|h|&h[..h.len().min(20)]);
                let mut result=match &s.state{
                    Status::Success=>json!({"event":"success","total":data["total"],"relation":data["totalRelation"],"hits":hits}),
                    Status::Cancelled=>json!({"event":"cancelled"}),
                    Status::Error(e)=>json!({"event":"error","message":e}),
                    _=>panic!("incomplete sample"),
                };
                result["ms"]=ms.into();
                let since_start = |t: Instant| t.duration_since(start).as_secs_f64()*1000.;
                result["timeline"]=json!({
                    "worker":worker.filter(|t| *t>=start).map(since_start),
                    "settled":since_start(settled),"render":since_start(rendered),
                    "active":active,"visible":visible,"refreshMs":refresh,"loadingRendered":loading_rendered,
                    "snapshotAtStop":snapshot_at_stop,"via":via
                });
                s.probe.as_mut().unwrap().send(result,at)
            });
        }
        if std::mem::take(&mut probe.snapshot) {
            cx.on_next_frame(w,|s,w,cx|{
                let visible=s.grid.visible();
                let (json,expanded)=s.grid.views();
                let fields=s.fields(cx).into_iter().map(|f|&f["name"]).collect::<Vec<_>>();
                let state=match s.state{Status::Running=>"running",Status::Success=>"success",Status::Idle=>"idle",Status::Cancelled=>"cancelled",Status::Error(_)=>"error"};
                if s.probe.as_ref().unwrap().manual_input {
                    let data = s.input_snapshot(state, cx);
                    s.probe.as_mut().unwrap().send(data,now());
                    return;
                }
                let data=json!({"event":"ui","state":state,"target":s.target,"body":s.editor.read(cx).value().to_string(),"fields":fields,
                    "visible":[visible.start,visible.end],"left":s.layout.left,"right":s.layout.right,"split":s.layout.split,
                    "drawer":s.layout.drawer,"json":json,"expanded":expanded,"theme":(["system","light","dark"][s.layout.theme]),
                    "composing":s.editor.read(cx).is_composing(),"sequence":s.sequence,
                    "fieldFocus":s.filter.focus_handle(cx).is_focused(w)});
                s.probe.as_mut().unwrap().send(data,now());
            });
        }
    }
    fn command(&mut self, v: Value, w: &mut Window, cx: &mut Context<Self>) {
        let text = v["text"].as_str().unwrap_or_default();
        let index = v["index"].as_u64().unwrap_or_default() as usize;
        match v["action"].as_str() {
            Some("quit") => cx.quit(),
            Some("run") => {
                self.probe.as_mut().unwrap().wait_loading = v["waitLoading"] == true;
                if let Some(body) = v["body"].as_str() {
                    self.editor
                        .update(cx, |e, cx| e.set_value(body.to_owned(), w, cx));
                }
                if let Some(target) = v["target"].as_str().filter(|t| *t != self.target) {
                    self.probe.as_mut().unwrap().run_after_schema = true;
                    self.select(target.to_string(), w, cx)
                } else {
                    self.run(w, cx);
                    if let Some(edit) = v["editBeforeFrame"].as_str() {
                        self.editor
                            .update(cx, |e, cx| e.set_value(edit.to_owned(), w, cx));
                    }
                }
            }
            Some("cancel") => self.stop(w, cx),
            Some("ui") => {
                match v["op"].as_str() {
                    Some(op @ ("preedit" | "commit")) => self.compose(op, text, index, w, cx),
                    Some("caret") => self.editor.update(cx, |e, cx| {
                        if e.value().is_char_boundary(index) {
                            e.set_selected_range(index..index, cx);
                            e.focus(w, cx);
                        }
                    }),
                    Some("json") => self.grid.toggle_json(),
                    Some("expand") => self.grid.expand(index),
                    Some("scroll") => self.grid.scroll_to(index),
                    Some("theme") => self.theme(
                        match text {
                            "light" => 1,
                            "dark" => 2,
                            _ => 0,
                        },
                        w,
                        cx,
                    ),
                    Some("fields") => self.fields_panel(false, w, cx),
                    Some("filter") => self
                        .filter
                        .update(cx, |e, cx| e.set_value(text.to_owned(), w, cx)),
                    Some("insert") => self.insert(text, w, cx),
                    Some("edit") => {
                        self.reset();
                        self.editor.update(cx, |e, cx| {
                            e.set_value(text.to_owned(), w, cx);
                            e.set_selected_range(text.len()..text.len(), cx);
                            e.focus(w, cx);
                        });
                    }
                    Some("key") => {
                        let key = Keystroke::parse_with_os(text, OperatingSystem::Windows).unwrap();
                        w.defer(cx, move |w, cx| {
                            w.dispatch_keystroke(key, cx);
                        });
                        if (text == "ctrl-enter" && !self.editor.read(cx).is_composing())
                            || (text == "escape" && self.pending.is_some())
                        {
                            return;
                        }
                    }
                    _ => {}
                }
                self.probe.as_mut().unwrap().snapshot = true;
                cx.notify();
            }
            _ => {}
        }
    }
}
