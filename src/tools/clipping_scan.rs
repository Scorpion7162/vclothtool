use super::*;
use std::sync::{OnceLock, Weak};
type Report = Result<Vec<preview::ClippingTrack>, String>;
pub(super) struct Scan {
    scene: Weak<preview::Preview>,
    report: Arc<OnceLock<Report>>,
    current: Option<usize>,
    track: usize,
    previous_overlay: bool,
    detailed: bool,
    full: Option<Box<Scan>>,
}

pub(crate) fn refine_phases(i: usize, intervals: usize) -> Vec<Option<f32>> {
    let first = i.saturating_sub(1);
    let last = (i + 1).min(intervals);
    (0..=24)
        .map(|j| Some((first * 24 + j * (last - first)) as f32 / (24 * intervals) as f32))
        .collect()
}

struct SelectedPose {
    layer: Option<usize>,
    partner: Option<usize>,
    phase: f32,
}

impl SelectedPose {
    fn locate(&self, tracks: &[preview::ClippingTrack]) -> Option<(usize, usize)> {
        // Pairs are ranked by peak crossings, which can change at higher resolution.
        let index = tracks.iter().position(|t| (t.layer, t.partner) == (self.layer, self.partner))?;
        let frame = tracks[index].frames.iter().position(|&(p, _)| p == Some(self.phase))?;
        Some((index, frame))
    }
}

impl Scan {
    fn selected_pose(&self) -> Option<SelectedPose> {
        let track = self.report.get()?.as_ref().ok()?.get(self.track)?;
        Some(SelectedPose {
            layer: track.layer,
            partner: track.partner,
            phase: track.frames.get(self.current?)?.0?,
        })
    }

    fn refinement(&self) -> Option<Vec<Option<f32>>> {
        if self.full.is_some() { return None; }
        let frames = &self.report.get()?.as_ref().ok()?.first()?.frames;
        (frames.len() > 1).then_some(())?;
        Some(refine_phases(self.current?, frames.len() - usize::from(self.detailed)))
    }
}

fn next_hit(frames: &[(Option<f32>, usize)], current: Option<usize>, step: i32) -> Option<usize> {
    let mut hits = frames
        .iter()
        .enumerate()
        .filter(|(_, (_, n))| *n > 0)
        .map(|(i, _)| i);
    match step {
        0 => hits.max_by_key(|&i| frames[i].1),
        -1 => hits
            .clone()
            .rfind(|&i| current.is_none_or(|c| i < c))
            .or_else(|| hits.next_back()),
        _ => hits
            .clone()
            .find(|&i| current.is_none_or(|c| i > c))
            .or_else(|| hits.next()),
    }
}

fn sample_label(
    i: usize,
    n: usize,
    phase: Option<f32>,
    duration: Option<f32>,
    count: usize,
) -> String {
    let time = phase
        .zip(duration)
        .map(|(p, d)| format!(" · {:.3} s", p * d))
        .unwrap_or_default();
    format!("{} / {n}{time} · {count} crossing faces", i + 1)
}

impl Studio {
    pub(crate) fn apply_camera_focus(&mut self) {
        let focus = self.tools.garment_focus;
        self.edit_display(|view| view.focus_garment(focus));
    }

    // Selecting a mesh and changing the focus preserve the sampled geometry.
    pub(crate) fn edit_display(&mut self, update: impl FnOnce(&mut preview::Preview)) {
        let keep_scan = self.current_scan().is_some();
        if let Some(view) = &mut self.view {
            update(view);
            if keep_scan && let Some(scan) = &mut self.tools.scan {
                scan.scene = Arc::downgrade(&view.0);
            }
        }
    }

