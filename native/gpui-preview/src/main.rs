#![windows_subsystem = "windows"]
#![forbid(unsafe_code)]
#[cfg(feature = "probe")]
mod composition;
mod grid;
mod model;
#[cfg(feature = "probe")]
mod probe;
mod view;

use gpui::{prelude::*, *};
use gpui_component::{
    Root, Theme, ThemeMode,
    input::{EditorState, InputEvent, InputState},
};
use model::*;
use searchdbpad_transport::{Reply, Session};
use serde_json::{Value, json};
use std::{sync::Arc, time::Instant};
use view::{Layout, Palette};

#[derive(PartialEq)]
enum Status {
    Idle,
    Running,
    Success,
    Cancelled,
    Error(String),
}
struct Active {
    sequence: u64,
    message: String,
    abort: tokio::task::AbortHandle,
    start: Instant,
    stopped: bool,
    snapshot: Option<Entity<EditorState>>,
    #[cfg(feature = "probe")]
    finished: Arc<std::sync::OnceLock<Instant>>,
    #[cfg(feature = "probe")]
    snapshot_at_stop: bool,
}

#[derive(PartialEq, Clone, Copy)]
enum Completion {
    Join,
    BeforeDraw,
}

impl Active {
    // Both callbacks run on the UI thread. Only one can consume this request.
    // A delayed join or frame callback must leave any newer query alone.
    fn take_completed(slot: &mut Option<Self>, sequence: u64, via: Completion) -> Option<Self> {
        slot.take_if(|p| {
            p.sequence == sequence
                && (via == Completion::Join || (p.stopped && p.abort.is_finished()))
        })
    }
}

struct Workbench {
    runtime: tokio::runtime::Runtime,
    session: Arc<Session>,
    engine: usize,
    generation: u64,
    connection: Value,
    host: String,
    url: Entity<InputState>,
    user: Entity<InputState>,
    password: Entity<InputState>,
    basic: bool,
    form: bool,
    busy: bool,
    error: String,
    catalog: Vec<String>,
    search: Entity<InputState>,
    target: String,
    schema: Value,
    schema_error: String,
    filter: Entity<InputState>,
    editor: Entity<EditorState>,
    alternate: String,
    sequence: u64,
    pending: Option<Active>,
    state: Status,
    elapsed: u128,
    grid: grid::Grid,
    layout: Layout,
    #[cfg(feature = "probe")]
    probe: Option<probe::Probe>,
}

