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
    connected: bool,
    run_after_schema: Option<(usize, u64)>,
    pub input_step: usize,
    wait_loading: bool,
    action: Option<Timing>,
    snapshot: bool,
}
struct Timing {
    owner: usize,
    sequence: u64,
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
    pub fn initial_selection(&self, attempt: u64, engine: usize) -> bool {
        !self.connected
            && env::var("SDBP_FIXTURE_MODE").as_deref() != Ok("Credentials")
            && attempt
                == 1 + if env::var("SDBP_GP_MODE").as_deref() == Ok("workbench") {
                    engine as u64
                } else {
                    0
                }
    }
    pub fn open(w: &Window, cx: &mut Context<Workbench>) -> Option<Self> {
        let dir = PathBuf::from(env::var_os("SDBP_GP_DIR")?);
        let run = PathBuf::from(env::var_os("SDBP_LIVE_DIR")?);
        let url = env::var("SDBP_GP_URL").ok()?;
        if !dir.is_absolute()
            || dir.parent() != Some(run.as_path())
            || !url
                .strip_suffix("/solr")
                .unwrap_or(&url)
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
            connected: false,
            run_after_schema: None,
            input_step: 0,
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
                owner: self.spaces[self.selected].tabs[self.spaces[self.selected].current].id,
                sequence: job.sequence,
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
            if probe.run_after_schema
                == Some((
                    self.spaces[self.selected].tabs[self.spaces[self.selected].current].id,
                    self.spaces[self.selected].tabs[self.spaces[self.selected].current]
                        .schema_generation,
                ))
            {
                probe.run_after_schema = None;
                self.run(w, cx)
            } else if !probe.connected {
                probe.connected = true;
                probe.ready = true;
            }
        }
    }
    // Arm callbacks from Render, not from the transport task: the frame
    // must actually contain the corresponding result and enabled button.
    pub(super) fn observe_render(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let running = self.tab().pending.as_ref().map(|p| p.start);
        let Some(probe) = &mut self.probe else { return };
        if std::mem::take(&mut probe.boot) {
            phase("render");
            cx.on_next_frame(w,|s,w,cx|{
                let at=now();
                let focused=s.tab().editor.focus_handle(cx).is_focused(w);
                let p=s.probe.as_mut().unwrap();
                let info=w.gpu_specs().map(|v|json!({"device":v.device_name,"driver":v.driver_name,"software":v.is_software_emulated}));
                p.send(json!({"event":"frame","phases":*PHASES.lock().unwrap(),"gpu":info,"scale":w.scale_factor(),"width":f32::from(w.viewport_size().width),"height":f32::from(w.viewport_size().height)}),at);
                assert!(focused);
                p.send(json!({"event":"editor","focused":focused}),now());
                let url=p.url.clone();
                if env::var("SDBP_GP_MODE").as_deref()==Ok("workbench") {
                    let engine=match env::var("SDBP_FIXTURE_ENGINE").as_deref(){Ok("solr")=>2,Ok("opensearch")=>1,_=>0};
                    for _ in 0..engine {s.switch_engine(w,cx)}
                }
                s.active().url.update(cx,|e,cx|e.set_value(url,w,cx));
                if env::var("SDBP_FIXTURE_MODE").as_deref()==Ok("Tls") && env::var("SDBP_GP_MODE").as_deref()==Ok("workbench") {
                    s.probe.as_mut().unwrap().send(json!({"event":"form"}),now());
                } else if env::var("SDBP_FIXTURE_MODE").as_deref()==Ok("Credentials") && env::var("SDBP_GP_MODE").as_deref()==Ok("workbench") {
                    let ws=s.active_mut();
                    ws.basic=true;
                    ws.user.update(cx,|e,cx|e.set_value("sdbp_local",w,cx));
                    s.probe.as_mut().unwrap().send(json!({"event":"form"}),now());
                } else {
                    s.connect(w,cx);
                }
            });
        }
        if std::mem::take(&mut probe.ready) {
            cx.on_next_frame(w, |s, w, cx| {
                assert!(s.can_run() && s.tab().editor.focus_handle(cx).is_focused(w));
                let event=json!({"event":"ready","target":s.tab().target,"schema":s.tab().schema_error.is_empty()});
                s.probe.as_mut().unwrap().send(event,now())
            });
        }
        if let Some(start) = running
            && std::mem::take(&mut probe.wait_loading)
        {
            cx.on_next_frame(w, move |s, _, cx| {
                let readonly = s
                    .tab()
                    .pending
                    .as_ref()
                    .and_then(|p| p.snapshot.as_ref())
                    .is_some_and(|e| !e.read(cx).is_editable());
                let ms = start.elapsed().as_secs_f64() * 1000.;
                assert!(s.tab().pending.is_some() && readonly);
                s.probe.as_mut().unwrap().send(
                    json!({"event":"loading","ms":ms,"readonly":readonly}),
                    now(),
                )
            });
        }
        if let Some(Timing {
            owner,
            sequence,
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
                // Manual tab changes or a close prompt can supersede a render.
                // Never attribute a different tab's next frame to this request.
                if s.tab().id != owner || s.active().sequence != sequence || s.confirm.is_some() || s.active().form || s.tab().state == Status::Idle {
                    return;
                }
                assert!(s.can_run() && s.tab().editor.read(cx).is_editable());
                let data=s.tab().grid.payload();
                let hits=data["hits"].as_array().map(|h|&h[..h.len().min(20)]);
                let mut result=match &s.tab().state{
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
                let visible=s.tab().grid.visible();
                let (json,expanded)=s.tab().grid.views();
                let visible_fields=s.fields(cx);
                let fields=(0..visible_fields.len).map(|i| &s.tab().schema["fields"][visible_fields.index(i)]["name"]).collect::<Vec<_>>();
                let label=|status: &Status| match status{Status::Running=>"running",Status::Success=>"success",Status::Idle=>"idle",Status::Cancelled=>"cancelled",Status::Error(_)=>"error"};
                let state=label(&s.tab().state);
                if s.probe.as_ref().unwrap().manual_input {
                    let data = s.input_snapshot(state, cx);
                    s.probe.as_mut().unwrap().send(data,now());
                    return;
                }
                let tabs=s.active().tabs.iter().map(|t|json!({"id":t.id,"target":t.target,"state":label(&t.state),"total":t.grid.payload()["total"]})).collect::<Vec<_>>();
                let range=s.tab().editor.read(cx).selected_range();
                let connections = s.spaces.iter().map(|space| json!({
                    "id":space.id,"engine":space.engine,"connected":!space.connection.is_null(),
                    "connecting":space.handshake.is_some(),"error":!space.error.is_empty(),
                    "tested":space.test_message.starts_with("测试通过"),
                    "running":space.running(),"tabs":space.tabs.len(),
                    "tab":space.tabs[space.current].id,"state":label(&space.tabs[space.current].state),
                    "session":space.connection["connectionId"],
                })).collect::<Vec<_>>();
                let confirm = match s.confirm { Some(Close::Tab(id))=>Some(id), _=>None };
                let data=json!({"studio":s.studio_state(w,cx),"tab":s.tab().id,"tabs":tabs,"confirm":confirm,"canRun":s.can_run(),
                    "connections":connections,"connection":s.active().id,"form":s.active().form,
                    "passwordEmpty":s.active().password.read(cx).value().is_empty(),"basic":s.active().basic,
                    "named":!s.active().alias.read(cx).value().is_empty(),
                    "passwordFocus":s.active().password.focus_handle(cx).is_focused(w),
                    "addressFocus":s.active().url.focus_handle(cx).is_focused(w),
                    "catalogFocus":s.active().search.focus_handle(cx).is_focused(w),
                    "catalog":s.active().catalog.len(),"disconnect":s.confirm==Some(Close::Connection),
                    "total":s.tab().grid.payload()["total"],"editorFocus":s.tab().displayed().focus_handle(cx).is_focused(w),
                    "filter":s.tab().filter.read(cx).value().to_string(),"selection":[range.start,range.end],"event":"ui","state":state,"target":s.tab().target,"body":s.tab().editor.read(cx).value().to_string(),"fields":fields,
                    "visible":[visible.start,visible.end],"left":s.layout.left,"right":s.layout.right,"split":s.layout.split,
                    "drawer":s.tab().drawer,"json":json,"expanded":expanded,"theme":(["system","light","dark"][s.layout.theme]),
                    "composing":s.tab().editor.read(cx).is_composing(),"sequence":s.active().sequence,
                    "fieldFocus":s.tab().filter.focus_handle(cx).is_focused(w)});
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
                    self.tab()
                        .editor
                        .update(cx, |e, cx| e.set_value(body.to_owned(), w, cx));
                }
                if let Some(target) = v["target"].as_str().filter(|t| *t != self.tab().target) {
                    self.select(target.to_string(), w, cx);
                    self.probe.as_mut().unwrap().run_after_schema =
                        Some((self.tab().id, self.tab().schema_generation));
                } else {
                    self.run(w, cx);
                    if let Some(edit) = v["editBeforeFrame"].as_str() {
                        self.tab()
                            .editor
                            .update(cx, |e, cx| e.set_value(edit.to_owned(), w, cx));
                    }
                }
            }
            Some("cancel") => self.stop(w, cx),
            Some("ui") => {
                if let Some(step) = v["step"].as_u64()
                    && let Some(probe) = self.probe.as_mut().filter(|p| p.manual_input)
                {
                    probe.input_step = step as usize;
                }
                match v["op"].as_str() {
                    Some("studio") => self.studio_input(&v, w, cx),
                    Some(op @ ("preedit" | "commit")) => self.compose(op, text, index, w, cx),
                    Some("connection") => self.activate_connection(index, w, cx),
                    Some("closeConnection") => self.request_disconnect(w, cx),
                    Some("confirmConnection") => self.disconnect(w, cx),
                    Some("settings") => self.settings(w, cx),
                    Some("engine") => self.switch_engine(w, cx),
                    Some("endpoint") if self.can_connect(w, cx) => {
                        let port = env::var("SDBP_GP_SECOND_PORT")
                            .unwrap()
                            .parse::<u16>()
                            .unwrap();
                        assert!(port > 1024);
                        let space = self.active_mut();
                        space.url.update(cx, |e, cx| {
                            e.set_value(format!("http://127.0.0.1:{port}"), w, cx)
                        });
                        space
                            .alias
                            .update(cx, |e, cx| e.set_value("北京订单", w, cx));
                        space.basic = true;
                        space.user.update(cx, |e, cx| e.set_value("fixture", w, cx));
                    }
                    Some("fixture-tls")
                        if self.can_connect(w, cx)
                            && self.panel.is_none()
                            && env::var("SDBP_FIXTURE_MODE").as_deref() == Ok("Tls") =>
                    {
                        let name = if text == "other" {
                            "SDBP_CERT_OTHER"
                        } else {
                            "SDBP_CERT_PRIMARY"
                        };
                        let port = env::var(name).unwrap().parse::<u16>().unwrap();
                        assert!(port > 1024);
                        self.active().url.update(cx, |e, cx| {
                            // Exercise the input path. set_value intentionally suppresses Change.
                            use gpui::EntityInputHandler;
                            let end = e.value().encode_utf16().count();
                            e.replace_text_in_range(
                                Some(0..end),
                                &format!("https://127.0.0.1:{port}"),
                                w,
                                cx,
                            )
                        });
                    }
                    Some("http-metadata") if self.can_connect(w, cx) && self.panel.is_none() => {
                        // Reserved invalid host. The probe never dispatches this URL.
                        let space = self.active_mut();
                        space.url.update(cx, |e, cx| {
                            e.set_value("http://example.invalid:9200/fixture", w, cx)
                        });
                        space.basic = text == "basic";
                        if space.basic {
                            space
                                .user
                                .update(cx, |e, cx| e.set_value("synthetic", w, cx));
                            space
                                .password
                                .update(cx, |e, cx| e.set_value("mock", w, cx));
                        }
                    }
                    Some("different-user") if self.can_connect(w, cx) => {
                        self.active()
                            .user
                            .update(cx, |e, cx| e.set_value("alternate", w, cx));
                    }
                    Some("credential") if self.can_connect(w, cx) => {
                        let secret = env::var("SDBP_GP_TEST_AUTH").unwrap();
                        self.active()
                            .password
                            .update(cx, |e, cx| e.set_value(secret, w, cx));
                    }
                    Some("connect") => self.connect(w, cx),
                    Some("testConnection") => self.try_connection(w, cx),
                    Some("confirm") => self.confirm_close(w, cx),
                    Some("tab") => self.activate(index, w, cx),
                    Some("close") => self.request_close(index, w, cx),
                    Some("select") => self.select(text.to_owned(), w, cx),
                    Some("caret") => self.tab().editor.update(cx, |e, cx| {
                        let end = text.parse::<usize>().unwrap_or(index);
                        if index <= end
                            && e.value().is_char_boundary(index)
                            && e.value().is_char_boundary(end)
                        {
                            e.set_selected_range(index..end, cx);
                            e.focus(w, cx);
                        }
                    }),
                    Some("json") => self.tab_mut().grid.toggle_json(),
                    Some("expand") => self.tab_mut().grid.expand(index),
                    Some("scroll") => self.tab_mut().grid.scroll_to(index),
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
                        .tab()
                        .filter
                        .update(cx, |e, cx| e.set_value(text.to_owned(), w, cx)),
                    Some("insert") => self.edit_json(Some(text), w, cx),
                    Some("edit") => {
                        self.tab_mut().reset();
                        self.tab().editor.update(cx, |e, cx| {
                            e.set_value(text.to_owned(), w, cx);
                            e.set_selected_range(text.len()..text.len(), cx);
                            e.focus(w, cx);
                        });
                        self.edited(self.active().id, cx);
                    }
                    Some("key") => {
                        let key = Keystroke::parse_with_os(text, OperatingSystem::Windows).unwrap();
                        w.defer(cx, move |w, cx| {
                            w.dispatch_keystroke(key, cx);
                        });
                        if (text == "ctrl-enter"
                            && self.panel.is_none()
                            && self.can_run()
                            && !self.composing(w, cx))
                            || (text == "escape"
                                && self.confirm.is_none()
                                && self.tab().pending.is_some())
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
