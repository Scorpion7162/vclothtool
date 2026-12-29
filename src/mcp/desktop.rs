//! Only authenticated HTTP workers get a sender for their own Studio window.
use super::*;
use crate::{Action, Studio, import_scan::Job, preview, progress, tools::Tool};
use gpui::Context as Ui;
use std::{
    cell::OnceCell,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::Duration,
};

pub(crate) type Connection = async_channel::Sender<Request>;
thread_local! {
    static CONNECTION: OnceCell<Connection> = const { OnceCell::new() };
}

pub(crate) fn bind(sender: Connection) {
    CONNECTION.with(|slot| assert!(slot.set(sender).is_ok()));
}

pub(super) fn connected() -> bool {
    CONNECTION.with(|slot| slot.get().is_some_and(|s| !s.is_closed()))
}

const PANELS: [&str; 6] = [
    "garment", "outfit", "issues", "textures", "project", "batch",
];

pub(super) fn tools() -> Vec<Value> {
    let index = json!({"type":"integer","minimum":0});
    let flag = json!({"type":"boolean"});
    let path = json!({"type":"string","minLength":1});
    let edge = json!({"type":"integer","minimum":128,"maximum":2048,"default":512});
    let mut control = tool(
        "control_desktop",
        "Control the live window. open uses project, snapshot writes unsaved work to a new .vcloth destination. undo/redo require expected_project and expected_revision from desktop_state. view combines zero-based tab, selection, marks, panel and camera options. Returns updated state.",
        false,
        json!({
            "action":{"type":"string","enum":["open","snapshot","undo","redo","view","check","dismiss_settings"]},
            "project":path,"destination":path,"expected_project":path,"expected_revision":index,
            "tab":index,"item":index,"texture":index,
            "marked":{"type":"array","uniqueItems":true,"maxItems":4096,"items":index,"description":"Replace marks. Empty clears."},
            "panel":{"type":"string","enum":PANELS},
            "camera":{"type":"array","minItems":3,"maxItems":3,"items":{"type":"number"},"description":"Yaw and pitch in radians, zoom 0.1–8."},
            "pan":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"number","minimum":-4,"maximum":4}},
            "garment_focus":flag,"wire":flag,"expanded":flag,"transparent":flag,
            "backdrop":{"type":"string","enum":["studio","gray","white","black"]},
            "render_mode":{"type":"string","enum":["Lit","Unlit","Clay","Normals","Checker"]},
            "turntable":flag,"floor":flag
        }),
        &["action"],
    );
    control["annotations"]["destructiveHint"] = json!(true);
    vec![
        tool(
            "desktop_state",
            "Inspect live tabs, unsaved changes, selection, camera and availability. Optional diagnostics and paged marked rows.",
            true,
            json!({
                "diagnostics":flag, "offset":index, "limit":{"type":"integer","minimum":1,"maximum":500,"default":50}
            }),
            &[],
        ),
        tool(
            "preview_desktop",
            "Render the current live scene and camera as a CPU PNG, including unsaved changes. Omits UI overlays. Wait for loading=false.",
            true,
            json!({
                "width":edge, "height":edge, "transparent":flag
            }),
            &[],
        ),
        control,
    ]
}

enum Command {
    State {
        diagnostics: bool,
        offset: usize,
        limit: usize,
    },
    Preview,
    Open(PathBuf),
    Snapshot(PathBuf),
    History(Action),
    View(View),
    Check,
    DismissSettings,
}

#[derive(serde::Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct View {
    tab: Option<usize>,
    item: Option<usize>,
    texture: Option<usize>,
    marked: Option<Vec<usize>>,
    panel: Option<String>,
    camera: Option<[f32; 3]>,
    pan: Option<[f32; 2]>,
    garment_focus: Option<bool>,
    wire: Option<bool>,
    expanded: Option<bool>,
    transparent: Option<bool>,
    render_mode: Option<preview::RenderMode>,
    backdrop: Option<preview::Backdrop>,
    turntable: Option<bool>,
    floor: Option<bool>,
}

struct Target {
    project: Option<PathBuf>,
    revision: Option<u64>,
}

