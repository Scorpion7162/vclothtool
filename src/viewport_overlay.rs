use super::*;

// Composite behind the transparent viewport. Sharing the same small texture
// avoids GPU readback or walking the output pixels during direct presentation.
pub(super) fn shadow(projection: preview::GroundShadow) -> impl IntoElement {
    div()
        .absolute()
        .inset_0()
        .children(projection.patches.into_iter().flatten().map(shadow_patch))
}

fn shadow_patch([x, y, rx, ry, opacity]: [f32; 5]) -> impl IntoElement {
    static MASK: std::sync::OnceLock<Arc<RenderImage>> = std::sync::OnceLock::new();
    let mask = MASK.get_or_init(|| {
        let data = image::RgbaImage::from_fn(192, 192, |u, v| {
            let dx = (u as f32 - 95.5) / 96.;
            let dy = (v as f32 - 95.5) / 96.;
            let weight = (1. - dx * dx - dy * dy).max(0.);
            image::Rgba([0, 0, 0, (weight * weight * 175.) as u8])
        });
        Arc::new(RenderImage::new(vec![image::Frame::new(data)]))
    });
    img(mask.clone())
        .opacity(opacity)
        .absolute()
        .left(relative(x - rx))
        .top(relative(y - ry))
        .w(relative(2. * rx))
        .h(relative(2. * ry))
        .object_fit(ObjectFit::Fill)
}

fn split_position(offset: f32, width: f32) -> f32 {
    if width > 0. && offset.is_finite() {
        (offset / width).clamp(0.01, 0.99)
    } else {
        0.5
    }
}

#[derive(Clone, Copy, PartialEq)]
struct PinView {
    camera: preview::ViewportCamera,
    size: [usize; 2],
    floor: bool,
    base: Option<f32>,
}

pub(super) struct LinkedPin {
    scene: Arc<preview::Preview>,
    displayed: Option<PinView>,
    pending: PendingRender,
}

// Freeze both displayed frames before opening the file picker. Editing the
// project while the PNG is encoded must not change either side of the export.
pub(super) struct ComparisonPng {
    live: Arc<RenderImage>,
    reference: Arc<RenderImage>,
    wipe: Option<f32>,
    backdrop: u32,
    shadow: Option<preview::GroundShadow>,
}

impl ComparisonPng {
    fn rgba(frame: &RenderImage) -> Result<image::RgbaImage> {
        use anyhow::Context as _;
        let size = frame.size(0);
        let mut bytes = frame
            .as_bytes(0)
            .context("Pause playback and pin the reference again.")?
            .to_vec();
        for pixel in bytes.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
        }
        image::RgbaImage::from_raw(size.width.0 as u32, size.height.0 as u32, bytes)
            .context("Invalid comparison image.")
    }

    pub(super) fn save(self, path: &Path) -> Result<()> {
        use anyhow::Context as _;
        use image::{Rgba, RgbaImage, imageops};
        let live = Self::rgba(&self.live)?;
        let (w, h) = live.dimensions();
        let reference = Self::rgba(&self.reference)?;
        let (rw, rh) = reference.dimensions();
        anyhow::ensure!(
            w > 0 && h > 0 && rw > 0 && rh > 0,
            "Empty comparison image."
        );
        let scale = (w as f64 / rw as f64).min(h as f64 / rh as f64);
        let fit = |n: u32, max| ((n as f64 * scale).round() as u32).clamp(1, max);
        let reference = imageops::resize(
            &reference,
            fit(rw, w),
            fit(rh, h),
            imageops::FilterType::Triangle,
        );
        let [_, r, g, b] = self.backdrop.to_be_bytes();
        let background = Rgba([r, g, b, 255]);
        let mut left = RgbaImage::from_pixel(w, h, background);
        imageops::overlay(
            &mut left,
            &reference,
            i64::from((w - reference.width()) / 2),
            i64::from((h - reference.height()) / 2),
        );
        let offset = if self.wipe.is_some() { 0 } else { w };
        let mut output = RgbaImage::from_pixel(w + offset, h, background);
        if let Some(shadow) = self.shadow {
            for [x, y, rx, ry, opacity] in shadow.patches.into_iter().flatten() {
                let (x, y) = (x * w as f32, y * h as f32);
                let (rx, ry) = (rx * w as f32, ry * h as f32);
                for j in (y - ry) as u32..((y + ry).ceil() as u32).min(h) {
                    for i in (x - rx) as u32..((x + rx).ceil() as u32).min(w) {
                        let dx = (i as f32 + 0.5 - x) / rx;
                        let dy = (j as f32 + 0.5 - y) / ry;
                        let gain = 1. - opacity * (1. - dx * dx - dy * dy).max(0.).powi(2);
                        for c in &mut output.get_pixel_mut(offset + i, j).0[..3] {
                            *c = (f32::from(*c) * gain).round() as u8;
                        }
                    }
                }
            }
        }
        imageops::overlay(&mut output, &live, i64::from(offset), 0);
        // Clip the full-size reference after fitting it. Transparent pixels
        // and letterboxing on the left must hide the live image underneath.
        let cut = self
            .wipe
            .map_or(w, |x| (x.clamp(0., 1.) * w as f32).round() as u32);
        imageops::replace(&mut output, &*imageops::crop_imm(&left, 0, 0, cut, h), 0, 0);
        let mut file =
            tempfile::NamedTempFile::new_in(path.parent().context("Missing destination folder")?)?;
        output.write_to(file.as_file_mut(), image::ImageFormat::Png)?;
        file.persist_noclobber(path)
            .context("Could not save comparison. Choose a new filename.")?;
        Ok(())
    }
}