fn input(
    value: &'static str,
    hint: &'static str,
    w: &mut Window,
    cx: &mut App,
) -> Entity<InputState> {
    cx.new(|cx| {
        InputState::new(w, cx)
            .default_value(value)
            .placeholder(hint)
    })
}
impl Workbench {
    fn new(w: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = input("", "筛选资源", w, cx);
        let filter = input("", "搜索字段名或类型", w, cx);
        for item in [&search, &filter] {
            cx.subscribe(item, |_, _, _: &InputEvent, cx| cx.notify())
                .detach();
        }
        let url = input(ENDPOINT, "服务地址", w, cx);
        let user = input("", "用户名", w, cx);
        for item in [&url, &user] {
            cx.subscribe_in(item, w, |s, _, ev: &InputEvent, w, cx| {
                if matches!(ev, InputEvent::Change) {
                    s.clear_password(w, cx)
                }
            })
            .detach();
        }
        let editor = cx.new(|cx| {
            EditorState::new(w, cx)
                .language("json")
                .line_number(true)
                .soft_wrap(false)
                .default_value(DSL)
        });
        editor.update(cx, |e, cx| e.focus(w, cx));
        cx.subscribe(&editor, |s, _, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change) && s.pending.is_none() {
                s.reset();
                cx.notify()
            }
        })
        .detach();
        cx.observe_window_appearance(w, |s, w, cx| {
            if s.layout.theme == 0 {
                s.theme(0, w, cx)
            }
        })
        .detach();
        Theme::change(w.appearance(), Some(w), cx);
        Self {
            runtime: tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
                .expect("runtime"),
            session: Arc::default(),
            engine: 0,
            generation: 0,
            connection: Value::Null,
            host: String::new(),
            url,
            user,
            password: cx.new(|cx| InputState::new(w, cx).masked(true).placeholder("密码")),
            basic: false,
            form: true,
            busy: false,
            error: String::new(),
            catalog: vec![],
            search,
            target: String::new(),
            schema: Value::Null,
            schema_error: String::new(),
            filter,
            editor,
            alternate: SOLR.to_string(),
            sequence: 0,
            pending: None,
            state: Status::Idle,
            elapsed: 0,
            grid: grid::Grid::default(),
            layout: Layout::default(),
            #[cfg(feature = "probe")]
            probe: probe::Probe::open(w, cx),
        }
    }
    fn clear_password(&self, w: &mut Window, cx: &mut App) {
        self.password.update(cx, |e, cx| e.set_value("", w, cx))
    }
    fn reset(&mut self) {
        self.grid = grid::Grid::default();
        self.state = Status::Idle;
    }
    fn switch_engine(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy || self.pending.is_some() {
            return;
        }
        let was_solr = self.engine == 2;
        self.engine = (self.engine + 1) % 3;
        self.clear_password(w, cx);
        if was_solr != (self.engine == 2) {
            self.editor.update(cx, |e, cx| {
                let prev = e.value().to_string();
                e.set_value(std::mem::replace(&mut self.alternate, prev), w, cx);
            });
            self.url.update(cx, |u, cx| {
                if matches!(u.value().as_ref(), ENDPOINT | SOLR_ENDPOINT) {
                    u.set_value(if was_solr { ENDPOINT } else { SOLR_ENDPOINT }, w, cx);
                }
            });
        }
        self.reset();
        self.connection = Value::Null;
        self.target.clear();
        self.schema = Value::Null;
        self.schema_error.clear();
        self.catalog.clear();
        self.error.clear();
        self.session = Arc::default();
        self.generation += 1;
        cx.notify()
    }
    fn complete(
        &self,
        job: tokio::task::JoinHandle<Reply>,
        w: &Window,
        cx: &mut Context<Self>,
        done: impl FnOnce(&mut Self, Reply, &mut Window, &mut Context<Self>) + 'static,
    ) {
        cx.spawn_in(w, async move |this, cx| {
            let reply = job.await.unwrap_or(Err(Value::Null));
            let _ = this.update_in(cx, |s, w, cx| {
                done(s, reply, w, cx);
            });
        })
        .detach();
    }
    fn connect(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy || self.pending.is_some() {
            return;
        }
        self.generation += 1;
        self.reset();
        self.connection = Value::Null;
        self.catalog.clear();
        self.target.clear();
        self.error.clear();
        self.schema_error.clear();
        self.schema = Value::Null;
        self.search.update(cx, |e, cx| e.set_value("", w, cx));
        let url = self.url.read(cx).value().trim().to_string();
        let id = format!("window-{}", self.generation);
        let mut cfg = json!({"connectionId":id,"engineType":ENGINES[self.engine],"url":url});
        if self.basic {
            cfg["username"] = self.user.read(cx).value().to_string().into();
            cfg["password"] = self.password.read(cx).value().to_string().into();
        }
        self.clear_password(w, cx);
        self.busy = true;
        let session = self.session.clone();
        self.complete(
            self.runtime.spawn(async move {
                let mut conn = session.connect(&cfg.to_string()).await?;
                let list = session.resources(&id).await?;
                conn["payload"]["resources"] = list["payload"]["resources"].clone();
                Ok(conn)
            }),
            w,
            cx,
            move |s, result, w, cx| {
                s.busy = false;
                match result {
                    Ok(mut data) => {
                        s.connection = data["payload"].take();
                        s.catalog = s.connection["resources"]
                            .take()
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter_map(|v| v.as_str().map(str::to_owned))
                            .collect();
                        s.form = false;
                        s.host = url
                            .split_once("://")
                            .map(|(_, v)| v.split('/').next().unwrap_or_default())
                            .unwrap_or_default()
                            .into();
                        s.search.update(cx, |e, cx| e.focus(w, cx));
                        #[cfg(feature = "probe")]
                        if let Some(probe) = &s.probe {
                            let target = if probe.manual_input {
                                "orders"
                            } else {
                                "sdbp-orders-a"
                            };
                            s.select(target.into(), w, cx);
                        }
                    }
                    Err(v) => {
                        s.error = public_error(&v);
                        s.form = true;
                    }
                }
                cx.notify();
            },
        );
        cx.notify()
    }
    fn select(&mut self, target: String, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy || self.pending.is_some() || !self.catalog.contains(&target) {
            return;
        }
        self.generation += 1;
        let generation = self.generation;
        self.target = target.clone();
        self.schema = Value::Null;
        self.schema_error.clear();
        self.filter.update(cx, |e, cx| e.set_value("", w, cx));
        self.reset();
        self.layout.drawer = false;
        self.editor.update(cx, |e, cx| e.focus(w, cx));
        let session = self.session.clone();
        let id = self.connection["connectionId"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        self.complete(
            self.runtime
                .spawn(async move { session.schema(&id, &target).await }),
            w,
            cx,
            move |s, result, _w, _cx| {
                if generation != s.generation {
                    return;
                }
                match result {
                    Ok(mut v) => s.schema = v["payload"].take(),
                    Err(v) => s.schema_error = public_error(&v),
                }
                #[cfg(feature = "probe")]
                s.on_schema(_w, _cx);
                _cx.notify();
            },
        );
        cx.notify();
    }
    fn fields(&self, cx: &App) -> Vec<&Value> {
        let search = self.filter.read(cx).value().trim().to_lowercase();
        self.schema["fields"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|v| {
                ["name", "type"].iter().any(|k| {
                    v[*k]
                        .as_str()
                        .unwrap_or_default()
                        .to_lowercase()
                        .contains(&search)
                })
            })
            .collect()
    }
    fn insert(&mut self, name: &str, w: &mut Window, cx: &mut Context<Self>) {
        if self.pending.is_some() {
            return;
        }
        self.editor.update(cx, |e, cx| {
            let text = e.value();
            let prefix = &text[..e.selected_range().start];
            e.replace(field_token(prefix, name), w, cx);
            e.focus(w, cx);
        });
        self.reset();
        self.layout.drawer = false;
        cx.notify();
    }
    fn can_run(&self) -> bool {
        !self.busy
            && !self.form
            && !self.target.is_empty()
            && self.pending.is_none()
            && self.connection["capabilities"]["documentQuery"] == true
    }
    fn run(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.can_run() || self.composing(w, cx) {
            return;
        }
        let start = Instant::now();
        self.sequence += 1;
        let sequence = self.sequence;
        let id = self.connection["connectionId"].as_str().unwrap_or_default();
        let submitted = self.editor.read(cx).value();
        let (body, message) = match request(
            id,
            &self.target,
            self.sequence,
            self.engine == 2,
            &submitted,
        ) {
            Ok(pair) => pair,
            Err(e) => {
                self.state = Status::Error(e);
                cx.notify();
                return;
            }
        };
        self.reset();
        self.state = Status::Running;
        let session = self.session.clone();
        #[cfg(feature = "probe")]
        let finished = Arc::new(std::sync::OnceLock::new());
        #[cfg(feature = "probe")]
        let worker = finished.clone();
        let job = self.runtime.spawn(async move {
            let reply = session.query(&body).await;
            #[cfg(feature = "probe")]
            let _ = worker.set(Instant::now());
            reply
        });
        self.pending = Some(Active {
            sequence,
            message,
            abort: job.abort_handle(),
            start,
            stopped: false,
            snapshot: None,
            #[cfg(feature = "probe")]
            finished,
            #[cfg(feature = "probe")]
            snapshot_at_stop: false,
        });
        self.complete(job, w, cx, move |s, result, w, cx| {
            let Some(active) = Active::take_completed(&mut s.pending, sequence, Completion::Join)
            else {
                return;
            };
            s.restore_editor(&active, w, cx);
            s.state = if active.stopped {
                Status::Cancelled
            } else if s.editor.read(cx).value() != submitted {
                Status::Error("查询内容已更改，已忽略旧结果".into())
            } else {
                match result {
                    Ok(mut v)
                        if v["payload"]["requestSeq"] == s.sequence
                            && v["payload"]["connectionId"] == s.connection["connectionId"]
                            && v["payload"]["resourceName"] == s.target =>
                    {
                        s.grid.solr = s.engine == 2;
                        s.grid.set(v["payload"].take());
                        Status::Success
                    }
                    Ok(_) => Status::Error("目标不匹配，已忽略结果".into()),
                    Err(v) => Status::Error(public_error(&v)),
                }
            };
            #[cfg(feature = "probe")]
            s.sample(&active, "join");
            cx.notify();
        });
        // Do not flash an empty grid for a fast reply. The request and Esc
        // take effect immediately. A redraw from any other source also sees
        // Running. A late timer must not invalidate the next request.
        #[cfg(feature = "probe")]
        if std::env::var_os("SDBP_GP_EAGER").is_some() {
            cx.notify();
            return;
        }
        let delay = cx
            .background_executor()
            .timer(std::time::Duration::from_millis(32));
        cx.spawn(async move |this, cx| {
            delay.await;
            let _ = this.update(cx, |s, cx| {
                if s.sequence == sequence && s.pending.as_ref().is_some_and(|a| !a.stopped) {
                    cx.notify();
                }
            });
        })
        .detach();
    }
    fn restore_editor(&mut self, active: &Active, w: &mut Window, cx: &mut Context<Self>) {
        if active
            .snapshot
            .as_ref()
            .is_some_and(|e| e.focus_handle(cx).is_focused(w))
        {
            self.editor.update(cx, |e, cx| e.focus(w, cx));
        }
        self.elapsed = active.start.elapsed().as_millis();
    }
    fn stop(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(pending) = self.pending.as_mut().filter(|a| !a.stopped) {
            pending.start = Instant::now();
            pending.stopped = true;
            #[cfg(feature = "probe")]
            {
                pending.snapshot_at_stop = pending.snapshot.is_some();
            }
            // Stop can precede the transport registering its request. Drop only
            // this task in that race, then wait for completion before enabling Run.
            if !self
                .session
                .cancel(&pending.message)
                .is_ok_and(|v| v["payload"]["cancelled"] == true)
            {
                pending.abort.abort();
            }
            // A paint may already be queued before the executor delivers
            // JoinHandle. Check once before drawing that frame, never spin.
            let sequence = pending.sequence;
            cx.on_next_frame(w, move |s, w, cx| {
                let Some(active) =
                    Active::take_completed(&mut s.pending, sequence, Completion::BeforeDraw)
                else {
                    return;
                };
                s.restore_editor(&active, w, cx);
                s.state = Status::Cancelled;
                #[cfg(feature = "probe")]
                s.sample(&active, "frame");
                cx.notify();
            });
            #[cfg(feature = "probe")]
            if std::env::var_os("SDBP_GP_EAGER").is_some() {
                cx.notify();
            }
        }
    }
    fn theme(&mut self, value: usize, w: &mut Window, cx: &mut Context<Self>) {
        self.layout.theme = value;
        Theme::change(
            match value {
                1 => ThemeMode::Light,
                2 => ThemeMode::Dark,
                _ => w.appearance().into(),
            },
            Some(w),
            cx,
        );
        cx.notify();
    }
}

