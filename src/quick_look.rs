use super::*;
use anyhow::{Context as _, ensure};

#[cfg(test)]
mod test;

pub(super) fn shortcut(key: &gpui::Keystroke) -> Option<Action> {
    use crate::Action::*;
    if key.modifiers == gpui::Modifiers::control() && key.key == "o" {
        return Some(QuickLook);
    }
    if key.modifiers != gpui::Modifiers::default() {
        return None;
    }
    Some(match key.key.as_str() {
        "escape" => CloseQuick,
        "left" => QuickStep(-1),
        "right" => QuickStep(1),
        "w" => QuickWire,
        "b" => CycleBackdrop,
        "h" => QuickMesh(preview::Visibility::Toggle),
        "s" => QuickMesh(preview::Visibility::Solo),
        "a" => QuickMesh(preview::Visibility::All),
        "r" => QuickReset,
        "f" => QuickFit,
        _ => return None,
    })
}

pub(super) fn supported(path: &Path) -> bool {
    path.is_file()
        && path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("ydd") || ext.eq_ignore_ascii_case("ytd"))
}

pub(super) struct Viewer {
    files: Arc<Vec<PathBuf>>,
    model_slot: Option<usize>,
    index: usize,
    entries: Arc<Vec<(usize, usize, String)>>,
    pub(super) label: String,
    pub(super) view: SharedScene,
    pub(super) camera: [f32; 3],
    pub(super) pan: [f32; 2],
    pub(super) frame: Arc<RenderImage>,
    frame_camera: preview::ViewportCamera,
    drag: Option<Point<Pixels>>,
    pub(super) bounds: Arc<std::sync::Mutex<Bounds<Pixels>>>,
    pub(super) inspected: bool,
    pub(super) target: [usize; 2],
}

fn frame(mut image: image::RgbaImage) -> Arc<RenderImage> {
    for p in image.pixels_mut() {
        p.0.swap(0, 2);
    }
    Arc::new(RenderImage::new(vec![image::Frame::new(image)]))
}

fn render(
    view: &preview::Preview,
    camera: [f32; 3],
    pan: [f32; 2],
    renderer: &mut DesktopRenderer,
    size: [usize; 2],
) -> Arc<RenderImage> {
    let pixels = renderer.render(view, preview::ViewportCamera::new(camera, pan), size);
    frame(
        image::RgbaImage::from_raw(size[0] as u32, size[1] as u32, pixels)
            .expect("Quick preview viewport dimensions"),
    )
}

impl Viewer {
    pub(super) fn step_mesh(&mut self, backwards: bool) {
        let count = self.view.section_count();
        if count == 0 {
            return;
        }
        let next = if !self.inspected {
            if backwards { count - 1 } else { 0 }
        } else {
            (self.view.selected_section + if backwards { count - 1 } else { 1 }) % count
        };
        self.view.selected_section = next;
        self.inspected = true;
    }

    pub(super) fn present(&mut self, image: Arc<RenderImage>, camera: preview::ViewportCamera) {
        self.frame = image;
        self.frame_camera = camera;
    }

    pub(super) fn inspect(&mut self, point: [f32; 2], size: [usize; 2]) -> Option<preview::MeshHit> {
        let hit = self
            .view
            .pick_viewport_mesh(self.frame_camera, size, point)?;
        self.view.select_section(&hit);
        self.inspected = true;
        Some(hit)
    }

