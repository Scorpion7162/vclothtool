use super::*;
use anyhow::Context as _;

mod migration;
pub(crate) use migration::backup::check as check_backup;
pub(crate) use migration::{MigrationMode, migrate_ids};

const PAGE: usize = 10;

pub(super) struct Review {
    pub(super) merge: Option<Box<advanced_duplicates::merge::Pending>>,
    dest: PathBuf,
    content: Content,
    page: usize,
    query: String,
    largest: bool,
    by_size: Vec<usize>,
    matches: Vec<usize>,
    matched_bytes: u64,
}

enum Content {
    Port {
        source: PathBuf,
        grzy: bool,
        inventory: pack::PortInventory,
    },
    Results(Results),
}

struct RecordImpact {
    title: String,
    ranges: [std::ops::Range<usize>; 2],
}

struct RecordFocus {
    index: usize,
    page: usize,
    query: String,
}

#[derive(Default)]
struct Results {
    kept_only: bool,
    records: Vec<RecordImpact>,
    focus: Option<RecordFocus>,
    summary: String,
    tab: usize,
    rows: [Vec<(String, String)>; 5],
}

fn name(path: &Path) -> Result<&str> {
    path.file_name()
        .and_then(|s| s.to_str())
        .context("Invalid resource name")
}

impl Results {
    fn range(&self, tab: usize) -> std::ops::Range<usize> {
        match &self.focus {
            Some(focus) => self.records[focus.index].ranges[tab].clone(),
            None => 0..self.rows[tab].len(),
        }
    }
}

impl Review {
    pub(super) fn new(source: PathBuf, dest: PathBuf, grzy: bool) -> Result<Self> {
        anyhow::ensure!(!dest.try_exists()?, "Choose a new folder for the port.");
        let inventory = pack::review_port(&source, name(&dest)?, grzy)?;
        // Prepare size ordering on the source scan worker, outside GPUI.
        let mut by_size: Vec<_> = (0..inventory.files.len()).collect();
        by_size.sort_unstable_by_key(|&i| (std::cmp::Reverse(inventory.files[i].1), i));
        Ok(Self {
            merge: None,
            matches: (0..inventory.files.len()).collect(),
            matched_bytes: inventory.bytes,
            by_size,
            largest: false,
            query: String::new(),
            dest,
            content: Content::Port {
                source,
                grzy,
                inventory,
            },
            page: 0,
        })
    }

    fn results(dest: PathBuf, result: Results) -> Self {
        Self {
            merge: None,
            matches: (0..result.rows[result.tab].len()).collect(),
            dest,
            content: Content::Results(result),
            page: 0,
            query: String::new(),
            largest: false,
            by_size: vec![],
            matched_bytes: 0,
        }
    }

    pub(crate) fn skipped_duplicates(
        skipped: Vec<(String, String)>,
        outfits: Vec<(String, String)>,
    ) -> Self {
        Self::results(
            PathBuf::new(),
            Results {
                kept_only: true,
                summary: "No compatible removals. Review the reasons below.".into(),
                rows: [skipped, outfits, Vec::new(), Vec::new(), Vec::new()],
                ..Default::default()
            },
        )
    }

    pub(super) fn marked_merge(
        summary: String,
        rows: [Vec<(String, String)>; 4],
        pending: advanced_duplicates::merge::Pending,
    ) -> Self {
        let [garments, ids, textures, outfits] = rows;
        let mapping = pending
            .cleanup
            .as_ref()
            .map(|m| m.rows())
            .unwrap_or_default();
        let mut review = Self::results(
            PathBuf::new(),
            Results {
                summary,
                rows: [garments, ids, textures, outfits, mapping],
                ..Default::default()
            },
        );
        review.merge = Some(Box::new(pending));
        review
    }

