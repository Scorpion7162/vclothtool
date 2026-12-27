use super::*;
use std::collections::{HashMap, HashSet};

type Dimensions = (u32, u32);
const PAGE: usize = 8;

pub(super) struct Approval {
    dimensions: Dimensions,
    images: HashMap<PathBuf, Dimensions>,
}

impl Approval {
    pub(super) fn inspect(
        target: &VariationTarget,
        template: &Path,
        paths: &[PathBuf],
    ) -> Result<Option<Self>> {
        let mut images = HashMap::new();
        for path in paths {
            progress::checkpoint()?;
            if path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("ytd"))
            {
                continue;
            }
            let size = texture::TextureEditor::variation_size(path)
                .with_context(|| format!("Checking {}", path.display()))?;
            images.insert(path.clone(), size);
        }
        if images.is_empty() {
            return Ok(None);
        }
        let entry = if target.item.textures.is_empty() {
            0
        } else {
            target.selected_entry
        };
        let dimensions = texture::TextureEditor::open_entry(template, entry)?.dimensions();
        Ok(images
            .values()
            .any(|&size| size != dimensions)
            .then_some(Self { dimensions, images }))
    }

    pub(super) fn expected(&self, path: &Path) -> Result<(Dimensions, Dimensions)> {
        Ok((
            *self
                .images
                .get(path)
                .context("Image was not in the reviewed batch")?,
            self.dimensions,
        ))
    }
}

pub(crate) struct SizeReview {
    target: VariationTarget,
    paths: Vec<PathBuf>,
    template: PathBuf,
    approval: Approval,
    mismatches: Vec<usize>,
    skipped: HashSet<usize>,
    page: usize,
}

impl SizeReview {
    pub(super) fn new(
        target: VariationTarget,
        paths: Vec<PathBuf>,
        template: PathBuf,
        approval: Approval,
    ) -> Self {
        let mismatches = paths
            .iter()
            .enumerate()
            .filter_map(|(i, p)| {
                approval
                    .images
                    .get(p)
                    .is_some_and(|&d| d != approval.dimensions)
                    .then_some(i)
            })
            .collect();
        Self {
            target,
            paths,
            template,
            approval,
            mismatches,
            skipped: HashSet::new(),
            page: 0,
        }
    }

    pub(super) fn convert(self) -> Result<Variations> {
        let paths: Vec<_> = self
            .paths
            .into_iter()
            .enumerate()
            .filter_map(|(i, path)| (!self.skipped.contains(&i)).then_some(path))
            .collect();
        self.target
            .convert_checked(&paths, Some(&self.template), None, Some(&self.approval))
    }