    pub fn tool(&mut self, action: Tool) -> Result<()> {
        use Tool::*;
        if self.tools.scan.is_none() {
            return self.run_tool(action);
        }
        // Arc::make_mut detaches the scan's weak scene pointer even for a
        // display-only edit. Those edits preserve the sampled geometry.
        let display_only = matches!(action,
            Wire | Skeleton | MeshStep(_) | SkinLight(_) | LightNext | Light(_)
            | LightHour(_) | LightHdr | LightClear | HighlightMissing | SurfaceMaps
            | RenderMode(_) | GroundShadow | FitSelection
        ) && self.current_scan().is_some();
        if matches!(action, RootMotion | FaceStep(_) | FaceLoad | FaceClear
            | MeshVisibility(_) | UvTargetStep | Frames | Step(_) | Obj)
        {
            self.clear_scan();
        }
        let result = self.run_tool(action);
        if display_only && let (Some(scan), Some(view)) = (&mut self.tools.scan, &self.view) {
            scan.scene = Arc::downgrade(&view.0);
        } else if self.current_scan().is_none() && self.view.as_ref().is_some_and(|v| v.crossings_framed()) {
            self.clear_scan();
        }
        result
    }

    pub(super) fn current_scan(&self) -> Option<&Scan> {
        let view = self.view.as_ref()?;
        self.tools
            .scan
            .as_ref()
            .filter(|s| s.scene.as_ptr() == Arc::as_ptr(&view.0))
    }
    pub(super) fn restore_timeline(&mut self) -> Result<()> {
        ensure!(self.current_scan().is_some(), "Scan the current garment first");
        let scan = self.tools.scan.as_mut().unwrap();
        let mut full = scan.full.take().context("Already on the full timeline")?;
        full.scene = scan.scene.clone();
        let frame = full.current;
        self.tools.scan = Some(*full);
        self.jump_clipping(0, frame)
    }

    pub(crate) fn start_clipping_scan(&mut self, detailed: bool, refine: bool, cx: &mut Context<Self>) {
        self.tools.motion_panel = true;
        self.tools.view_panel = false;
        cx.notify();
        if self.awaiting_selection_frame || self.view.is_none() {
            self.message = "Wait for a garment to load".into();
            return;
        }
        let selected = self.current_scan()
            .filter(|scan| refine || (detailed && !scan.detailed))
            .and_then(Scan::selected_pose);
        let (phases, full) = if refine {
            let Some(phases) = self.current_scan().and_then(Scan::refinement) else {
                self.message = "Select a pose on the full clipping timeline first".into();
                return;
            };
            (Some(phases), self.tools.scan.take().map(Box::new))
        } else {
            if selected.is_none() || !self.view.as_ref().is_some_and(|v| v.crossings_framed()) {
                self.clear_scan();
            }
            (None, None)
        };
        let selected_pair = selected.as_ref().and_then(|pose| pose.layer.zip(pose.partner));
        self.queue_preview();
        let scene = self.view.as_ref().unwrap().0.clone();
        let report = Arc::new(OnceLock::new());
        let ticket = Arc::downgrade(&report);
        self.tools.scan = Some(Scan {
            scene: Arc::downgrade(&scene),
            report,
            current: phases.as_ref().and_then(|v| v.iter().position(|p| *p == scene.pose_phase)),
            track: 0,
            previous_overlay: self.tools.detect_clipping,
            detailed,
            full,
        });
        let pending = ticket.clone();
        let job = cx.background_spawn(async move {
            let cancelled = || ticket.strong_count() == 0;
            let result = match phases {
                Some(times) => scene.scan_phases(times, selected_pair, cancelled),
                None => scene.scan_intersections(detailed, cancelled),
            }
                .map_err(|e| e.to_string());
            drop(scene);
            if let Some(report) = ticket.upgrade() {
                if std::env::var_os("VCLOTH_PROFILE").is_some() {
                    let totals = result.as_ref().map(|tracks| &tracks[0].frames);
                    eprintln!("clipping scan {totals:?}");
                }
                let _ = report.set(result);
            }
        });
        cx.spawn(async move |this, cx| {
            job.await;
            let _ = this.update(cx, |studio, cx| {
                if let Some(pose) = selected
                    && let Some(scan) = studio.current_scan()
                    && pending.as_ptr() == Arc::as_ptr(&scan.report)
                    && let Some(Ok(tracks)) = scan.report.get()
                    && let Some((index, frame)) = pose.locate(tracks)
                {
                    studio.tools.scan.as_mut().unwrap().track = index;
                    let _ = studio.jump_clipping(0, Some(frame));
                }
                cx.notify()
            });
        })
        .detach();
    }
    pub(crate) fn clear_scan(&mut self) {
        if self.current_scan().is_some_and(|s| s.current.is_some())
            || self.view.as_ref().is_some_and(|v| v.crossings_framed())
        {
            let camera = self.viewport_camera();
            let previous = self.tools.scan.as_ref().map_or(self.tools.detect_clipping, |s| s.previous_overlay);
            let view = self.view.as_mut().unwrap();
            view.clear_crossing_frame(camera);
            view.highlight_intersections = previous;
            view.clipping_focus = None;
            self.queue_preview();
        }
        self.tools.scan = None;
    }