#[cfg(test)]
mod cancellation;

fn main() {
    #[cfg(feature = "probe")]
    probe::phase("main");
    let platform = gpui_platform::current_platform(false);
    #[cfg(feature = "probe")]
    probe::phase("windows");
    let app = Application::with_platform(platform).with_assets(gpui_kit_assets::Assets);
    #[cfg(feature = "probe")]
    probe::phase("app");
    // Warm Kit 1.1's Windows monospace check, including its fixed fallback
    // sentinel (theme/mono_font.rs), while GPUI attaches the graphics device.
    // The normal synchronous theme check still runs and chooses the font.
    #[cfg(windows)]
    {
        #[cfg(feature = "probe")]
        let warm = std::env::var_os("SDBP_GP_SERIAL_FONTS").is_none();
        #[cfg(not(feature = "probe"))]
        let warm = true;
        if warm {
            let text = app.text_system();
            app.background_executor()
                .spawn(async move {
                    #[cfg(feature = "probe")]
                    probe::phase("fontsBegin");
                    text.prewarm_fonts(&[
                        font("Consolas"),
                        font("gpui-kit-font-that-is-not-installed"),
                        font(".SystemUIFont"),
                    ]);
                    #[cfg(feature = "probe")]
                    probe::phase("fontsEnd");
                })
                .detach();
        }
    }
    app.run(|cx| {
        #[cfg(feature = "probe")]
        probe::phase("platform");
        gpui_component::init(cx);
        #[cfg(feature = "probe")]
        probe::phase("components");
        gpui_component::set_locale("zh-CN");
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit()
            }
        })
        .detach();
        let size = size(px(1366.), px(768.));
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size, cx))),
            window_min_size: Some(gpui::size(px(620.), px(440.))),
            titlebar: Some(TitlebarOptions {
                title: Some("SearchDBPad   ·   GPUI 只读预览".into()),
                ..Default::default()
            }),
            ..Default::default()
        };
        #[cfg(feature = "probe")]
        probe::phase("options");
        let open = cx.open_window(options, |w, cx| {
            #[cfg(feature = "probe")]
            probe::phase("window");
            let view = cx.new(|cx| Workbench::new(w, cx));
            #[cfg(feature = "probe")]
            probe::phase("view");
            cx.new(|cx| Root::new(view, w, cx))
        });
        cx.spawn(async move |cx| {
            if open.await.is_err() {
                cx.update(|cx| cx.quit());
            } else {
                cx.update(|cx| cx.activate(true));
            }
        })
        .detach();
    });
}
