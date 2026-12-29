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
                || images.contains_key(path)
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
        let dimensions = texture::TextureEditor::open_entry(template, entry)
            .with_context(|| format!("Reading template {}", template.display()))?
            .dimensions();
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
    pub(crate) fn shortcut(event: &KeyDownEvent) -> Option<&str> {
        let key = event.keystroke.key.as_str();
        (event.keystroke.modifiers == gpui::Modifiers::default()
            && (!event.is_held || matches!(key, "pageup" | "pagedown" | "left" | "right")))
        .then_some(key)
    }

    fn toggle(&mut self, row: usize) {
        if let Some(&i) = self.mismatches.get(self.page * PAGE + row)
            && !self.skipped.insert(i)
        {
            self.skipped.remove(&i);
        }
    }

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

    fn effect(&self, i: usize) -> &'static str {
        let (x, y) = self.approval.images[&self.paths[i]];
        let (w, h) = self.approval.dimensions;
        if self.skipped.contains(&i) {
            "Skip"
        } else if u64::from(x) * u64::from(h) != u64::from(y) * u64::from(w) {
            "Stretch"
        } else if x > w {
            "Reduce"
        } else {
            "Enlarge"
        }
    }

    pub(crate) fn accessibility(&self) -> String {
        let (w, h) = self.approval.dimensions;
        let mut parts = vec![format!(
            "Review texture sizes. Template {w} by {h}. Page {} of {}. Number keys toggle rows",
            self.page + 1,
            self.mismatches.len().div_ceil(PAGE)
        )];
        for (row, &i) in self
            .mismatches
            .iter()
            .skip(self.page * PAGE)
            .take(PAGE)
            .enumerate()
        {
            let path = &self.paths[i];
            let (x, y) = self.approval.images[path];
            parts.push(format!(
                "{} {}. {x} by {y}. {}",
                row + 1,
                path.file_name().unwrap_or_default().to_string_lossy(),
                self.effect(i)
            ));
        }
        if self.skipped.len() < self.mismatches.len() {
            parts.push(format!(
                "R resizes {} selected",
                self.mismatches.len() - self.skipped.len()
            ));
        }
        if self.paths.len() > self.mismatches.len() {
            parts.push("S skips mismatches".into());
        }
        parts.join(". ")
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
        for (row_index, &i) in self
            .mismatches
            .iter()
            .skip(self.page * PAGE)
            .take(PAGE)
            .enumerate()
        {
            let path = &self.paths[i];
            let (x, y) = self.approval.images[path];
            let effect = self.effect(i);
            let skip = self.skipped.contains(&i);
            let full = SharedString::from(path.display().to_string());
            table = table.child(
                row()
                    .h(px(32.))
                    .items_center()
                    .gap_2()
                    .border_b_1()
                    .border_color(rgb(ui::BORDER_SUBTLE))
                    .child(ui::kbd((row_index + 1).to_string()))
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
                            .text_color(rgb(if effect == "Stretch" {
                                ui::WARNING_TEXT
                            } else {
                                MUTED
                            }))
                            .child(effect),
                    )
                    .child(
                        ui::styled_button(
                            ("import-size", i),
                            if skip { "Include" } else { "Skip" },
                            ui::BtnStyle::Secondary,
                        )
                        .accessible_name(format!(
                            "Include {}. {x} by {y}. {effect}",
                            path.file_name().unwrap_or_default().to_string_lossy()
                        ))
                        .accessible_checked(!skip)
                        .w(px(66.))
                        .justify_center()
                        .on_click(cx.listener(move |s, _, _, cx| {
                            if let Some((_, r)) = &mut s.texture_sizes {
                                r.toggle(row_index);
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
                    .child("1–8 toggle rows. PgUp/PgDn change pages. Stretch changes proportions. Originals stay unchanged."),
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
            .accessible_scope()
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

#[cfg(test)]
mod tests {
    use super::{Approval, HashSet, KeyDownEvent, PathBuf, SizeReview, VariationTarget};

    #[test]
    fn size_review_shortcuts_ignore_modified_and_repeated_edits() {
        let accepts = |name, is_held| {
            SizeReview::shortcut(&KeyDownEvent {
                keystroke: gpui::Keystroke::parse(name).unwrap(),
                is_held,
                prefer_character_input: false,
            })
            .is_some()
        };
        for key in ["ctrl-s", "ctrl-r", "alt-s", "shift-r", "ctrl-1"] {
            assert!(!accepts(key, false));
        }
        for key in ["s", "r", "1", "8", "escape"] {
            assert!(accepts(key, false));
            assert!(!accepts(key, true));
        }
        assert!(accepts("pagedown", true));
    }

    #[test]
    fn size_review_row_keys_follow_filtered_page_indices() {
        let mut review = SizeReview::new(
            VariationTarget {
                row: 0,
                texture: 0,
                selected_entry: 0,
                item: Default::default(),
                addon: true,
                fill: false,
            },
            (0..10).map(|i| PathBuf::from(format!("{i}.png"))).collect(),
            "template.ytd".into(),
            Approval {
                dimensions: (16, 16),
                images: (1..10)
                    .map(|i| (PathBuf::from(format!("{i}.png")), (32, 32)))
                    .collect(),
            },
        );
        review.toggle(7);
        review.page = 1;
        review.toggle(0);
        review.toggle(7);
        assert_eq!(review.skipped, HashSet::from([8, 9]));
        let summary = review.accessibility();
        assert!(summary.contains("1 9.png. 32 by 32. Skip") && !summary.contains("8.png"));
        review.toggle(0);
        assert_eq!(review.skipped, HashSet::from([8]));
    }
}

impl Studio {
    pub(crate) fn size_key(&mut self, key: &str, cx: &mut Context<Self>) {
        let Some((_, review)) = &mut self.texture_sizes else {
            return;
        };
        match key {
            "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" => {
                review.toggle(usize::from(key.as_bytes()[0] - b'1'))
            }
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