    pub(super) fn frame_crossings(&mut self) -> Result<()> {
        let scan = self.current_scan().context("Scan the current garment first")?;
        let frame = scan.current.context("Select an affected pose first")?;
        let Some(Ok(tracks)) = scan.report.get() else {
            anyhow::bail!("No scan results available")
        };
        ensure!(tracks[scan.track].frames[frame].1 > 0, "No crossings in this pose");
        let camera = self.viewport_camera();
        let view = self.view.as_mut().unwrap();
        let result = view.frame_crossings(camera);
        self.tools.scan.as_mut().unwrap().scene = Arc::downgrade(&view.0);
        result?;
        self.queue_preview();
        Ok(())
    }
    pub(super) fn change_clipping_layer(&mut self, step: i32) -> Result<()> {
        let scan = self
            .current_scan()
            .context("Scan the current garment first")?;
        let Some(Ok(tracks)) = scan.report.get() else {
            anyhow::bail!("No scan results available")
        };
        ensure!(tracks.len() > 2, "Only one garment in this scan");
        let split = tracks.partition_point(|track| track.partner.is_none());
        let next = if step == 0 {
            ensure!(split < tracks.len(), "No garment pairs with crossings in this scan");
            if scan.track < split { split } else { 0 }
        } else {
            let (start, len) = if scan.track < split { (0, split) } else { (split, tracks.len() - split) };
            start + ((scan.track - start) as i32 + step).rem_euclid(len as i32) as usize
        };
        // Keep the same pose across layers, including layers with no crossings.
        let frame = scan
            .current
            .unwrap_or_else(|| next_hit(&tracks[next].frames, None, 0).unwrap_or(0));
        self.tools.scan.as_mut().unwrap().track = next;
        self.jump_clipping(0, Some(frame))
    }

