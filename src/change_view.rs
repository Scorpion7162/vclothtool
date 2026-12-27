use super::*;
use crate::Action;
use anyhow::Context as _;
use project::compare::{Change, Positions};

const PAGE: usize = 10;

struct Garment {
    title: String,
    keywords: String,
    current: Option<usize>,
}

fn positions(change: &Change) -> Option<Positions> {
    change.positions.or_else(|| {
        let i = item_index(&change.path)?;
        Some(Positions {
            before_index: Some(i),
            after_index: Some(i),
        })
    })
}

fn item_index(path: &str) -> Option<usize> {
    path.strip_prefix("/items/")?
        .split('/')
        .next()?
        .parse()
        .ok()
}

fn field_label(path: &str) -> String {
    if path.ends_with("/@position") {
        return "Project position".into();
    }
    let skip = if item_index(path).is_some() { 2 } else { 0 };
    let mut parts = path
        .trim_start_matches('/')
        .split('/')
        .skip(skip)
        .map(|s| {
            if let Ok(i) = s.parse::<usize>() {
                return format!("#{}", i.saturating_add(1));
            }
            let mut text = s.replace('_', " ").replace("~1", "/").replace("~0", "~");
            if let Some(first) = text.get_mut(..1) {
                first.make_ascii_uppercase();
            }
            text
        })
        .collect::<Vec<_>>();
    if parts.is_empty() {
        parts.push("Garment".into());
    }
    parts.join(" › ")
}

pub(super) struct Viewer {
    garments: std::collections::HashMap<Positions, Garment>,
    rows: Vec<Change>,
    title: String,
    query: String,
    matches: Vec<usize>,
    page: usize,
    expanded: Option<usize>,
}

