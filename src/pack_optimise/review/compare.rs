use super::*;
use ::image::{
    RgbaImage,
    imageops::{FilterType, resize},
};
use std::{path::Path, sync::Arc};

pub(super) struct Comparison {
    request: Arc<()>,
    position: usize,
    split: f32,
    difference: bool,
    frames: Option<[Arc<RenderImage>; 3]>,
    error: Option<String>,
}

fn decode(path: &Path, index: usize, digest: [u8; 32]) -> anyhow::Result<RgbaImage> {
    let name = path
        .to_str()
        .ok_or_else(|| anyhow::anyhow!("Invalid texture path"))?;
    anyhow::ensure!(
        crate::audit::digest(name)? == digest,
        "File changed. Run optimisation again."
    );
    let pixels = crate::texture::comparison_image(path, index)?;
    anyhow::ensure!(
        crate::audit::digest(name)? == digest,
        "File changed during preview."
    );
    Ok(pixels)
}

fn frame(mut pixels: RgbaImage) -> Arc<RenderImage> {
    for pixel in pixels.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Arc::new(RenderImage::new(vec![::image::Frame::new(pixels)]))
}

// Different source dimensions only allow a comparison at a common display size.
fn heat(a: &RgbaImage, b: &RgbaImage) -> RgbaImage {
    RgbaImage::from_fn(a.width(), a.height(), |x, y| {
        let a = a.get_pixel(x, y);
        let b = b.get_pixel(x, y);
        let delta = (0..4)
            .map(|c| a[c].abs_diff(b[c]))
            .max()
            .unwrap()
            .saturating_mul(4);
        ::image::Rgba([delta, delta, delta, 255])
    })
}

fn comparison_maps(before: RgbaImage, after: RgbaImage) -> [RgbaImage; 3] {
    // Measure equal-size maps before filtering so neighbouring changes cannot cancel.
    let native = crate::texture::difference(&before, &after);
    let scale = (before.width().max(before.height()) as f32 / 1024.).max(1.);
    let w = ((before.width() as f32 / scale).round() as u32).max(1);
    let h = ((before.height() as f32 / scale).round() as u32).max(1);
    let preview = |image: RgbaImage| {
        if image.dimensions() == (w, h) {
            image
        } else {
            resize(&image, w, h, FilterType::Triangle)
        }
    };
    let before = preview(before);
    let after = preview(after);
    let difference = native.map_or_else(|| heat(&before, &after), |(_, map)| map);
    [before, after, difference]
}

impl Review {
    pub(crate) fn comparison_images(&self) -> Option<&[Arc<RenderImage>; 3]> {
        self.comparison.as_ref()?.frames.as_ref()
    }

    pub(crate) fn comparing_maps(&self) -> bool {
        self.comparison.is_some()
    }