    pub(super) fn jump_clipping(&mut self, step: i32, selected: Option<usize>) -> Result<()> {
        ensure!(
            !self.awaiting_selection_frame && self.current_scan().is_some(),
            "Scan the current garment first"
        );
        let scan = self.tools.scan.as_mut().unwrap();
        let Some(Ok(tracks)) = scan.report.get() else {
            anyhow::bail!("No scan results available")
        };
        let frames = &tracks[scan.track].frames;
        let frame = match selected {
            Some(i) => i,
            None => {
                next_hit(frames, scan.current, step).context("No crossings in sampled poses")?
            }
        };
        let &(phase, count) = frames.get(frame).context("Invalid clipping sample")?;
        let v = self.view.as_mut().unwrap();
        self.tools.phase = phase;
        v.pose_phase = phase;
        v.highlight_intersections = true;
        let track = &tracks[scan.track];
        v.clipping_focus = track.layer.map(|i| (i, track.partner));
        if let Some(b) = track.partner
            && std::env::var_os("VCLOTH_PROFILE").is_some()
        {
            eprintln!("clipping pair {} {b}", track.layer.unwrap());
        }
        scan.scene = Arc::downgrade(&v.0);
        scan.current = Some(frame);
        self.tools.motion_panel = true;
        if std::env::var_os("VCLOTH_PROFILE").is_some() {
            eprintln!("clipping jump {frame} faces={count}");
        }
        self.queue_preview();
        Ok(())
    }
    pub(super) fn scan_controls(&self, cx: &Context<Self>) -> Div {
        use Tool::*;
        let btn = |label, a| Self::button(label, Action::Tool(a), false, cx);
        let mut controls = col().gap_1();
        let duration = self
            .view
            .as_ref()
            .and_then(|v| v.animation.as_ref())
            .map(|clip| clip.duration());
        let target = if self.tools.between_garments {
            "Between garments"
        } else {
            "Against body"
        };
        controls = controls.child(
            row()
                .items_center()
                .gap_1()
                .child(note("Check"))
                .child(btn(target, BetweenGarments))
                .child(Self::button(
                    if self.tools.auto_clipping { "Auto-check on" } else { "Auto-check" },
                    Action::AutoClipping, false, cx,
                )),
        );
        let Some(scan) = self.current_scan() else {
            return controls.child(
                row()
                    .flex_wrap()
                    .gap_1()
                    .child(btn("Scan clipping", ScanClipping(false)))
                    .when(duration.is_some(), |d| {
                        d.child(btn("Detailed scan", ScanClipping(true)))
                    })
                    .child(btn(
                        if self.tools.detect_clipping {
                            "Hide intersections"
                        } else {
                            "Highlight intersections"
                        },
                        DetectClipping,
                    )),
            );
        };
        let Some(result) = scan.report.get() else {
            return controls.child(
                row()
                    .child(note(if scan.full.is_some() {
                        "Refining pose…"
                    } else if scan.detailed {
                        "Checking detailed poses…"
                    } else {
                        "Checking intersections…"
                    }))
                    .child(btn("Cancel", if scan.full.is_some() { FullTimeline } else { ClearScan })),
            );
        };
        let mut actions = row().flex_wrap().gap_1();
        if scan.full.is_some() {
            actions = actions.child(btn("Full timeline", FullTimeline));
        } else if scan.current.is_some() && duration.is_some() {
            actions = actions.child(btn("Refine pose", RefineClipping));
        }
        let summary = match result {
            Err(e) => e.clone(),
            Ok(tracks) => {
                let track = &tracks[scan.track];
                let frames = &track.frames;
                if tracks.len() > 2 {
                    let names = &self.view.as_ref().unwrap().clipping_names;
                    let name = |i: usize| names.get(i).cloned().unwrap_or_else(|| format!("Layer {}", i + 1));
                    let split = tracks.partition_point(|t| t.partner.is_none());
                    let label = match (track.layer, track.partner) {
                        (Some(a), Some(b)) => format!("{} / {}   {} ↔ {}", scan.track - split + 1,
                            tracks.len() - split, name(a), name(b)),
                        (Some(a), None) => name(a),
                        _ => "All garments".to_string(),
                    };
                    let hint = SharedString::from(label.clone());
                    controls = controls.child(
                        row()
                            .items_center()
                            .gap_1()
                            .when(split < tracks.len(), |d| d.child(btn(
                                if track.partner.is_some() { "Layers" } else { "Pairs" }, ClippingPairs)))
                            .child(btn("‹", ClippingLayer(-1)))
                            .child(
                                div()
                                    .id("clipping-layer")
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_xs()
                                    .child(label)
                                    .tooltip(move |_, cx| {
                                        cx.new(|_| ButtonHint(hint.clone())).into()
                                    }),
                            )
                            .child(btn("›", ClippingLayer(1))),
                    );
                }
                let hits = frames.iter().filter(|(_, n)| *n > 0).count();
                if hits > 0 {
                    actions = actions.child(btn("Worst", ClippingStep(0)));
                    if hits > 1 || scan.current.is_some_and(|i| frames[i].1 == 0) {
                        actions = actions
                            .child(btn("Prev", ClippingStep(-1)))
                            .child(btn("Next", ClippingStep(1)));
                    }
                    if scan.current.is_some_and(|i| frames[i].1 > 0) {
                        actions = actions.child(btn("Frame crossings", FrameCrossings));
                    }
                }
                if frames.len() > 1 {
                    let max = frames.iter().map(|(_, n)| *n).max().unwrap_or(0).max(1);
                    let columns = if frames.len() == 24 {
                        24
                    } else {
                        frames.len().div_ceil(frames.len().div_ceil(26))
                    };
                    for (line, chunk) in frames.chunks(columns).enumerate() {
                        let mut strip = div().w_full().flex().items_end().h(px(18.));
                        for (j, &(phase, count)) in chunk.iter().enumerate() {
                            let i = line * columns + j;
                            let hint = SharedString::from(sample_label(
                                i,
                                frames.len(),
                                phase,
                                duration,
                                count,
                            ));
                            let colour = if count == 0 {
                                ui::BG_CONTROL_HOVER
                            } else {
                                ui::WARNING_TEXT
                            };
                            let height = if count == 0 {
                                2.
                            } else {
                                4. + 10. * count as f32 / max as f32
                            };
                            strip = strip.child(
                                div()
                                    .id(("clipping-sample", i))
                                    .accessible_name(hint.clone())
                                    .h_full()
                                    .w(relative(1. / columns as f32))
                                    .px(px(1.))
                                    .flex()
                                    .items_end()
                                    .cursor_pointer()
                                    .border_b_2()
                                    .border_color(rgb(if scan.current == Some(i) {
                                        ui::ACCENT_BORDER
                                    } else {
                                        ui::BG_PANEL
                                    }))
                                    .hover(|d| d.bg(rgb(ui::BG_CONTROL)))
                                    .tooltip(move |_, cx| {
                                        cx.new(|_| ButtonHint(hint.clone())).into()
                                    })
                                    .child(div().w_full().h(px(height)).bg(rgb(colour)))
                                    .on_click(cx.listener(move |s, _, _, cx| {
                                        s.act(Action::Tool(ClippingSample(i)), cx)
                                    })),
                            );
                        }
                        controls = controls.child(strip);
                    }
                    if !scan.detailed {
                        actions = actions.child(btn("Detailed scan", ScanClipping(true)));
                    }
                }
                if let Some(i) = scan.current {
                    let (phase, count) = frames[i];
                    sample_label(i, frames.len(), phase, duration, count)
                } else {
                    format!("Clipping in {hits} of {} samples", frames.len())
                }
            }
        };
        controls
            .child(note(summary))
            .child(actions.child(btn("Clear", ClearScan)))
    }
}