    pub(crate) fn overlay(&self, viewport: Size<Pixels>, cx: &Context<Studio>) -> Div {
        let (w, h) = self.approval.dimensions;
        let pages = self.mismatches.len().div_ceil(PAGE);
        let selected = self.mismatches.len() - self.skipped.len();
        let unchanged = self.paths.len() - self.mismatches.len();
        let button = |key: &'static str, label: String, enabled: bool| {
            ui::styled_button_enabled(key, label, ui::BtnStyle::Secondary, enabled)
                .when(enabled, |d| {
                    d.on_click(cx.listener(move |s, _, _, cx| s.size_key(key, cx)))
                })
        };
        let mut table = col().gap_0().flex_1().min_h_0();
        for &i in self.mismatches.iter().skip(self.page * PAGE).take(PAGE) {
            let path = &self.paths[i];
            let (x, y) = self.approval.images[path];
            let stretch = u64::from(x) * u64::from(h) != u64::from(y) * u64::from(w);
            let skip = self.skipped.contains(&i);
            let full = SharedString::from(path.display().to_string());
            table = table.child(
                row()
                    .h(px(32.))
                    .items_center()
                    .gap_2()
                    .border_b_1()
                    .border_color(rgb(ui::BORDER_SUBTLE))
                    .child(
                        div()
                            .id(("image-name", i))
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(
                                path.file_name()
                                    .unwrap_or_default()
                                    .to_string_lossy()
                                    .into_owned(),
                            )
                            .tooltip(move |_, cx| cx.new(|_| ButtonHint(full.clone())).into()),
                    )
                    .child(div().w(px(108.)).child(format!("{x} × {y}")))
                    .child(
                        div()
                            .w(px(88.))
                            .text_color(rgb(if stretch && !skip {
                                ui::WARNING_TEXT
                            } else {
                                MUTED
                            }))
                            .child(if skip {
                                "Skip"
                            } else if stretch {
                                "Stretch"
                            } else if x > w {
                                "Reduce"
                            } else {
                                "Enlarge"
                            }),
                    )
                    .child(
                        ui::styled_button(
                            ("import-size", i),
                            if skip { "Include" } else { "Skip" },
                            ui::BtnStyle::Secondary,
                        )
                        .w(px(66.))
                        .justify_center()
                        .on_click(cx.listener(move |s, _, _, cx| {
                            if let Some((_, r)) = &mut s.texture_sizes {
                                if !r.skipped.insert(i) {
                                    r.skipped.remove(&i);
                                }
                                cx.notify();
                            }
                        })),
                    ),
            );
        }
        let panel = col()
            .w(px(620.))
            .h(px(420.))
            .flex_shrink_0()
            .p_3()
            .gap_2()
            .text_sm()
            .text_color(rgb(ui::TEXT_PRIMARY))
            .bg(rgb(PANEL))
            .border_1()
            .border_color(rgb(ui::BORDER_STRONG))
            .child(
                row()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Review texture sizes"),
                    )
                    .child(format!("Template   {w} × {h}")),
            )
            .child(
                row()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .text_xs()
                            .text_color(rgb(MUTED))
                            .child(format!(
                                "Size changes   {}  ·  Unchanged   {unchanged}  ·  Garment #{}",
                                self.mismatches.len(),
                                self.target.row + 1
                            )),
                    )
                    .child(button("pageup", "Previous".into(), self.page > 0))
                    .child(format!("{} / {pages}", self.page + 1))
                    .child(button("pagedown", "Next".into(), self.page + 1 < pages)),
            )
            .child(table)
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(MUTED))
                    .child("Stretch changes the aspect ratio. Original files stay unchanged."),
            )
            .child(
                row()
                    .items_center()
                    .gap_2()
                    .child(button("escape", "Cancel   Esc".into(), true))
                    .child(div().flex_1())
                    .child(button("s", "Skip mismatches   S".into(), unchanged > 0))
                    .child(button("r", format!("Resize {selected}   R"), selected > 0)),
            );
        div()
            .absolute()
            .inset_0()
            .occlude()
            .bg(rgba(0x00000099))
            .child(
                div()
                    .id("size-review-scroll")
                    .size_full()
                    .overflow_scroll()
                    .flex()
                    .when(f32::from(viewport.height) >= 420., |d| d.items_center())
                    .when(f32::from(viewport.width) >= 620., |d| d.justify_center())
                    .child(panel),
            )
    }
}

impl Studio {
    pub(crate) fn size_key(&mut self, key: &str, cx: &mut Context<Self>) {
        let Some((_, review)) = &mut self.texture_sizes else {
            return;
        };
        match key {
            "pageup" | "left" => review.page = review.page.saturating_sub(1),
            "pagedown" | "right" => {
                review.page = (review.page + 1).min((review.mismatches.len() - 1) / PAGE)
            }
            "escape" => {
                self.texture_sizes = None;
                self.message = "Import cancelled.".into();
            }
            "s" | "r" => {
                if key == "s" {
                    if review.paths.len() == review.mismatches.len() {
                        return;
                    }
                    review.skipped.extend(review.mismatches.iter().copied());
                } else if review.skipped.len() == review.mismatches.len() {
                    return;
                }
                let (job, review) = self.texture_sizes.take().unwrap();
                if job.can_commit(self) {
                    self.scan_import_job(
                        Action::ChangeAsset(pack::Asset::AddTexture),
                        Some(review),
                        cx,
                    );
                } else {
                    self.message = "Project changed. Start the import again.".into();
                }
            }
            _ => return,
        }
        cx.notify();
    }
}