    pub(super) fn compare(&mut self, position: usize, cx: &mut Context<Studio>) {
        if self.tab != 0 || position >= self.count() {
            return;
        }
        let (file_index, index) = self.maps[self.index(position)];
        let file = &self.report.files[file_index];
        let (Some(copy), Some(staged)) = (file.copy.as_ref(), file.staged_digest) else {
            return;
        };
        let source = PathBuf::from(&file.source);
        let original = file.original_digest;
        let output = self.stage.path().join(copy);
        let request = Arc::new(());
        let split = self.comparison.as_ref().map_or(0.5, |c| c.split);
        let difference = self.comparison.as_ref().is_some_and(|c| c.difference);
        self.searching = false;
        self.jump = None;
        self.page = position / ROWS;
        self.comparison = Some(Comparison {
            request: request.clone(),
            position,
            split,
            difference,
            frames: None,
            error: None,
        });
        cx.spawn(async move |this, cx| {
            let worker = Arc::downgrade(&request);
            drop(request);
            let ticket = worker.clone();
            let result = cx
                .background_spawn(async move {
                    if worker.strong_count() == 0 {
                        anyhow::bail!("Preview closed");
                    }
                    let before = decode(&source, index, original)?;
                    if worker.strong_count() == 0 {
                        anyhow::bail!("Preview closed");
                    }
                    let after = decode(&output, index, staged)?;
                    Ok::<_, anyhow::Error>(comparison_maps(before, after).map(frame))
                })
                .await;
            let _ = this.update(cx, |s, cx| {
                let Some(c) = s.pack_review.as_mut().and_then(|r| r.comparison.as_mut()) else {
                    return;
                };
                if !ticket.ptr_eq(&Arc::downgrade(&c.request)) {
                    return;
                }
                match result {
                    Ok(images) => c.frames = Some(images),
                    Err(e) => c.error = Some(format!("Preview unavailable. {e:#}")),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(crate) fn preview_first_map(&mut self, cx: &mut Context<Studio>) -> bool {
        if self.tab != 0 || self.searching || self.jump.is_some() || self.count() == 0 {
            return false;
        }
        self.compare(self.page * ROWS, cx);
        true
    }

    pub(crate) fn comparison_key(&mut self, key: &str, cx: &mut Context<Studio>) {
        let Some(c) = &mut self.comparison else {
            return;
        };
        let pos = c.position;
        match key {
            "escape" => self.comparison = None,
            "left" if pos > 0 => self.compare(pos - 1, cx),
            "right" => self.compare(pos + 1, cx),
            "k" => {
                let file = self.maps[self.index(pos)].0;
                if self.toggle_file(file) {
                    self.update_duplicates(cx);
                }
            }
            "d" => c.difference = !c.difference,
            "home" => {
                c.split = 0.;
                c.difference = false;
            }
            "end" => {
                c.split = 1.;
                c.difference = false;
            }
            _ => return,
        }
        cx.notify();
    }

    pub(super) fn comparison_panel(&self, viewport: Size<Pixels>, cx: &Context<Studio>) -> Div {
        let c = self.comparison.as_ref().unwrap();
        let (i, j) = self.maps[self.index(c.position)];
        let file = &self.report.files[i];
        let map = &file.maps[j];
        let vw = f32::from(viewport.width);
        let vh = f32::from(viewport.height);
        let width = (vw - 64.).clamp(740., 1050.);
        let height = (vh - 64.).clamp(480., 860.);
        let scale =
            ((width - 36.) / map.before[0] as f32).min((height - 146.) / map.before[1] as f32);
        let w = scale * map.before[0] as f32;
        let h = scale * map.before[1] as f32;
        let left = (vw - w) / 2.;
        let button = |key: &'static str, label: &'static str, enabled: bool| {
            ui::styled_button_enabled(key, label, BtnStyle::Secondary, enabled).on_click(
                cx.listener(move |s, _, _, cx| {
                    if let Some(r) = s.pack_review.as_mut() {
                        r.comparison_key(key, cx);
                    }
                }),
            )
        };
        let slide = move |s: &mut Studio, x: Pixels, cx: &mut Context<Studio>| {
            if let Some(c) = s.pack_review.as_mut().and_then(|r| r.comparison.as_mut()) {
                c.split = ((f32::from(x) - left) / w).clamp(0., 1.);
                cx.notify();
            }
        };
        let mut preview = div()
            .relative()
            .w(px(w))
            .h(px(h))
            .overflow_hidden()
            .bg(rgb(0x393939));
        if let Some(frames) = &c.frames {
            let image = |index: usize| {
                img(frames[index].clone())
                    .absolute()
                    .top_0()
                    .left_0()
                    .w(px(w))
                    .h(px(h))
                    .object_fit(ObjectFit::Fill)
            };
            if c.difference {
                preview = preview.child(image(2));
            } else {
                let x = c.split * w;
                preview = preview
                    .cursor_col_resize()
                    .child(image(1))
                    .child(
                        div()
                            .absolute()
                            .left_0()
                            .top_0()
                            .w(px(x))
                            .h_full()
                            .overflow_hidden()
                            .bg(rgb(0x393939))
                            .child(image(0)),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(px(x))
                            .top_0()
                            .w(px(1.))
                            .h_full()
                            .bg(rgb(0xffffff)),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(px(x - 12.))
                            .top(px(h / 2. - 12.))
                            .w(px(24.))
                            .h(px(24.))
                            .bg(rgb(ui::BG_CONTROL))
                            .text_center()
                            .child("↔"),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |s, e: &MouseDownEvent, _, cx| slide(s, e.position.x, cx)),
                    )
                    .on_mouse_move(cx.listener(move |s, e: &MouseMoveEvent, _, cx| {
                        if e.pressed_button == Some(MouseButton::Left) {
                            slide(s, e.position.x, cx);
                        }
                    }));
            }
        }
        let viewer = if c.frames.is_none() {
            div().px_4().child(
                c.error
                    .clone()
                    .unwrap_or_else(|| "Loading textures…".into()),
            )
        } else {
            preview
        };
        let header = div()
            .flex()
            .items_center()
            .gap_3()
            .h(px(48.))
            .px_4()
            .child(ui::icon("\u{e91b}"))
            .child(div().flex_1().min_w_0().truncate().child(format!(
                "{}   /   {}",
                asset_leaf(&file.source),
                map.name
            )))
            .child(button("escape", "Back to review   Esc", true));
        let labels = div()
            .flex()
            .items_center()
            .h(px(32.))
            .px_4()
            .bg(rgb(ui::BG_CARD))
            .child(format!("Original   {}", dims(map.before)))
            .child(div().flex_1())
            .child(div().text_xs().text_color(rgb(ui::TEXT_DIM)).child(format!(
                "{}   ·   {}{}",
                map.role,
                map.reason.unwrap_or_default(),
                if map.opacity_weighted {
                    "   ·   Alpha weighted"
                } else {
                    ""
                }
            )))
            .child(div().flex_1())
            .child(format!(
                "Optimised   {}   {}",
                dims(map.after),
                map.output.unwrap_or_default()
            ));
        let footer = div()
            .flex()
            .items_center()
            .h(px(50.))
            .gap_2()
            .px_4()
            .border_t_1()
            .border_color(rgb(ui::BORDER_SUBTLE))
            .child(button("left", "‹ Previous", c.position > 0))
            .child(format!("{} / {}", c.position + 1, self.count()))
            .child(button("right", "Next ›", c.position + 1 < self.count()))
            .child(button(
                "k",
                if self.choices.kept.contains(&i) {
                    "Use optimised file   K"
                } else {
                    "Keep original file   K"
                },
                !self.pending(),
            ))
            .child(div().flex_1())
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(ui::TEXT_DIM))
                    .child(if c.difference && map.before != map.after {
                        "Scaled RGBA ×4"
                    } else if c.difference {
                        "Native RGBA"
                    } else {
                        "Drag to compare"
                    }),
            )
            .child(button(
                "d",
                if c.difference {
                    "Show wipe"
                } else {
                    "Difference"
                },
                true,
            ));
        div()
            .absolute()
            .inset_0()
            .occlude()
            .bg(rgba(0x00000099))
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .w(px(width))
                    .h(px(height))
                    .flex()
                    .flex_col()
                    .text_sm()
                    .text_color(rgb(ui::TEXT_PRIMARY))
                    .bg(rgb(ui::BG_PANEL))
                    .border_1()
                    .border_color(rgb(ui::BORDER_STRONG))
                    .shadow_lg()
                    .child(header)
                    .child(labels)
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .items_center()
                            .justify_center()
                            .bg(rgb(0x111111))
                            .child(viewer),
                    )
                    .child(footer),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{comparison_maps, heat};
    use image::RgbaImage;
    #[test]
    fn native_difference_preserves_a_single_alpha_change_beyond_preview_resolution() {
        let a = RgbaImage::new(4096, 4);
        let mut b = a.clone();
        b.get_pixel_mut(2048, 2)[3] = 4;
        let [left, right, diff] = comparison_maps(a, b);
        assert_eq!(left.dimensions(), (1024, 1));
        assert_eq!(left, right);
        assert!(diff.get_pixel(512, 0)[0] > 0);
        assert_eq!(diff.pixels().filter(|p| p[0] != 0).count(), 1);
    }

    #[test]
    fn scaled_difference_compares_at_the_same_display_size() {
        let a = RgbaImage::new(8, 4);
        let b = RgbaImage::from_pixel(4, 2, ::image::Rgba([0, 0, 0, 5]));
        let [left, right, diff] = comparison_maps(a, b);
        assert_eq!(left.dimensions(), right.dimensions());
        assert_eq!(diff.dimensions(), (8, 4));
        assert!(diff.pixels().all(|p| p.0 == [20, 20, 20, 255]));
    }

    #[test]
    fn difference_includes_alpha_and_saturates() {
        let a = RgbaImage::from_pixel(3, 1, ::image::Rgba([0, 0, 0, 255]));
        let mut b = a.clone();
        b.get_pixel_mut(0, 0)[3] = 250;
        b.get_pixel_mut(1, 0)[1] = 90;
        let diff = heat(&a, &b);
        assert_eq!(diff.get_pixel(0, 0).0, [20, 20, 20, 255]);
        assert_eq!(diff.get_pixel(1, 0).0, [255; 4]);
        assert_eq!(diff.get_pixel(2, 0).0, [0, 0, 0, 255]);
    }
}