impl LinkedPin {
    pub(super) fn new(scene: Arc<preview::Preview>) -> Self {
        Self {
            scene,
            displayed: None,
            pending: PendingRender::default(),
        }
    }
}

impl Studio {
    pub(super) fn comparison_png(&self) -> Result<ComparisonPng> {
        use anyhow::{Context as _, ensure};
        let t = &self.tools;
        ensure!(
            !t.comparing && (t.side_by_side || t.wipe.is_some()),
            "Open Side by side or Wipe first."
        );
        ensure!(
            t.playing.is_none() && self.turntable.is_none(),
            "Pause playback before saving the comparison."
        );
        let view = self
            .pin_view()
            .context("Wait for the live view to finish drawing.")?;
        if let Some(pin) = &t.linked_pin {
            ensure!(
                pin.displayed == Some(view) && !pin.pending.active(),
                "Wait for the linked reference to finish drawing."
            );
        }
        let reference = if t.wipe.is_some() {
            &t.pinned
        } else {
            &t.pinned_fit
        };
        Ok(ComparisonPng {
            live: self.frame.clone().context("Load a garment first.")?,
            reference: reference.clone().context("Pin a reference first.")?,
            wipe: t.wipe,
            backdrop: self.renderer.backdrop.rgb(),
            shadow: t
                .shadow_projection
                .filter(|_| t.ground_shadow && !self.floor && t.wipe.is_none()),
        })
    }

    fn pin_view(&self) -> Option<PinView> {
        if self.busy
            || self.quick.is_some()
            || self.tools.playing.is_some()
            || self.turntable.is_some()
            || self.awaiting_selection_frame
            || self.pending_render.active()
            || self.settle.active()
            || self.camera_dirty
            || self.preview_dirty
            || self.frame_camera != self.viewport_camera()
            || !(self.tools.side_by_side || self.tools.wipe.is_some() || self.tools.comparing)
        {
            return None;
        }
        let size = self.frame.as_ref()?.size(0);
        Some(PinView {
            camera: self.frame_camera,
            size: [size.width.0 as usize, size.height.0 as usize],
            floor: self.floor,
            base: self.pinned_floor,
        })
    }