impl Target {
    fn check(&self, s: &Studio) -> Result<()> {
        ensure!(
            self.project
                .as_ref()
                .is_none_or(|p| Some(p) == s.path.as_ref()),
            "Desktop project changed. Refresh desktop_state."
        );
        ensure!(
            self.revision.is_none_or(|r| r == s.draft_revision),
            "Desktop revision changed. Refresh desktop_state."
        );
        Ok(())
    }
}

fn parse(name: &str, args: &Value) -> Result<(Command, Target)> {
    let target = Target {
        project: args["expected_project"].as_str().map(PathBuf::from),
        revision: args["expected_revision"].as_u64(),
    };
    let cmd = match name {
        "desktop_state" => {
            let (offset, limit) = page_args(args, 50, 500)?;
            Command::State {
                diagnostics: args["diagnostics"] == true,
                offset: offset as usize,
                limit: limit as usize,
            }
        }
        "preview_desktop" => Command::Preview,
        "control_desktop" => {
            let mut fields = args
                .as_object()
                .context("Expected desktop arguments")?
                .clone();
            fields.remove("action");
            fields.remove("expected_project");
            fields.remove("expected_revision");
            let cmd = match args["action"].as_str() {
                Some("open" | "snapshot") => {
                    let open = args["action"] == "open";
                    let key = if open { "project" } else { "destination" };
                    let path = fields
                        .remove(key)
                        .with_context(|| format!("Missing {key}"))?;
                    let path = PathBuf::from(
                        path.as_str()
                            .filter(|p| !p.trim().is_empty())
                            .context("Choose a .vcloth path")?,
                    );
                    if open {
                        Command::Open(path)
                    } else {
                        Command::Snapshot(path)
                    }
                }
                Some("view") => {
                    ensure!(!fields.is_empty(), "Provide a view option.");
                    let view: View = serde::Deserialize::deserialize(Value::Object(fields))?;
                    return Ok((Command::View(view), target));
                }
                Some("undo" | "redo") => {
                    ensure!(
                        target.project.is_some() && target.revision.is_some(),
                        "Pass expected_project and expected_revision from desktop_state."
                    );
                    Command::History(if args["action"] == "undo" {
                        Action::Undo
                    } else {
                        Action::Redo
                    })
                }
                Some("check") => Command::Check,
                Some("dismiss_settings") => Command::DismissSettings,
                _ => anyhow::bail!("Unknown desktop action."),
            };
            ensure!(
                fields.is_empty(),
                "Unexpected argument for this action: {}",
                fields.keys().next().unwrap()
            );
            cmd
        }
        _ => anyhow::bail!("Unknown desktop tool."),
    };
    Ok((cmd, target))
}

enum Reply {
    State(Value),
    Scene(
        Arc<Preview>,
        preview::ViewportCamera,
        bool,
        preview::Backdrop,
    ),
}

enum Outcome {
    Worker(Action),
    Immediate(Reply),
}

pub(crate) struct Request {
    command: Command,
    target: Target,
    pub(crate) cancel: progress::Cancellation,
    pub(crate) progress: Option<progress::Progress>,
    claimed: Arc<AtomicBool>,
    reply: mpsc::Sender<Result<Reply>>,
}

pub(super) fn call(name: &str, args: &Value) -> Result<Value> {
    let connection = CONNECTION
        .with(|slot| slot.get().cloned())
        .context("Connect to the Studio HTTP server.")?;
    let (command, target) = parse(name, args)?;
    let cancel = progress::Cancellation::current().unwrap_or_default();
    let claimed = Arc::new(AtomicBool::new(false));
    let (reply, result) = mpsc::channel();
    connection
        .try_send(Request {
            command,
            target,
            cancel,
            progress: progress::current(),
            claimed: claimed.clone(),
            reply,
        })
        .map_err(|_| {
            anyhow::anyhow!("Studio stopped or is busy. Retry after checking desktop_state.")
        })?;
    let response = match result.recv_timeout(Duration::from_secs(15)) {
        Ok(reply) => reply,
        Err(mpsc::RecvTimeoutError::Timeout) => {
            // Only time out a queued request. Large copies and loads may take longer.
            ensure!(
                claimed.swap(true, Ordering::AcqRel),
                "Studio did not respond in time. Request cancelled."
            );
            result
                .recv()
                .context("Studio closed while finishing the request.")?
        }
        Err(_) => anyhow::bail!("Studio closed before responding."),
    }?;
    match response {
        Reply::State(state) => text_content(&state),
        Reply::Scene(scene, camera, transparent, backdrop) => {
            let size = ["width", "height"].map(|key| args[key].as_u64().unwrap_or(512) as u32);
            let stage = tempfile::tempdir()?;
            let file = stage.path().join("view.png");
            scene.save_with_background(
                &file,
                camera,
                size,
                args["transparent"].as_bool().unwrap_or(transparent),
                backdrop,
            )?;
            png_content(&file)
        }
    }
}