    pub(super) fn rotate(&mut self, yaw: f32, pitch: f32, renderer: &mut DesktopRenderer) {
        self.camera[0] += yaw;
        self.camera[1] = (self.camera[1] + pitch).clamp(-1.57, 1.57);
        let image = render(&self.view, self.camera, self.pan, renderer, self.target);
        self.present(image, preview::ViewportCamera::new(self.camera, self.pan));
    }
    pub(super) fn panel(
        &self,
        status: &str,
        backdrop: preview::Backdrop,
        target: Option<[f32; 2]>,
        cx: &mut Context<Studio>,
    ) -> Div {
        use crate::Action::*;
        let btn = |label, action| Studio::button(label, action, false, cx);
        let mut bar = row()
            .flex_wrap()
            .flex_shrink_0()
            .child(btn("Back   Esc", CloseQuick))
            .child(btn("Open files", QuickLook));
        if self.entries.len() > 1 {
            bar = bar
                .child(btn("Previous", QuickStep(-1)))
                .child(format!("{} / {}", self.index + 1, self.entries.len()))
                .child(btn("Next", QuickStep(1)));
        }
        if self.view.has_geometry() {
            bar = bar
                .child(btn("Wireframe   W", QuickWire).accessible_checked(self.view.wireframe))
                .child(btn("Inspect   M", Tool(tools::Tool::MeshPick))
                    .accessible_name("Inspect surface at target, M")
                    .accessible_checked(target.is_some()));
        }
        bar = bar
            .child(btn("Fit   F", QuickFit))
            .child(btn("Reset   R", QuickReset));
        let measured_bounds = self.bounds.clone();
        let selected = self.inspected.then(|| self.view.section_info()).flatten();
        let studio = cx.weak_entity();
        let previous = self.target;
        let area = div()
            .bg(gpui::rgb(backdrop.rgb()))
            .relative()
            .overflow_hidden()
            .flex_1()
            .min_h_0()
            .child(
                canvas(
                    move |bounds, window, _| {
                        *measured_bounds.lock().unwrap() = bounds;
                        if let Some(target) = panel_target(bounds.size, window.scale_factor())
                            && target != previous
                        {
                            let owner = measured_bounds.clone();
                            window.on_next_frame(move |_, cx| {
                                let _ = studio.update(cx, |s, cx| {
                                    if !s.busy && let Some(q) = &mut s.quick
                                        && Arc::ptr_eq(&owner, &q.bounds) && q.target != target
                                    {
                                        q.target = target;
                                        s.camera_dirty = true;
                                        cx.notify();
                                    }
                                });
                            });
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .child(
                img(self.frame.clone())
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .object_fit(ObjectFit::Contain),
            )
            .when_some(target, |d, p| d.child(viewport_overlay::mesh_target(p)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|s, e: &MouseDownEvent, _, _| {
                    if let Some(q) = &mut s.quick {
                        q.drag = Some(e.position);
                    }
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|s, e: &MouseDownEvent, _, _| {
                    if let Some(q) = &mut s.quick {
                        q.drag = Some(e.position);
                    }
                }),
            )
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(|s, e: &MouseDownEvent, _, cx| {
                    s.tools.mesh_cursor = None;
                    s.inspect_surface(e.position);
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(|s, e: &MouseMoveEvent, _, cx| {
                let Some(q) = &mut s.quick else { return };
                if !matches!(
                    e.pressed_button,
                    Some(MouseButton::Left | MouseButton::Right)
                ) {
                    q.drag = None;
                    return;
                }
                if let Some(last) = q.drag.replace(e.position) {
                    let d = e.position - last;
                    if e.pressed_button == Some(MouseButton::Left) && q.view.has_geometry() {
                        q.camera[0] += f32::from(d.x) * 0.01;
                        q.camera[1] = (q.camera[1] + f32::from(d.y) * 0.01).clamp(-1.57, 1.57);
                    } else {
                        let panel = q.bounds.lock().unwrap().size;
                        let side = f32::from(panel.width.min(panel.height)).max(1.);
                        q.pan[0] += f32::from(d.x) / side;
                        q.pan[1] += f32::from(d.y) / side;
                    }
                    s.camera_dirty = true;
                    cx.notify();
                }
            }))
            .on_scroll_wheel(cx.listener(|s, e: &ScrollWheelEvent, _, cx| {
                if let Some(q) = &mut s.quick {
                    let dy = f32::from(e.delta.pixel_delta(px(16.)).y);
                    cx.stop_propagation();
                    let target = wheel_zoom(q.camera[2], dy, 10.);
                    if target == q.camera[2] {
                        return;
                    }
                    q.camera[2] = target;
                    s.camera_dirty = true;
                    cx.notify();
                }
            }));
        col()
            .flex_1()
            .min_h_0()
            .p_4()
            .child(bar)
            .child(
                row()
                    .h(px(38.))
                    .flex_shrink_0()
                    .child(
                        div().flex_1().min_w_0().truncate().child(
                            selected
                                .as_ref()
                                .map_or_else(|| self.label.clone(), |(info, _)| info.clone()),
                        ),
                    )
                    .when_some(selected, |d, (info, hidden)| {
                        d.child(
                            btn(
                                if hidden { "Show H" } else { "Hide H" },
                                QuickMesh(preview::Visibility::Toggle),
                            )
                            .accessible_name(format!("{} mesh {info}, H", if hidden { "Show" } else { "Hide" })),
                        )
                        .child(
                            btn("Solo S", QuickMesh(preview::Visibility::Solo))
                                .accessible_name(format!("Show only mesh {info}, S")),
                        )
                        .child(
                            btn("All A", QuickMesh(preview::Visibility::All))
                                .accessible_name("Show all meshes, A"),
                        )
                    })
                    .child(note(status.to_owned()).truncate().max_w(px(285.))),
            )
            .child(area)
    }
}

impl Studio {
    pub(super) fn open_quick(&mut self, files: Vec<PathBuf>, index: usize) -> Result<()> {
        ensure!(
            self.path.is_none() && !files.is_empty() && files.iter().all(|p| supported(p)),
            "Select a YDD model or YTD dictionary."
        );
        let mut models = files
            .iter()
            .enumerate()
            .filter(|(_, p)| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("ydd")));
        let model_slot = models.next().map(|(slot, _)| slot);
        ensure!(
            models.next().is_none(),
            "Choose one YDD and optional YTD variations."
        );
        let mut entries = Vec::new();
        for (slot, file) in files
            .iter()
            .enumerate()
            .filter(|(_, p)| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("ytd")))
        {
            progress::checkpoint()?;
            let names = texture::TextureEditor::entries(file)?;
            ensure!(!names.is_empty(), "Empty texture dictionary");
            entries.extend(
                names
                    .into_iter()
                    .enumerate()
                    .map(|(entry, name)| (slot, entry, name)),
            );
        }
        self.show_quick(Arc::new(files), model_slot, Arc::new(entries), index)
    }
    fn retire_quick_render(&mut self) {
        // The outgoing camera job may still complete. Its image and retry
        // state belong to the old viewer, even if the next file is identical.
        self.pending_render = PendingRender::default();
        self.camera_dirty = false;
    }

    fn show_quick(
        &mut self,
        files: Arc<Vec<PathBuf>>,
        model_slot: Option<usize>,
        entries: Arc<Vec<(usize, usize, String)>>,
        index: usize,
    ) -> Result<()> {
        let model = model_slot.map(|slot| &files[slot]);
        let mut label = model
            .map(|m| filename(&m.to_string_lossy()))
            .unwrap_or_default();
        let selected = entries.get(index).map(|(slot, entry, name)| {
            let file = &files[*slot];
            if !label.is_empty() {
                label.push_str("  ·  ");
            }
            label.push_str(&format!("{}  ·  {name}", filename(&file.to_string_lossy())));
            (file.as_path(), *entry)
        });
        let previous = self
            .quick
            .as_ref()
            .filter(|q| Arc::ptr_eq(&q.files, &files) || q.files == files);
        let camera = previous.map_or([0., 0., 1.], |q| q.camera);
        let pan = previous.map_or([0.; 2], |q| q.pan);
        let target = self.quick.as_ref().map_or([800; 2], |q| q.target);
        let scene = if let Some(path) = model {
            let mut scene = if let Some((dictionary, entry)) = selected {
                preview::Preview::load_at(path, Some(dictionary), None, entry)?
            } else {
                let (scene, count) = preview::Preview::quick_model(path)?;
                if count > 0 {
                    label.push_str(&format!(
                        "  ·  {count} nearby map{}",
                        if count == 1 { "" } else { "s" }
                    ));
                }
                scene
            };
            ensure!(scene.has_geometry(), "No previewable geometry");
            scene.wireframe = previous.is_some_and(|q| q.view.wireframe);
            scene
        } else {
            let (path, entry) = selected.context("Select a texture entry.")?;
            let pixels = texture::comparison_image(path, entry)?;
            label.push_str(&format!("  ·  {} × {}", pixels.width(), pixels.height()));
            preview::Preview::image_preview(pixels)?
        };
        let frame = render(&scene, camera, pan, &mut self.renderer, target);
        progress::checkpoint()?;
        self.message = if model.is_some() {
            "Drag or Ctrl+Shift+arrows rotate · Right-drag or Ctrl+arrows pan · Tab selects mesh · M inspects surface · +/− zoom · B background"
        } else {
            "Quick preview · Drag or Ctrl+arrows pan · Scroll or +/− zoom · B background"
        }
        .into();
        self.retire_quick_render();
        self.quick = Some(Viewer {
            files,
            model_slot,
            index,
            entries,
            label,
            view: scene.into(),
            frame_camera: preview::ViewportCamera::new(camera, pan),
            camera,
            pan,
            frame,
            drag: None,
            bounds: Default::default(),
            inspected: false,
            target,
        });
        Ok(())
    }
    pub(super) fn quick_action(&mut self, a: Action, defer_camera: bool) -> Result<()> {
        if matches!(a, Action::QuickLook) {
            if let Some(files) = rfd::FileDialog::new()
                .set_title("Choose one YDD and optional YTD files")
                .add_filter("Clothing", &["ydd", "ytd"])
                .pick_files()
            {
                self.open_quick(files, 0)?;
            }
            return Ok(());
        }
        let Some(q) = &mut self.quick else {
            return Ok(());
        };
        match a {
            Action::CloseQuick => {
                self.retire_quick_render();
                self.quick = None;
                self.message.clear();
            }
            Action::QuickStep(step) if q.entries.len() > 1 => {
                let index =
                    (q.index as i64 + step as i64).rem_euclid(q.entries.len() as i64) as usize;
                let files = q.files.clone();
                let model_slot = q.model_slot;
                let entries = q.entries.clone();
                self.show_quick(files, model_slot, entries, index)?;
            }
            Action::QuickMesh(mode) => {
                if !q.view.has_geometry()
                    || (!q.inspected && !matches!(mode, preview::Visibility::All))
                {
                    return Ok(());
                }
                q.view.visibility(mode);
            }
            Action::QuickWire => {
                if !q.view.has_geometry() {
                    return Ok(());
                }
                q.view.wireframe = !q.view.wireframe;
            }
            Action::QuickReset | Action::QuickFit => {
                if matches!(a, Action::QuickReset) {
                    q.camera = [0., 0., 1.];
                } else {
                    q.camera[2] = 1.;
                }
                q.pan = [0.; 2];
            }
            _ => {}
        }
        if matches!(
            a,
            Action::QuickMesh(_) | Action::QuickWire | Action::QuickReset | Action::QuickFit
        ) {
            if defer_camera {
                self.camera_dirty = true;
            } else if let Some(q) = &mut self.quick {
                q.rotate(0., 0., &mut self.renderer);
            }
        }
        Ok(())
    }
}