impl Viewer {
    pub fn new(
        rows: Vec<Change>,
        current: &[pack::Item],
        other: &[pack::Item],
        saved: bool,
        title: String,
    ) -> Self {
        let mut garments = std::collections::HashMap::new();
        for pair in rows.iter().filter_map(positions) {
            let (here, there) = if saved {
                (pair.after_index, pair.before_index)
            } else {
                (pair.before_index, pair.after_index)
            };
            let local = here.and_then(|i| current.get(i));
            let remote = there.and_then(|i| other.get(i));
            let Some(item) = local.or(remote) else {
                continue;
            };
            garments.entry(pair).or_insert_with(|| {
                let index = here.or(there).unwrap();
                let title = format!(
                    "#{} · {} · {}",
                    index + 1,
                    slot_name(&item.slot),
                    garment_title(item)
                );
                let mut keywords = title.to_lowercase();
                for record in local.into_iter().chain(remote) {
                    for term in record
                        .labels
                        .values()
                        .map(String::as_str)
                        .chain([record.slot.as_str(), &filename(&record.model)])
                    {
                        keywords.push(' ');
                        keywords.push_str(&term.to_lowercase());
                    }
                }
                Garment {
                    title,
                    keywords,
                    current: local.and(here),
                }
            });
        }
        Self {
            garments,
            matches: (0..rows.len()).collect(),
            rows,
            title,
            query: String::new(),
            page: 0,
            expanded: None,
        }
    }
    fn last(&self) -> usize {
        self.matches.len().saturating_sub(1) / PAGE
    }
    fn selected(&self) -> Option<usize> {
        let row = self
            .expanded
            .or_else(|| self.matches.get(self.page * PAGE).copied())?;
        self.garments.get(&positions(&self.rows[row])?)?.current
    }
    pub fn step(&mut self, step: i8) {
        self.page = self
            .page
            .saturating_add_signed(step as isize)
            .min(self.last());
        self.expanded = None;
    }
    pub fn key(&mut self, key: &str) -> Option<Action> {
        match key {
            "escape" => return Some(Action::CloseChanges),
            "enter" => return self.selected().map(Action::OpenChangedGarment),
            "f2" => return Some(Action::ExportChanges),
            "left" | "pageup" => return Some(Action::ChangePage(-1)),
            "right" | "pagedown" => return Some(Action::ChangePage(1)),
            "home" | "end" => {
                self.page = if key == "end" { self.last() } else { 0 };
                self.expanded = None;
                return None;
            }
            "backspace" => {
                self.query.pop();
            }
            "space" if self.query.len() < 100 => self.query.push(' '),
            k if k.chars().count() == 1 && self.query.len() < 100 => {
                self.query.push_str(&k.to_lowercase())
            }
            _ => return None,
        }
        self.page = 0;
        self.expanded = None;
        self.matches.clear();
        let terms: Vec<_> = self.query.split_whitespace().collect();
        self.matches
            .extend(self.rows.iter().enumerate().filter_map(|(index, change)| {
                let item = positions(change).and_then(|i| self.garments.get(&i));
                terms
                    .iter()
                    .all(|term| {
                        change.path.contains(term)
                            || item.is_some_and(|g| g.keywords.contains(term))
                            || (!change.path.is_ascii()
                                && change.path.to_lowercase().contains(term))
                    })
                    .then_some(index)
            }));
        None
    }
    pub fn save(&self, path: &Path) -> Result<()> {
        anyhow::ensure!(
            path.extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("json")),
            "Choose a JSON filename."
        );
        let mut temp =
            tempfile::NamedTempFile::new_in(path.parent().context("Missing report folder")?)?;
        {
            use std::io::Write;
            let mut writer = std::io::BufWriter::new(&mut temp);
            writer.write_all(b"[\n")?;
            for (index, change) in self.rows.iter().enumerate() {
                progress::checkpoint()?;
                if index > 0 {
                    writer.write_all(b",\n")?;
                }
                serde_json::to_writer(&mut writer, change)?;
            }
            writer.write_all(b"\n]\n")?;
            writer.flush()?;
        }
        progress::begin_commit()?;
        temp.persist_noclobber(path)
            .context("Choose a new report filename")?;
        Ok(())
    }
    pub fn panel(&self, cx: &mut Context<Studio>) -> Div {
        use crate::Action::*;
        let mut heading = row()
            .child(Studio::button("Back   Esc", CloseChanges, false, cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_lg()
                    .child(self.title.clone()),
            )
            .child(Studio::button("Export all   F2", ExportChanges, false, cx));
        if let Some(index) = self.selected() {
            heading = heading.child(Studio::button(
                "Open garment   ↵",
                OpenChangedGarment(index),
                true,
                cx,
            ));
        }
        if self.page > 0 {
            heading = heading.child(Studio::button("Previous   ←", ChangePage(-1), false, cx));
        }
        if self.page < self.last() {
            heading = heading.child(Studio::button("Next   →", ChangePage(1), false, cx));
        }
        let mut list = col()
            .gap_1()
            .flex_1()
            .min_h_0()
            .id(("change-list", self.page))
            .overflow_y_scroll();
        for &index in self.matches.iter().skip(self.page * PAGE).take(PAGE) {
            let change = &self.rows[index];
            let open = self.expanded == Some(index);
            let cell = |text: String, color| {
                div()
                    .flex_1()
                    .min_w_0()
                    .text_color(rgb(color))
                    .when(!open, |d| d.truncate())
                    .child(text)
            };
            let value = |v: &serde_json::Value| match v {
                serde_json::Value::Number(n) if change.path.ends_with("/@position") => {
                    format!("#{}", n.as_u64().unwrap_or_default() + 1)
                }
                serde_json::Value::Null => "—".into(),
                serde_json::Value::String(s) if !s.is_empty() => s.clone(),
                _ => v.to_string(),
            };
            list = list.child(
                row()
                    .id(("change", index))
                    .flex_none()
                    .p_2()
                    .rounded_md()
                    .bg(rgb(if open { 0x40263a } else { PANEL }))
                    .cursor_pointer()
                    .hover(|d| d.bg(rgb(0x393239)))
                    .child(
                        col()
                            .gap_0()
                            .flex_1()
                            .min_w_0()
                            .when_some(
                                positions(change).and_then(|i| self.garments.get(&i)),
                                |d, g| {
                                    d.child(
                                        div().when(!open, |d| d.truncate()).child(g.title.clone()),
                                    )
                                },
                            )
                            .child(note(field_label(&change.path)).when(!open, |d| d.truncate()))
                            .when(open, |d| d.child(note(change.path.clone()))),
                    )
                    .child(cell(value(&change.before), 0xffc7bc))
                    .child(cell(value(&change.after), 0xb4ecd1))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        if let Some(view) = &mut s.changes {
                            view.expanded = (!open).then_some(index);
                        }
                        cx.notify();
                    })),
            );
        }
        if self.matches.is_empty() {
            list = list.child(note(if self.rows.is_empty() {
                "No changes."
            } else {
                "No matching fields. Use Backspace to edit the filter."
            }));
        }
        col()
            .p_4()
            .flex_1()
            .min_h_0()
            .child(heading)
            .child(
                row()
                    .child(div().flex_1().rounded_md().bg(rgb(PANEL)).p_2().child(
                        if self.query.is_empty() {
                            "Filter by garment, filename or field".to_owned()
                        } else {
                            self.query.clone()
                        },
                    ))
                    .child(note(format!(
                        "{} of {} changes   ·   Page {} of {}",
                        self.matches.len(),
                        self.rows.len(),
                        self.page + 1,
                        self.last() + 1
                    ))),
            )
            .child(
                row()
                    .px_2()
                    .child(note("Garment and field").flex_1())
                    .child(note("Before").flex_1())
                    .child(note("After").flex_1()),
            )
            .child(list)
    }
}