impl Studio {
    pub(crate) fn toggle_mcp(&mut self, cx: &mut Ui<Self>) -> Result<()> {
        if self.server.take().is_some() {
            self.message = "MCP stopped.".into();
            return Ok(());
        }
        let (send, receive) = async_channel::bounded::<Request>(8);
        let server = crate::mcp_http::LocalServer::start_with_desktop(send)?;
        self.message = format!(
            "MCP listening at {}. Trusted clients can control this window.",
            server.endpoint()
        );
        self.server = Some(server);
        cx.spawn(async move |this, cx| {
            while let Ok(request) = receive.recv().await {
                if receive.is_closed() || this.update(cx, |s, cx| request.dispatch(s, cx)).is_err()
                {
                    break;
                }
            }
        })
        .detach();
        Ok(())
    }
}

fn available(s: &mut Studio) -> bool {
    Job::editor_available(s)
        && Job::overlay_clear(s)
        && s.import_job.strong_count() == 0
        && !s.tools.makeup_dirty
        && s.tools.inline_edit().is_none()
        && s.tools.size_draft.is_none()
        && !s.tools.reviewing_duplicates()
        && !s.fit.open
}

fn state(s: &mut Studio, offset: usize, limit: usize, diagnostics: bool) -> Value {
    if s.busy {
        return json!({"busy":true,"available":false,"operation":s.message,"progress":s.diagnostic});
    }
    let available = available(s);
    let tabs = s.documents().enumerate().filter_map(|(i, tab)| {
        let project = tab.path.as_ref()?.to_string_lossy();
        Some(json!({"tab":i,"project":project,"dirty":tab.dirty,"items":tab.p.items.len(),"revision":tab.draft_revision}))
    }).collect::<Vec<_>>();
    let marks = s
        .tools
        .selected
        .iter()
        .skip(offset)
        .take(limit)
        .copied()
        .collect::<Vec<_>>();
    let end = offset.saturating_add(marks.len());
    let item = s.p.items.get(s.index);
    let mut result = json!({
        "busy":false,"available":available,"settings_open":s.settings_modal,
        "tabs":tabs,"tab":s.path.as_ref().map(|_| s.active),"project":s.path.as_ref().map(|p|p.to_string_lossy()),
        "dirty":s.dirty,"revision":s.draft_revision,
        "can_undo":s.undo.last().is_some_and(|e| e.snapshot().is_some()),
        "can_redo":s.redo.last().is_some_and(|e| e.snapshot().is_some()),
        "item":item.map(|_|s.index),"model":item.map(|i|&i.model),
        "texture":item.filter(|i| s.texture < i.textures.len()).map(|_|s.texture),
        "textures":item.map_or(0,|i| i.textures.len()),
        "marked":marks,"marked_count":s.tools.selected.len(),"next_offset":(end<s.tools.selected.len()).then_some(end),
        "panel":PANELS.get(s.tools.page as usize),"loading":s.pending_selection.is_some(),
        "camera":s.camera,"pan":s.pan,"garment_focus":s.tools.garment_focus,
        "wire":s.tools.wire,"turntable":s.turntable.is_some(),"floor":s.floor,
        "backdrop":s.renderer.backdrop,"render_mode":s.tools.render_mode,
        "expanded":s.expanded,"transparent":s.transparent,"checking":s.tools.check_job.is_some()
    });
    if diagnostics {
        result["diagnostics"] = s.diagnostics();
    }
    if !s.diagnostic.is_empty() {
        result["diagnostic"] = json!(s.diagnostic);
    }
    result
}