    pub(super) fn export_merge(&self) -> Result<()> {
        let Content::Results(r) = &self.content else {
            anyhow::bail!("Review a merge first")
        };
        let report = self
            .merge
            .as_ref()
            .context("Review a merge first")?
            .report(&r.rows[1])?;
        let Some(path) = rfd::FileDialog::new()
            .set_title("Export merge mapping")
            .add_filter("JSON", &["json"])
            .set_file_name("merge-impact.json")
            .save_file()
        else {
            return Ok(());
        };
        anyhow::ensure!(
            path.extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("json")),
            "Choose a JSON filename"
        );
        let mut tmp =
            tempfile::NamedTempFile::new_in(path.parent().context("Missing destination folder")?)?;
        serde_json::to_writer_pretty(tmp.as_file_mut(), &report)?;
        tmp.as_file().sync_all()?;
        tmp.persist_noclobber(&path)
            .context("Cannot save mapping. Choose a new filename.")?;
        Ok(())
    }

    pub(super) fn is_results(&self) -> bool {
        matches!(self.content, Content::Results(_))
    }

    pub(super) fn select_record(&mut self, index: Option<usize>) {
        let Content::Results(r) = &mut self.content else {
            return;
        };
        if let Some(index) = index {
            if r.tab != 4 || index >= r.records.len() || self.matches.binary_search(&index).is_err()
            {
                return;
            }
            r.focus = Some(RecordFocus {
                index,
                page: self.page,
                query: std::mem::take(&mut self.query),
            });
            r.tab = usize::from(r.records[index].ranges[0].is_empty());
            self.filter();
        } else if let Some(focus) = r.focus.take() {
            r.tab = 4;
            self.query = focus.query;
            self.filter();
            self.page = focus.page.min(self.last());
        }
    }

    pub(super) fn select_tab(&mut self, tab: usize) {
        if let Content::Results(r) = &mut self.content {
            r.tab = tab
                % if r.kept_only || r.focus.is_some() {
                    2
                } else if r.records.is_empty() && r.rows[4].is_empty() {
                    4
                } else {
                    5
                };
            self.clear();
        }
    }

    pub(super) fn publish(&self) -> Result<PathBuf> {
        let Content::Port {
            source,
            grzy,
            inventory,
        } = &self.content
        else {
            anyhow::bail!("Migration already saved")
        };
        pack::publish_port(
            source,
            self.dest.parent().context("Missing destination folder")?,
            name(&self.dest)?,
            Some(&inventory.review_id),
            *grzy,
        )
    }

    fn last(&self) -> usize {
        self.matches.len().saturating_sub(1) / PAGE
    }

    fn filter(&mut self) {
        self.page = 0;
        self.matches.clear();
        self.matched_bytes = 0;
        let query = self.query.to_lowercase().replace('\\', "/");
        let terms: Vec<_> = query.split_whitespace().collect();
        let mut lower = String::new();
        let Content::Port { inventory, .. } = &self.content else {
            if let Content::Results(result) = &self.content {
                for i in result.range(result.tab) {
                    let (left, right) = &result.rows[result.tab][i];
                    if !terms.is_empty() {
                        lower.clear();
                        lower.push_str(left);
                        lower.push(' ');
                        lower.push_str(right);
                        let text = lower.to_lowercase().replace('\\', "/");
                        if !terms.iter().all(|t| text.contains(t)) {
                            continue;
                        }
                    }
                    self.matches.push(i);
                }
            }
            return;
        };
        for n in 0..inventory.files.len() {
            let i = if self.largest { self.by_size[n] } else { n };
            let (path, size) = &inventory.files[i];
            if !terms.is_empty() {
                lower.clear();
                if path.is_ascii() {
                    lower.push_str(path);
                    lower.make_ascii_lowercase();
                } else {
                    lower.push_str(&path.to_lowercase());
                }
                if !terms.iter().all(|term| lower.contains(term)) {
                    continue;
                }
            }
            self.matches.push(i);
            self.matched_bytes += size;
        }
    }

    pub(super) fn toggle_sort(&mut self) {
        if let Content::Results(r) = &self.content {
            return self.select_tab(r.tab + 1);
        }
        self.largest = !self.largest;
        self.filter();
    }

    pub(super) fn clear(&mut self) {
        self.query.clear();
        self.filter();
    }

    pub(super) fn append(&mut self, text: &str) {
        self.query.extend(
            text.chars()
                .filter(|c| !c.is_control())
                .take(256usize.saturating_sub(self.query.chars().count())),
        );
        self.filter();
    }

    pub(super) fn key(&mut self, key: &str, typed: Option<&str>) {
        match key {
            "home" => self.page = 0,
            "end" => self.page = self.last(),
            "backspace" => {
                self.query.pop();
                self.filter();
            }
            "space" => self.append(" "),
            k if k.chars().count() == 1 => self.append(typed.unwrap_or(k)),
            _ => {}
        }
    }

    pub(super) fn step(&mut self, delta: i8) {
        self.page = self
            .page
            .saturating_add_signed(delta as isize)
            .min(self.last());
    }

    pub(super) fn panel(&self, cx: &mut Context<Studio>) -> Div {
        use crate::Action::*;
        let mut view = col().p_4().flex_1().min_h_0();
        let total = match &self.content {
            Content::Port {
                source,
                grzy,
                inventory,
            } => {
                view = view
                    .child(
                        row()
                            .child(Studio::button("Cancel   Esc", CancelPort, false, cx))
                            .child(div().flex_1().text_lg().child(if *grzy {
                                "Port for grzy · grzy shop names"
                            } else if inventory.paired {
                                "Legacy + Enhanced"
                            } else {
                                "FiveM resource"
                            }))
                            .child(Studio::button("Copy all files   ↵", PublishPort, true, cx)),
                    )
                    .child(note(format!("From   {}", source.display())))
                    .child(note(format!("To       {}", self.dest.display())));
                inventory.files.len()
            }
            Content::Results(r) => {
                let (header, tabs_list) = if let Some(review) = &self.merge {
                    let (title, action, tabs) = if review.cleanup.is_some() {
                        (
                            "Review duplicate removal",
                            "Remove all   Ctrl+Enter",
                            ["Copies", "Drawable IDs", "Kept separate", "Saved outfits"],
                        )
                    } else {
                        (
                            "Merge marked garments",
                            "Merge all   Ctrl+Enter",
                            ["Garments", "Drawable IDs", "Texture IDs", "Saved outfits"],
                        )
                    };
                    (
                        row()
                            .child(div().flex_1().text_lg().child(title))
                            .child(Studio::button("Export mapping", ExportMerge, false, cx))
                            .child(Studio::button("Cancel   Esc", CancelPort, false, cx))
                            .child(Studio::button(action, Tool(tools::Tool::Merge), true, cx)),
                        tabs,
                    )
                } else if r.kept_only {
                    (
                        row()
                            .child(div().flex_1().text_lg().child("No removable duplicates"))
                            .child(Studio::button("Close   Esc", CancelPort, false, cx)),
                        ["Kept separate", "Saved outfits", "", ""],
                    )
                } else {
                    (
                        row()
                            .child(div().flex_1().text_lg().child("Clothing ID migration"))
                            .child(Studio::button("Show in Explorer", RevealOutput, false, cx))
                            .child(Studio::button("Close   Esc", CancelPort, false, cx)),
                        ["Needs review", "Outfit edits", "ID mapping", "New assets"],
                    )
                };
                view = view.child(header).child(note(r.summary.clone()));
                let mut tabs = row().flex_wrap();
                if let Some(focus) = &r.focus {
                    view = view.child(
                        row()
                            .child(Studio::button(
                                "All records",
                                MigrationRecord(None),
                                false,
                                cx,
                            ))
                            .child(
                                div()
                                    .min_w_0()
                                    .flex_1()
                                    .truncate()
                                    .child(r.records[focus.index].title.clone()),
                            ),
                    );
                }
                let records_tab = if !r.records.is_empty() {
                    Some("Affected records")
                } else {
                    (!r.rows[4].is_empty()).then_some("Texture IDs")
                };
                for (i, title) in tabs_list
                    .into_iter()
                    .chain(records_tab)
                    .take(if r.kept_only || r.focus.is_some() {
                        2
                    } else {
                        5
                    })
                    .enumerate()
                {
                    tabs = tabs
                        .child(Studio::button(title, MigrationTab(i), r.tab == i, cx))
                        .child(note(r.range(i).len().to_string()));
                }
                view = view.child(tabs);
                r.range(r.tab).len()
            }
        };
        let mut search = row().child(
            div()
                .flex_1()
                .min_w_0()
                .rounded_md()
                .bg(rgb(PANEL))
                .p_2()
                .truncate()
                .child(if self.query.is_empty() {
                    if self.is_results() {
                        "Type to filter either column".to_owned()
                    } else {
                        "Type to filter by file, folder or edition".to_owned()
                    }
                } else {
                    self.query.clone()
                }),
        );
        if !self.query.is_empty() {
            search = search.child(Studio::button("Clear", PortClear, false, cx));
        }
        search = search.child(Studio::button(
            if self.is_results() {
                "Next tab   F2"
            } else if self.largest {
                "Sort by path   F2"
            } else {
                "Largest first   F2"
            },
            PortSort,
            false,
            cx,
        ));
        let count = match &self.content {
            Content::Results(_) => format!(
                "{} of {total} {}",
                self.matches.len(),
                if total == 1 { "row" } else { "rows" }
            ),
            Content::Port { inventory: inv, .. } => format!(
                "{} of {} files   ·   {:.2} of {:.2} MiB",
                self.matches.len(),
                inv.files.len(),
                self.matched_bytes as f64 / 1048576.,
                inv.bytes as f64 / 1048576.
            ),
        };
        let mut pages = row().child(div().flex_1().child(count)).child(note(format!(
            "Page {} of {}",
            self.page + 1,
            self.last() + 1
        )));
        if self.page > 0 {
            pages = pages.child(Studio::button("Previous   ←", PortPage(-1), false, cx));
        }
        if self.page < self.last() {
            pages = pages.child(Studio::button("Next   →", PortPage(1), false, cx));
        }
        let mut list = col().gap_1().flex_1().min_h_0();
        if let Content::Results(r) = &self.content {
            let (left, right) = if r.kept_only {
                [("Garment", "Reason"), ("Outfit layer", "Status")][r.tab]
            } else if self
                .merge
                .as_ref()
                .is_some_and(|review| review.cleanup.is_some())
            {
                [
                    ("Remove", "Keep"),
                    ("Original drawable", "After cleanup"),
                    ("Garment", "Reason"),
                    ("Outfit layer", "Status"),
                    ("Original drawable / texture", "Retained drawable / texture"),
                ][r.tab]
            } else if self.merge.is_some() {
                [
                    ("Garment", "Action"),
                    ("Original drawable", "After merge"),
                    ("Original drawable / texture", "Kept drawable / texture"),
                    ("Outfit layer", "Status"),
                ][r.tab]
            } else {
                [
                    ("Record or asset", "Reason"),
                    ("Outfit field", "Old → new · drawable / texture"),
                    ("Old · drawable / texture", "New · drawable / texture"),
                    ("New · drawable / texture", "Status"),
                    ("Outfit record", "Status and counts"),
                ][r.tab]
            };
            list = list.child(
                row()
                    .px_3()
                    .child(div().flex_1().child(note(left)))
                    .child(div().flex_1().child(note(right))),
            );
        }
        if self.matches.is_empty() {
            list = list.child(note(if self.query.is_empty() {
                "No entries"
            } else {
                "No matching entries"
            }));
        }
        for &index in self.matches.iter().skip(self.page * PAGE).take(PAGE) {
            let Content::Port { inventory: inv, .. } = &self.content else {
                if let Content::Results(r) = &self.content {
                    let (left, right) = &r.rows[r.tab][index];
                    list = list.child(
                        row()
                            .bg(rgb(PANEL))
                            .px_3()
                            .py_1()
                            .child(div().flex_1().min_w_0().child(left.clone()))
                            .child(div().flex_1().min_w_0().child(right.clone()))
                            .when(r.tab == 4 && !r.records.is_empty(), |row| {
                                row.child(
                                    ui::styled_button(
                                        ("inspect-record", index),
                                        "Inspect",
                                        ui::BtnStyle::Ghost,
                                    )
                                    .on_click(cx.listener(
                                        move |studio, _, _, cx| {
                                            studio.act(MigrationRecord(Some(index)), cx)
                                        },
                                    )),
                                )
                            }),
                    );
                }
                continue;
            };
            let (path, bytes) = &inv.files[index];
            list = list.child(
                row()
                    .rounded_md()
                    .bg(rgb(PANEL))
                    .px_3()
                    .py_1()
                    .child(div().min_w_0().flex_1().truncate().child(path.clone()))
                    .child(note(format!("{bytes} B"))),
            );
        }
        view.child(search).child(pages).child(
            div()
                .id("port-files")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .child(list),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{Result, Review};
    #[test]
    fn protected_duplicates_show_reasons_without_an_apply_action() {
        let mut review = Review::skipped_duplicates(
            vec![
                ("hat".into(), "Saved outfit reference".into()),
                ("top".into(), "Build link".into()),
            ],
            vec![("Work".into(), "hat".into())],
        );
        assert!(review.merge.is_none() && review.is_results());
        assert!(review.publish().is_err());
        review.append("build");
        assert_eq!(review.matches, [1]);
        review.toggle_sort();
        assert_eq!(review.matches, [0]);
        review.toggle_sort();
        assert_eq!(review.matches, [0, 1]);
    }

    #[test]
    fn migration_tabs_filter_both_columns_and_never_publish() {
        let mut results = super::Results::default();
        results.rows[0].push(("/row/3".into(), "Unknown model".into()));
        results.rows[1] = (0..17)
            .map(|i| (format!("/row/{i}/pants"), format!("Blue → Red · {i} / 1")))
            .collect();
        let mut review = Review::results("saved".into(), results);
        review.append("unknown");
        assert_eq!(review.matches, [0]);
        review.toggle_sort();
        assert_eq!(review.matches.len(), 17);
        review.step(1);
        assert_eq!(review.page, 1);
        review.append("ROW/12 RED");
        assert_eq!(review.matches, [12]);
        assert_eq!(review.page, 0);
        review.select_tab(3);
        assert!(review.matches.is_empty());
        review.toggle_sort();
        assert_eq!(review.matches, [0]);
        assert!(review.publish().is_err());
    }

    #[test]
    fn inspect_record_is_exact_and_preserves_search_and_page() {
        let mut r = super::Results::default();
        for index in 0..15 {
            let title = format!("/row/{} · Blue", index + 1);
            r.rows[0].push((title.clone(), "Unresolved".into()));
            r.rows[1].push((title.clone(), "Partial only".into()));
            r.rows[4].push((title.clone(), "Partial only".into()));
            r.records.push(super::RecordImpact {
                title,
                ranges: [index..index + 1, index..index + 1],
            });
        }
        let mut review = Review::results("saved".into(), r);
        review.select_tab(4);
        review.append("blue partial");
        review.select_record(Some(0));
        assert_eq!(review.matches, [0]);
        review.toggle_sort();
        assert_eq!(review.matches, [0]);
        review.select_record(None);
        review.step(1);
        review.select_record(Some(12));
        assert_eq!(review.matches, [12]);
        review.append("unmatched");
        assert!(review.matches.is_empty());
        review.select_record(None);
        assert_eq!(review.query, "blue partial");
        assert_eq!(review.page, 1);
        assert_eq!(review.matches.len(), 15);
        assert!(review.publish().is_err());
    }

    #[test]
    fn preview_filter_preserves_complete_port() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().join("input");
        std::fs::create_dir_all(root.join("stream"))?;
        std::fs::write(root.join("fxmanifest.lua"), "game 'gta5'")?;
        for i in 1..=12 {
            std::fs::write(root.join(format!("stream/Shirt{i:02}.ydd")), vec![0u8; i])?;
        }
        let mut review = Review::new(root, temp.path().join("copy"), false)?;
        review.key("end", None);
        assert_eq!(review.page, 1);
        review.append(r"STREAM\shirt1 YDD");
        assert_eq!(
            (review.page, review.matches.len(), review.matched_bytes),
            (0, 3, 33)
        );
        review.toggle_sort();
        let super::Content::Port { inventory, .. } = &review.content else {
            unreachable!()
        };
        assert_eq!(inventory.files[review.matches[0]].1, 12);
        review.append("x");
        assert!(review.matches.is_empty());
        review.key("backspace", None);
        assert_eq!(review.matches.len(), 3);
        let dest = review.publish()?;
        assert_eq!(std::fs::read_dir(dest.join("stream"))?.count(), 12);
        review.clear();
        assert_eq!(review.matches.len(), 13);
        Ok(())
    }
}