#[cfg(test)]
mod tests {
    use super::next_hit;
    #[test]
    fn detailed_scan_keeps_clean_pose_and_pair_after_reranking() {
        let selected = super::SelectedPose { layer: Some(1), partner: Some(3), phase: 7. / 24. };
        for n in (24..=240).step_by(24) {
            let track = |partner| super::preview::ClippingTrack {
                layer: Some(1),
                partner,
                frames: (0..=n).map(|i| (Some(i as f32 / n as f32), 0)).collect(),
            };
            let tracks = [track(None), track(Some(2)), track(Some(3))];
            assert_eq!(selected.locate(&tracks), Some((2, 7 * n / 24)));
            assert_eq!(selected.locate(&tracks[..2]), None);
        }
    }

    #[test]
    fn refinement_includes_selection_and_stays_inside_clip() {
        for n in (24..=240).step_by(24) {
            for i in 0..=n {
                let times = super::refine_phases(i, n);
                assert_eq!(times.len(), 25);
                assert!(times.contains(&Some(i as f32 / n as f32)));
                assert!(times.windows(2).all(|w| w[0] < w[1]));
                assert!(times[0] >= Some(0.) && times[24] <= Some(1.));
            }
        }
    }
    #[test]
    fn stepping_from_clean_and_affected_samples_wraps() {
        let frames = [0, 2, 0, 4, 0].map(|n| (None, n));
        for (current, back, next) in [
            (None, 3, 1),
            (Some(2), 1, 3),
            (Some(1), 3, 3),
            (Some(3), 1, 1),
            (Some(4), 3, 1),
        ] {
            assert_eq!(next_hit(&frames, current, 0), Some(3));
            assert_eq!(next_hit(&frames, current, -1), Some(back));
            assert_eq!(next_hit(&frames, current, 1), Some(next));
        }
        assert_eq!(next_hit(&[(None, 0)], None, 1), None);
    }
}