impl Request {
    fn dispatch(self, s: &mut Studio, cx: &mut Ui<Studio>) {
        if self.claimed.swap(true, Ordering::AcqRel) {
            return;
        }
        let result = progress::with_cancellation(Some(self.cancel.clone()), || self.prepare(s, cx));
        match result {
            Ok(Outcome::Worker(action)) => s.spawn_native_request(action, cx, Some(self)),
            Ok(Outcome::Immediate(reply)) => {
                let _ = self.reply.send(Ok(reply));
            }
            Err(error) => {
                let _ = self.reply.send(Err(error));
            }
        }
    }

    fn prepare(&self, s: &mut Studio, cx: &mut Ui<Studio>) -> Result<Outcome> {
        progress::checkpoint()?;
        match &self.command {
            Command::State {
                diagnostics,
                offset,
                limit,
            } => {
                return Ok(Outcome::Immediate(Reply::State(state(
                    s,
                    *offset,
                    *limit,
                    *diagnostics,
                ))));
            }
            Command::Preview => {
                ensure!(
                    !s.busy && s.pending_selection.is_none(),
                    "Wait until Studio has loaded the selection."
                );
                let view = s
                    .view
                    .as_ref()
                    .context("No preview available. Select a garment.")?;
                return Ok(Outcome::Immediate(Reply::Scene(
                    view.0.clone(),
                    s.viewport_camera(),
                    s.transparent,
                    s.renderer.backdrop,
                )));
            }
            _ => {}
        }
        ensure!(!s.busy, "Studio is busy.");
        self.target.check(s)?;
        if !matches!(self.command, Command::DismissSettings) {
            ensure!(
                available(s),
                "Finish the active edit, scan or dialog in Studio first. Use dismiss_settings for Settings."
            );
        }
        match &self.command {
            Command::Open(_) => return Ok(Outcome::Worker(Action::Open)),
            Command::Snapshot(_) => {
                ensure!(s.path.is_some(), "Open a project first.");
                return Ok(Outcome::Worker(Action::SnapshotProject));
            }
            Command::History(action) => {
                let stack = if matches!(action, Action::Undo) {
                    &s.undo
                } else {
                    &s.redo
                };
                ensure!(
                    stack.last().is_some_and(|e| e.snapshot().is_some()),
                    "No project edit here. Saved look edits require Studio."
                );
                return Ok(Outcome::Worker(*action));
            }
            Command::DismissSettings => {
                ensure!(s.settings_modal, "Settings are already closed.");
                progress::begin_commit()?;
                s.settings_modal = false;
            }
            Command::Check => {
                ensure!(s.path.is_some(), "Open a project first.");
                progress::begin_commit()?;
                s.act(Action::Tool(Tool::Check), cx);
            }
            Command::View(view) => view.apply(s, cx)?,
            _ => unreachable!(),
        }
        cx.notify();
        Ok(Outcome::Immediate(Reply::State(state(s, 0, 50, false))))
    }

    pub(crate) fn run(&self, s: &mut Studio) -> Result<()> {
        progress::checkpoint()?;
        match &self.command {
            Command::Open(path) => s.open_document(path.clone(), None, false),
            Command::Snapshot(path) => s.save_copy(path.clone(), false),
            Command::History(action) => {
                progress::begin_commit()?;
                s.run(*action)
            }
            _ => unreachable!(),
        }
    }

    pub(crate) fn complete(self, s: &mut Studio, succeeded: bool) {
        let result = if succeeded {
            let mut data = state(s, 0, 50, false);
            if let Command::Snapshot(path) = self.command {
                data["snapshot"] = json!(path);
            }
            Ok(Reply::State(data))
        } else {
            Err(anyhow::anyhow!("{}", s.message))
        };
        let _ = self.reply.send(result);
    }
}