    // Keep the orbit and playback fast paths single-scene. Only a settled view needs a second render.
    pub(super) fn refresh_linked_pin(&mut self, cx: &mut Context<Self>) {
        if self.tools.linked_pin.is_none() {
            return;
        }
        let Some(view) = self.pin_view() else {
            return;
        };
        let pin = self.tools.linked_pin.as_mut().unwrap();
        if pin.displayed == Some(view) || pin.pending.active() {
            return;
        }
        let scene = pin.scene.clone();
        let ticket = pin.pending.begin();
        let mut renderer = self.renderer.clone();
        let job = cx.background_spawn(async move {
            let [w, h] = view.size;
            let mut pixels = renderer.render(&scene, view.camera, view.size);
            if view.floor {
                scene.draw_floor(view.camera, view.size, &mut pixels, view.base);
            }
            for p in pixels.as_chunks_mut::<4>().0 {
                p.swap(0, 2);
            }
            image::RgbaImage::from_raw(w as u32, h as u32, pixels)
                .map(|buf| Arc::new(RenderImage::new(vec![image::Frame::new(buf)])))
        });
        cx.spawn(async move |this, cx| {
            let image = job.await;
            let _ = this.update(cx, |s, cx| {
                let current = s.pin_view();
                let Some(pin) = s.tools.linked_pin.as_mut() else {
                    return;
                };
                if !pin.pending.finish(&ticket) {
                    return;
                }
                if current == Some(view) {
                    if let Some(frame) = image {
                        pin.displayed = Some(view);
                        s.tools.pinned_fit = Some(frame.clone());
                        s.tools.pinned = Some(frame);
                    } else {
                        s.tools.linked_pin = None;
                        s.message =
                            "Unable to refresh the 3D reference. Kept the last image.".into();
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn compare_game_capture(&mut self, path: &Path) -> Result<()> {
        use anyhow::{Context as _, ensure};
        use image::{ImageFormat, ImageReader};
        let reader = ImageReader::open(path)?.with_guessed_format()?;
        ensure!(
            matches!(
                reader.format(),
                Some(ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP)
            ),
            "Choose a PNG, JPEG or WebP screenshot."
        );
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(8192);
        limits.max_image_height = Some(8192);
        limits.max_alloc = Some(128 * 1024 * 1024);
        let mut reader = reader;
        reader.limits(limits);
        let image=reader.decode().context("Could not open screenshot. Choose an image up to 8192 pixels per side and 128 MiB decoded.")?;
        let (w, h) = (image.width(), image.height());
        ensure!(
            w > 0 && h > 0 && u64::from(w) * u64::from(h) <= 32 * 1024 * 1024,
            "Screenshot exceeds 32 megapixels."
        );
        let mut pixels = if w.max(h) > 4096 {
            image.thumbnail(4096, 4096)
        } else {
            image
        }
        .into_rgba8();
        for pixel in pixels.pixels_mut() {
            pixel.0.swap(0, 2);
        }
        let frame = Arc::new(RenderImage::new(vec![image::Frame::new(pixels)]));
        self.tool(tools::Tool::Light(preview::lighting::LightingPreset::Game))?;
        let t = &mut self.tools;
        t.pinned_label = format!(
            "{} · {w} × {h}",
            path.file_name().unwrap_or_default().to_string_lossy()
        );
        t.linked_pin = None;
        t.pinned_fit = Some(frame.clone());
        t.pinned = Some(frame);
        t.comparing = false;
        t.dragging_wipe = false;
        t.wipe = None;
        t.side_by_side = true;
        t.view_panel = false;
        self.message = "Game screenshot pinned. Adjust the live camera or use Wipe in View.".into();
        Ok(())
    }

    pub(super) fn move_wipe(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        if event.pressed_button != Some(MouseButton::Left) || self.tools.wipe.is_none() {
            self.tools.dragging_wipe = false;
            return;
        }
        let bounds = *self.tools.bounds.lock().unwrap();
        self.tools.wipe = Some(split_position(
            f32::from(event.position.x - bounds.origin.x),
            f32::from(bounds.size.width),
        ));
        cx.notify();
    }

    pub(super) fn wipe_overlay(
        &self,
        x: f32,
        pinned: Arc<RenderImage>,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        // The captured image must always span the entire viewport even as its
        // clip narrows. Hide the live subject behind transparent pinned pixels.
        div()
            .absolute()
            .inset_0()
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .h_full()
                    .w(relative(x))
                    .overflow_hidden()
                    .bg(rgb(self.renderer.backdrop.rgb()))
                    .child(
                        img(pinned)
                            .absolute()
                            .top_0()
                            .left_0()
                            .h_full()
                            .w(relative(x.recip()))
                            .object_fit(ObjectFit::Contain),
                    ),
            )
            .child(
                div()
                    .absolute()
                    .top_0()
                    .h_full()
                    .left(relative(x))
                    .ml(px(-7.))
                    .w(px(14.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_col_resize()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|s, _, _, cx| {
                            s.orbit = None;
                            s.tools.dragging_wipe = true;
                            cx.stop_propagation();
                        }),
                    )
                    .child(div().h_full().w(px(1.)).bg(rgba(0xffffffbc)))
                    .child(
                        div()
                            .absolute()
                            .rounded_sm()
                            .bg(rgb(0xeeeeee))
                            .w(px(9.))
                            .h(px(28.)),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::split_position;

    #[test]
    fn comparison_png_preserves_channels_fit_and_wipe_positions() -> anyhow::Result<()> {
        use image::{Rgba, RgbaImage};
        use std::sync::Arc;
        let dir = tempfile::tempdir()?;
        let frame = |img| Arc::new(gpui::RenderImage::new(vec![image::Frame::new(img)]));
        let live = frame(RgbaImage::from_pixel(8, 4, Rgba([7, 15, 41, 255])));
        let left = frame(RgbaImage::from_pixel(2, 2, Rgba([34, 47, 201, 255])));
        let capture = |wipe, reference| super::ComparisonPng {
            live: live.clone(),
            reference,
            wipe,
            backdrop: 0x112233,
            shadow: None,
        };
        let dest = dir.path().join("comparison.png");
        capture(None, left.clone()).save(&dest)?;
        let result = image::open(&dest)?.to_rgba8();
        assert_eq!(result.dimensions(), (16, 4));
        assert_eq!(result[(1, 0)].0, [17, 34, 51, 255]);
        assert_eq!(result[(2, 0)].0, [201, 47, 34, 255]);
        assert_eq!(result[(5, 3)].0, [201, 47, 34, 255]);
        assert_eq!(result[(6, 3)].0, [17, 34, 51, 255]);
        assert_eq!(result[(8, 0)].0, [41, 15, 7, 255]);
        let original = std::fs::read(&dest)?;
        assert!(capture(Some(0.75), left.clone()).save(&dest).is_err());
        assert_eq!(std::fs::read(&dest)?, original);
        for (cut, x) in [(2, 0.25), (6, 0.75)] {
            let path = dir.path().join(format!("wipe-{cut}.png"));
            capture(Some(x), left.clone()).save(&path)?;
            let wipe = image::open(path)?.to_rgba8();
            assert_eq!(wipe.dimensions(), (8, 4));
            for (i, j, pixel) in wipe.enumerate_pixels() {
                assert_eq!(pixel, &result[(if i < cut { i } else { 8 + i }, j)]);
            }
        }
        Ok(())
    }

    #[cfg(feature = "ui-tests")]
    #[gpui::test]
    fn comparison_png_requires_settled_frames_and_freezes_the_selected_mode(
        cx: &mut gpui::TestAppContext,
    ) {
        use crate::{Studio, pack, preview, tools::Tool};
        use std::sync::Arc;
        cx.update(|cx| {
            let mut studio = Studio::blank(cx.focus_handle());
            studio.p.items.push(pack::Item::default());
            studio.panel_render_size = [120, 120];
            studio.view = Some(preview::viewport_triangle().into());
            studio.draw();
            assert!(studio.comparison_png().is_err());
            studio.tool(Tool::SideBySide).unwrap();
            studio.tools.playing = Some(std::time::Instant::now());
            assert!(studio.comparison_png().is_err());
            studio.tools.playing = None;
            let split = studio.comparison_png().unwrap();
            assert!(Arc::ptr_eq(
                &split.reference,
                studio.tools.pinned_fit.as_ref().unwrap()
            ));
            studio.tool(Tool::Wipe).unwrap();
            studio.tools.wipe = Some(0.25);
            let wipe = studio.comparison_png().unwrap();
            assert!(Arc::ptr_eq(
                &wipe.reference,
                studio.tools.pinned.as_ref().unwrap()
            ));
            studio.tool(Tool::ClearPin).unwrap();
            assert_eq!(wipe.wipe, Some(0.25));
            assert_eq!(split.wipe, None);
            studio.tool(Tool::PinScene).unwrap();
            assert!(studio.comparison_png().is_err());
        });
    }

    #[cfg(feature = "ui-tests")]
    #[gpui::test]
    fn game_capture_keeps_real_pixels_and_prior_pin_on_failure(cx: &mut gpui::TestAppContext) {
        use crate::{Studio, pack, preview, tools};
        use std::sync::Arc;
        cx.update(|cx| {
            let root = tempfile::tempdir().unwrap();
            let path = root.path().join("capture.png");
            let mut s = Studio::blank(cx.focus_handle());
            s.p.items.push(pack::Item::default());
            s.view = Some(preview::viewport_triangle().into());
            let before = s.camera;
            let img = image::RgbaImage::from_pixel(128, 64, image::Rgba([19, 33, 200, 255]));
            img.save(&path).unwrap();
            s.compare_game_capture(&path).unwrap();
            assert_eq!(s.camera, before);
            assert!(!s.dirty && s.tools.side_by_side);
            assert_eq!(
                s.view.as_ref().unwrap().lighting.preset,
                preview::lighting::LightingPreset::Game
            );
            let frame = s.tools.pinned.clone().unwrap();
            assert_eq!(&frame.as_bytes(0).unwrap()[..4], &[200, 33, 19, 255]);
            assert_eq!(s.tools.pinned_label, "capture.png · 128 × 64");
            s.tool(tools::Tool::Wipe).unwrap();
            assert_eq!(s.tools.wipe, Some(0.5));
            std::fs::write(&path, b"broken").unwrap();
            assert!(s.compare_game_capture(&path).is_err());
            assert!(Arc::ptr_eq(&frame, s.tools.pinned.as_ref().unwrap()));
            assert_eq!(s.tools.wipe, Some(0.5));
        });
    }

    #[cfg(feature = "ui-tests")]
    #[gpui::test]
    fn camera_bookmarks_wipe_and_auto_budget_work_together(cx: &mut gpui::TestAppContext) {
        use crate::{Action, Studio, pack, preview, tools::Tool};
        cx.update(|cx| {
            let mut studio = Studio::blank(cx.focus_handle());
            let scratch = tempfile::tempdir().unwrap();
            studio.path = Some(scratch.path().join("view.vcloth"));
            studio.p.items.push(pack::Item::default());
            studio.panel_render_size = [120, 120];
            let mut view = preview::viewport_triangle();
            view.append(preview::viewport_triangle()).unwrap();
            studio.view = Some(view.into());
            studio.run(Action::FitView).unwrap();
            studio.run(Action::CameraSlot(2)).unwrap();
            studio.run(Action::SaveCamera).unwrap();
            assert!(studio.p.detail_views[1].unwrap().garment_focus);
            studio.run(Action::Reset).unwrap();
            assert!(!studio.tools.garment_focus);
            studio.run(Action::RecallCamera).unwrap();
            assert!(studio.tools.garment_focus);
            studio.tool(Tool::GroundShadow).unwrap();
            studio.draw();
            assert!(studio.tools.shadow_projection.is_some());
            studio.tool(Tool::Wipe).unwrap();
            assert_eq!(studio.tools.wipe, Some(0.5));
            studio.tool(Tool::SideBySide).unwrap();
            assert!(studio.tools.side_by_side && studio.tools.wipe.is_none());
            studio.tool(Tool::ClearPin).unwrap();
            assert!(studio.tools.pinned.is_none());
            studio.renderer.cpu_only = false;
            studio.renderer.budget_mib = 1024;
            studio.renderer.auto_budget = false;
            studio.run(Action::GpuBudget).unwrap();
            assert!(studio.renderer.auto_budget);
            studio.run(Action::GpuBudget).unwrap();
            assert!(!studio.renderer.auto_budget);
            assert_eq!(studio.renderer.budget_mib, 128);
        });
    }

    #[test]
    fn wipe_keeps_grip_reachable_and_pinned_image_full_size() {
        for (offset, expected) in [(-10., 0.01), (20., 0.2), (85., 0.85), (110., 0.99)] {
            let x = split_position(offset, 100.);
            assert_eq!(x, expected);
            assert!((x * x.recip() - 1.).abs() < 1e-6);
        }
        assert_eq!(split_position(10., 0.), 0.5);
    }
}