#[cfg(test)]
mod tests {
    use super::{Change, Result, Viewer};
    #[test]
    fn jump_uses_current_side_after_moves_and_removals() {
        let items = vec![crate::pack::Item::default(); 2];
        for (saved, expected) in [(false, Some(0)), (true, Some(1))] {
            let row = |after_index| Change {
                path: "/items/0".into(),
                before: serde_json::Value::Null,
                after: serde_json::Value::Null,
                positions: Some(super::Positions {
                    before_index: Some(0),
                    after_index,
                }),
            };
            let mut view = Viewer::new(
                vec![row(Some(1)), row(None)],
                &items,
                &items,
                saved,
                "Test".into(),
            );
            assert_eq!(view.selected(), expected);
            view.expanded = Some(1);
            assert_eq!(view.selected(), (!saved).then_some(0));
        }
    }
    #[test]
    fn search_resolves_both_names_and_only_opens_current_rows() {
        use crate::{Action, pack::Item};
        let item = |name: &str| Item {
            slot: "jbib".into(),
            model: "C:/private/coat.ydd".into(),
            labels: [("en".to_owned(), name.to_owned())].into_iter().collect(),
            ..Default::default()
        };
        let rows = (0..2)
            .map(|i| Change {
                positions: None,
                path: format!("/items/{i}/tags/0"),
                before: serde_json::Value::Null,
                after: serde_json::json!("winter"),
            })
            .collect();
        let mut v = Viewer::new(
            rows,
            &[item("Saffron")],
            &[item("Amber"), item("Indigo")],
            false,
            "Test".into(),
        );
        for (filter, expected) in [
            ("amber tags", Some(0)),
            ("saffron", Some(0)),
            ("indigo", None),
            ("private", None),
            ("coat.ydd", Some(0)),
        ] {
            v.query.clear();
            for c in filter.chars() {
                let key = c.to_string();
                v.key(if c == ' ' { "space" } else { &key });
            }
            assert_eq!(v.selected(), expected);
            assert_eq!(
                matches!(v.key("enter"), Some(Action::OpenChangedGarment(0))),
                expected.is_some()
            );
        }
        assert_eq!(super::field_label("/items/31/tags/0"), "Tags › #1");
    }
    #[test]
    fn filtering_and_paging_keep_complete_export() -> Result<()> {
        let rows = (0..33)
            .map(|i| Change {
                positions: None,
                path: if i == 32 {
                    "/review_duplicates".into()
                } else {
                    format!("/items/{i}/tags/0")
                },
                before: serde_json::json!(false),
                after: serde_json::json!(true),
            })
            .collect();
        let mut view = Viewer::new(rows, &[], &[], false, "Test".into());
        view.key("end");
        assert_eq!(view.page, 3);
        view.step(1);
        assert_eq!(view.page, 3);
        view.key("home");
        assert_eq!(view.page, 0);
        for key in ["R", "e", "v", "i", "e", "w", "space", "d"] {
            view.key(key);
        }
        assert_eq!(view.matches, vec![32]);
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("changes.json");
        view.save(&file)?;
        assert!(view.save(&file).is_err());
        let saved: Vec<serde_json::Value> = serde_json::from_slice(&std::fs::read(file)?)?;
        assert_eq!(saved.len(), 33);
        assert_eq!(saved[31]["path"], "/items/31/tags/0");
        assert_eq!(saved[32]["before"], false);
        Ok(())
    }
}