impl View {
    fn apply(&self, s: &mut Studio, cx: &mut Ui<Studio>) -> Result<()> {
        // Validate the entire target tab before changing the active document.
        let tab = self.tab.unwrap_or(s.active);
        ensure!(tab <= s.tabs.len(), "Tab out of range.");
        let active = s.active;
        let target = if tab == active {
            &mut *s
        } else {
            &mut s.tabs[tab - usize::from(tab > active)]
        };
        ensure!(
            target.path.is_some() && available(target),
            "Open an available project first."
        );
        let panel = self
            .panel
            .as_ref()
            .map(|p| {
                PANELS
                    .iter()
                    .position(|&v| v == p)
                    .context("Unknown desktop panel.")
            })
            .transpose()?;
        let items = &target.p.items;
        let item = self.item.unwrap_or(target.index);
        ensure!(
            self.item.is_none() || item < items.len(),
            "Item out of range."
        );
        if let Some(texture) = self.texture {
            ensure!(
                items.get(item).is_some_and(|i| texture < i.textures.len()),
                "Texture out of range."
            );
        }
        if let Some(marks) = &self.marked {
            ensure!(
                marks.iter().all(|&i| i < items.len()),
                "Marked item out of range."
            );
        }
        let camera = project::SavedCamera {
            angles_zoom: self.camera.unwrap_or(target.camera),
            pan: self.pan.unwrap_or(target.pan),
            garment_focus: self.garment_focus.unwrap_or(target.tools.garment_focus),
        };
        camera.validate()?;
        let zoom_changes_detail =
            target.zoom_changes_detail(Action::WheelZoom(camera.angles_zoom[2]));
        let reload = self.item.is_some()
            || self.texture.is_some()
            || self.marked.is_some()
            || zoom_changes_detail;
        if self.turntable == Some(true) || self.floor == Some(true) {
            ensure!(
                !reload && target.view.as_ref().is_some_and(|v| v.has_geometry()),
                "Load the garment first, then enable the grid or turntable."
            );
        }
        progress::begin_commit()?;
        s.switch_tab(tab);
        if let Some(panel) = panel {
            s.tool(Tool::Page(panel as u8))?;
        }
        if let Some(marks) = &self.marked {
            s.tools.clear_marks();
            for &row in marks {
                s.tools.toggle_mark(row);
            }
        }
        if reload || self.camera.is_some() || self.turntable == Some(false) {
            s.turntable = None;
        }
        if reload {
            s.tools.playing = None;
            s.tools.comparing = false;
        }
        if let Some(item) = self.item {
            s.run_action(Action::Select(item), true)?;
        }
        if let Some(texture) = self.texture {
            s.run_action(Action::PickTexture(texture), true)?;
        }
        if let Some(value) = self.expanded {
            s.expanded = value;
        }
        if let Some(value) = self.transparent {
            s.transparent = value;
        }
        if let Some(value) = self.backdrop {
            s.renderer.backdrop = value;
        }
        if let Some(value) = self.wire {
            s.tools.wire = value;
        }
        if let Some(value) = self.render_mode {
            s.tools.render_mode = value;
        }
        if let Some(value) = self.camera {
            s.camera = value;
        }
        if let Some(value) = self.pan {
            s.pan = value;
        }
        if let Some(value) = self.garment_focus {
            s.tools.garment_focus = value;
            s.apply_camera_focus();
        }
        if self.floor.is_some_and(|v| v != s.floor) {
            if self.floor == Some(true) {
                s.run(Action::Floor)?;
            } else {
                s.floor = false;
                s.pinned_floor = None;
                s.clearance_mm = None;
            }
        }
        if self.marked.is_some()
            || zoom_changes_detail
            || (s.pending_selection.is_some()
                && (self.wire.is_some()
                    || self.render_mode.is_some()
                    || self.garment_focus.is_some()))
        {
            s.load_preview(true);
        } else if self.wire.is_some() || self.render_mode.is_some() {
            s.edit_display(|v| {
                if let Some(value) = self.render_mode {
                    v.mode = value;
                }
                if let Some(value) = self.wire {
                    v.wireframe = value;
                }
            });
        }
        s.submit_selection(cx);
        s.queue_preview();
        if self.turntable == Some(true) && s.turntable.is_none() {
            s.run(Action::Turntable)?;
            s.start_motion(cx);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transport_isolated_catalog_and_scene_handoff() -> Result<()> {
        assert!(!connected());
        assert!(lookup("control_desktop").is_err());
        let (send, receive) = async_channel::bounded::<Request>(1);
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("test.obj");
        std::fs::write(&file, "v -1 0 -1\nv 1 0 -1\nv 0 0 1\nf 1 2 3\n")?;
        let scene = Arc::new(Preview::load(&file, None)?);
        std::thread::scope(|scope| -> Result<()> {
            let client = scope.spawn(move || -> Result<()> {
                bind(send);
                assert!(connected());
                for name in ["desktop_state", "preview_desktop", "control_desktop"] {
                    let (schema, _) = lookup(name)?;
                    assert_eq!(
                        schema["annotations"]["readOnlyHint"],
                        name != "control_desktop"
                    );
                }
                let call = |name: &str, args: Value| {
                    crate::mcp::call(&json!({"name":name, "arguments":args}))
                };
                assert!(call("desktop_state", json!({"offset":-1})).is_err());
                assert!(call("preview_desktop", json!({"height":3000})).is_err());
                for args in [
                    json!({"action":"view"}),
                    json!({"action":"undo"}),
                    json!({"action":"view","marked":[1,1]}),
                    json!({"action":"open","project":"x","item":0}),
                    json!({"action":"view","pan":[0,5]}),
                    json!({"action":"snapshot","destination":" "}),
                    json!({"action":"check","tab":0}),
                ] {
                    assert!(call("control_desktop", args.clone()).is_err(), "{args}");
                }
                let state = call("desktop_state", json!({"limit":2,"offset":3}))?;
                assert_eq!(state["text"], r#"{"tab":2}"#);
                let png = call("preview_desktop", json!({"width":160,"height":128}))?;
                let data = STANDARD.decode(png["data"].as_str().unwrap())?;
                let image = image::load_from_memory(&data)?;
                assert_eq!((image.width(), image.height()), (160, 128));
                assert!(!connected());
                assert!(lookup("desktop_state").is_err());
                Ok(())
            });
            let request = receive.recv_blocking()?;
            assert!(matches!(
                request.command,
                Command::State {
                    limit: 2,
                    offset: 3,
                    ..
                }
            ));
            request
                .reply
                .send(Ok(Reply::State(json!({"tab":2}))))
                .unwrap();
            let request = receive.recv_blocking()?;
            assert!(matches!(request.command, Command::Preview));
            receive.close();
            request
                .reply
                .send(Ok(Reply::Scene(
                    scene,
                    preview::ViewportCamera::new([0., 0., 1.], [0., 0.]),
                    true,
                    preview::Backdrop::Studio,
                )))
                .unwrap();
            client.join().unwrap()
        })
    }

    #[cfg(all(feature = "ui-tests", debug_assertions))]
    #[gpui::test]
    fn live_view_validates_before_switching_and_skips_revoked_requests(
        cx: &mut gpui::TestAppContext,
    ) {
        use gpui::AppContext;
        let editor = cx.new(|cx| Studio::blank(cx.focus_handle()));
        let dir = tempfile::tempdir().unwrap();
        let model = dir.path().join("tee.obj");
        std::fs::write(&model, "v -1 0 -1\nv 1 0 -1\nv 0 0 1\nf 1 2 3\n").unwrap();
        let texture = dir.path().join("tee.png");
        image::RgbaImage::new(2, 2).save(&texture).unwrap();
        editor.update(cx, |s, cx| {
            s.path = Some(dir.path().join("sample.vcloth"));
            s.tools.hide_default_ped = true;
            s.p.items = vec![crate::pack::Item {
                model:model.display().to_string(), gender:"male".into(), slot:"jbib".into(),
                textures:vec![texture.display().to_string();2],..Default::default()
            };3];
            let invalid = View { item: Some(1), texture:Some(2), marked:Some(vec![0]), ..Default::default() };
            assert!(invalid.apply(s,cx).is_err());
            assert_eq!(s.index,0);
            assert!(s.tools.selected.is_empty());
            let action = json!({"action":"view","item":1,"texture":1,"marked":[0,2],"render_mode":"Clay","wire":true,"backdrop":"gray","transparent":false,"expanded":true});
            for superseded in [true, false] {
                let (command,target) = parse("control_desktop",&action).unwrap();
                let (reply,result) = mpsc::channel();
                let request = Request{command,target,reply,cancel:Default::default(),progress:None,claimed:Arc::new(AtomicBool::new(superseded))};
                if !superseded { request.cancel.cancel(); }
                request.dispatch(s,cx);
                assert!(!matches!(result.try_recv(),Ok(Ok(_))));
                assert_eq!(s.index,0);
            }
            let (Command::View(view), _) = parse("control_desktop",&action).unwrap() else {panic!()};
            view.apply(s,cx).unwrap();
            let data = state(s,0,1,false);
            assert_eq!(data["item"],1);
            assert_eq!(data["texture"],1);
            assert_eq!(data["marked"],json!([0]));
            assert_eq!(data["next_offset"],1);
            assert_eq!(state(s,1,1,false)["marked"],json!([2]));
            assert_eq!(data["render_mode"],"Clay");
            assert_eq!(data["backdrop"],"gray");
            assert!(!s.transparent && s.expanded && !s.dirty);
            s.view = Some(Preview::load(&model,None).unwrap().into());
            for enabled in [true,false] {
                View {turntable:Some(enabled),floor:Some(enabled),..Default::default()}.apply(s,cx).unwrap();
                assert_eq!(s.turntable.is_some(),enabled);
                assert_eq!(s.floor,enabled);
            }
        });
    }

    #[cfg(all(feature = "ui-tests", debug_assertions))]
    #[gpui::test]
    fn live_workflow_keeps_original_and_guards_stale_edits(cx: &mut gpui::TestAppContext) {
        let (editor, cx) = cx.add_window_view(|_, cx| Studio::blank(cx.focus_handle()));
        let dir = tempfile::tempdir().unwrap();
        let original = dir.path().join("original.vcloth");
        let second = dir.path().join("second.vcloth");
        let snapshot = dir.path().join("snapshot.vcloth");
        project::create_new(&second, &Default::default()).unwrap();
        editor.update(cx, |s, cx| {
            s.set_project(original.clone(), true).unwrap();
            s.run(Action::ToggleDraftAutosave).unwrap();
            s.act(Action::Mcp, cx);
            assert!(s.server.is_some());
            s.settings_modal = true;
        });
        let mut rpc = |name: &str, args: Value| -> Result<Value> {
            let (command, target) = parse(name, &args)?;
            let (reply, result) = mpsc::channel();
            let request = Request {
                command,
                target,
                cancel: Default::default(),
                progress: None,
                claimed: Default::default(),
                reply,
            };
            editor.update(cx, |s, cx| request.dispatch(s, cx));
            cx.run_until_parked();
            let Reply::State(state) = result.try_recv().unwrap()? else {
                panic!()
            };
            Ok(state)
        };
        let state = rpc("desktop_state", json!({"diagnostics":true})).unwrap();
        assert_eq!(state["diagnostics"]["project"]["unsaved"], true);
        assert_eq!(state["available"], false);
        let mut control = |args| rpc("control_desktop", args);
        assert!(control(json!({"action":"open","project":second})).is_err());
        control(json!({"action":"dismiss_settings"})).unwrap();
        let state = control(json!({"action":"snapshot","destination":snapshot})).unwrap();
        assert_eq!(state["snapshot"], json!(snapshot));
        assert!(project::open(&snapshot).unwrap().disable_draft_autosave);
        assert!(!project::open(&original).unwrap().disable_draft_autosave);
        assert!(control(json!({"action":"snapshot","destination":snapshot})).is_err());
        let state = control(json!({"action":"open","project":second})).unwrap();
        assert_eq!(state["tab"], 1);
        assert!(control(json!({"action":"view","tab":0,"item":100})).is_err());
        assert!(control(json!({"action":"view","tab":0,"camera":[0.,0.,0.]})).is_err());
        let state = control(json!({"action":"view","expected_project":second,"tab":0,"panel":"batch","wire":true,"camera":[1.,0.,2.],"pan":[0.25,0.]})).unwrap();
        assert_eq!(state["project"], json!(original));
        assert_eq!(state["camera"], json!([1., 0., 2.]));
        assert_eq!(state["panel"], "batch");
        assert_eq!(state["wire"], true);
        let undo = json!({"action":"undo","expected_project":original,"expected_revision":state["revision"]});
        let state = control(undo.clone()).unwrap();
        assert_eq!(state["can_redo"], true);
        assert!(control(undo).is_err());
        let state = control(json!({"action":"redo","expected_project":original,"expected_revision":state["revision"]})).unwrap();
        assert_eq!(state["can_redo"], false);
        control(json!({"action":"check"})).unwrap();
        assert!(
            control(json!({"action":"open","project":dir.path().join("missing.vcloth")})).is_err()
        );
        editor.update(cx, |s, cx| {
            assert_eq!(s.path.as_ref(), Some(&original));
            assert!(s.dirty && s.p.disable_draft_autosave);
            s.act(Action::Mcp, cx);
            assert!(s.server.is_none());
        });
    }
}
