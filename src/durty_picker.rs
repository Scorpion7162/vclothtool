use super::*;
use anyhow::Context as _;
use std::collections::BTreeSet;

struct Entry {
    title: String,
    detail: String,
    search: String,
}
impl Entry {
    fn new(index: usize, row: &serde_json::Value) -> Self {
        let name = row["name"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| row["original"].as_str())
            .unwrap_or("Unnamed");
        let slot = row["slot"].as_str().unwrap_or("unknown");
        let state = if row["encrypted"] == true {
            "Encrypted · reserve ID"
        } else if row["locked"] == true {
            "Locked · reserve ID"
        } else if row["dummy"] == true {
            "Reserved"
        } else {
            ""
        };
        let title = format!("{}   {}", index + 1, name);
        let detail = format!(
            "{} · {} {} · {} textures  {}",
            row["gender"].as_str().unwrap_or("?"),
            slot_name(slot),
            row["position"],
            row["textures"],
            state
        );
        let detail = if let Some(group) = row["group"].as_str() {
            format!("{group} · {detail}")
        } else {
            detail
        };
        let mut search = format!("{title} {detail} {slot} {}", row["original"]);
        for key in ["collection", "addon", "creator", "audio"] {
            if let Some(value) = row[key].as_str() {
                search.push(' ');
                search.push_str(value);
            }
        }
        for name in ["texture_names", "tags"]
            .iter()
            .flat_map(|&key| row[key].as_array().into_iter().flatten())
            .filter_map(|v| v.as_str())
        {
            search.push(' ');
            search.push_str(name);
        }
        let search = search.to_lowercase();
        Entry {
            title,
            detail,
            search,
        }
    }
    fn matches(&self, query: &str) -> bool {
        query
            .split_whitespace()
            .all(|word| self.search.contains(word))
    }
}
pub(crate) fn matches_row(row: &serde_json::Value, query: &str) -> bool {
    query.is_empty()
        || Entry::new(row["index"].as_u64().unwrap_or_default() as usize, row).matches(query)
}
// The picker always binds rows to a reviewed save. MCP may also bind a
// whole-project import to a revision without restricting its rows.
#[derive(Clone, Copy)]
pub(crate) struct Selection<'a> {
    pub indices: Option<&'a [usize]>,
    pub(crate) reviewed: Option<[u8; 32]>,
}

impl<'a> Selection<'a> {
    #[cfg(test)]
    pub(crate) fn by_index(indices: &'a [usize]) -> Self {
        Self {
            indices: Some(indices),
            reviewed: None,
        }
    }

    pub(crate) fn verify(self, digest: impl FnOnce() -> Result<[u8; 32]>) -> Result<()> {
        if let Some(expected) = self.reviewed {
            anyhow::ensure!(
                expected == digest()?,
                "Project changed. Reopen the garment selection."
            );
        }
        Ok(())
    }
}

pub(super) struct Picker {
    source: PathBuf,
    folder: Option<PathBuf>,
    versions: Vec<PathBuf>,
    unreadable: bool,
    settings: dct::SourceSettings,
    show_settings: bool,
    reveal_settings: bool,
    settings_row: usize,
    modified: std::time::SystemTime,
    digest: Option<[u8; 32]>,
    entries: Vec<Entry>,
    visible: Vec<usize>,
    selected: BTreeSet<usize>,
    query: String,
    reviewing: bool,
    cursor: usize,
    reveal: bool,
}
impl Picker {
    pub(super) fn prepare_selected(
        &self,
        studio: &crate::Studio,
        merge: bool,
    ) -> Result<Option<crate::import_scan::Prepared>> {
        if self.selected.is_empty() {
            return Ok(None);
        }
        anyhow::ensure!(
            self.source.metadata()?.modified()? == self.modified,
            "Project changed. Reopen the garment selection."
        );
        let indices = self.selected.iter().copied().collect::<Vec<_>>();
        let selection = Selection {
            indices: Some(&indices),
            reviewed: Some(self.digest.context("Reopen the garment selection.")?),
        };
        let source = if let Some(folder) = self
            .folder
            .as_ref()
            .filter(|_| self.versions.first() == Some(&self.source))
        {
            anyhow::ensure!(
                dct::folder_save(folder)?.as_ref() == Some(&self.source),
                "Project changed. Reopen the garment selection."
            );
            folder.clone()
        } else {
            self.source.clone()
        };
        if merge {
            anyhow::ensure!(
                studio.path.is_some() && studio.p.addon,
                "Open an add-on project to merge garments."
            );
            studio.prepare_merge(source, Some(selection))
        } else {
            crate::Studio::prepare_cloth_import(&source, Some(selection))
        }
    }

    pub(super) fn folder(folder: PathBuf) -> Result<Self> {
        let source =
            dct::folder_save(&folder)?.context("Choose a folder containing a .dctproj save")?;
        let mut versions = vec![source.clone()];
        let auto = folder.join("lastautobackup.dctproj");
        if !source
            .file_name()
            .is_some_and(|n| n.eq_ignore_ascii_case("lastautobackup.dctproj"))
            && crate::project::store::unlinked(&auto)?.is_some_and(|m| m.is_file())
        {
            versions.push(auto);
        }
        for path in dct::backups(&folder)? {
            if path != source {
                versions.push(path);
            }
        }
        let mut picker = Self::load(source, versions.len() > 1)?;
        picker.versions = versions;
        picker.folder = Some(folder);
        Ok(picker)
    }
    pub(super) fn open(source: PathBuf) -> Result<Self> {
        Self::load(source, false)
    }
    fn load(source: PathBuf, allow_navigation: bool) -> Result<Self> {
        let modified = source.metadata()?.modified()?;
        let mut unreadable = false;
        let (entries, settings, digest) = if source
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
        {
            let (entries, digest) = grzy::picker_entries(&source, Entry::new)?;
            (entries, Default::default(), Some(digest))
        } else {
            match dct::picker_entries(&source, Entry::new) {
                Ok((entries, settings, digest)) => (entries, settings, Some(digest)),
                Err(_) if allow_navigation => {
                    crate::progress::checkpoint()?;
                    unreadable = true;
                    (Vec::new(), Default::default(), None)
                }
                Err(error) => return Err(error),
            }
        };
        Ok(Self {
            source,
            folder: None,
            versions: Vec::new(),
            unreadable,
            settings,
            show_settings: false,
            reveal_settings: true,
            settings_row: 0,
            modified,
            digest,
            visible: (0..entries.len()).collect(),
            entries,
            selected: BTreeSet::new(),
            query: String::new(),
            reviewing: false,
            cursor: 0,
            reveal: true,
        })
    }
    fn review(&mut self) {
        if self.reviewing {
            self.reviewing = false;
            self.filter();
        } else if !self.selected.is_empty() {
            self.reviewing = true;
            self.visible = self.selected.iter().copied().collect();
            self.cursor = 0;
            self.reveal = true;
        }
    }
    fn clear_visible(&mut self) {
        for index in &self.visible {
            self.selected.remove(index);
        }
        if self.reviewing {
            self.review();
        }
    }
    fn toggle(&mut self, row: usize) {
        let Some(&index) = self.visible.get(row) else {
            return;
        };
        self.cursor = row;
        if !self.selected.insert(index) {
            self.selected.remove(&index);
            if self.reviewing {
                self.visible.remove(row);
                if self.visible.is_empty() {
                    self.review();
                } else {
                    self.cursor = row.min(self.visible.len() - 1);
                }
            }
        }
    }
    fn filter(&mut self) {
        let query = self.query.to_lowercase();
        self.visible = self
            .entries
            .iter()
            .enumerate()
            .filter_map(|(i, row)| row.matches(&query).then_some(i))
            .collect();
        self.cursor = 0;
        self.reveal = true;
    }
}
fn accepts_picker_key(event: &KeyDownEvent) -> bool {
    let key = &event.keystroke;
    if key.modifiers == gpui::Modifiers::control() {
        return !event.is_held && matches!(key.key.as_str(), "space" | "a" | "d");
    }
    // Removing a reviewed row moves its successor under the cursor.
    // A repeat must never act on that new row or change modes again.
    review_key(event, true).is_some()
        && !(event.is_held && matches!(key.key.as_str(), "space" | "tab" | "insert"))
}

impl Studio {
    pub(super) fn pick_durty(&mut self, a: crate::Action) -> Result<()> {
        use crate::Action::*;
        if matches!(a, PickDurty) {
            if let Some(prepared) = Self::choose_cloth_import(a)? {
                self.accept_import(prepared)?;
            }
            return Ok(());
        }
        if matches!(a, DurtyImport | DurtyMerge) {
            let p = self
                .durty_picker
                .as_ref()
                .context("Choose a Durty or grzy project")?;
            if let Some(prepared) = p.prepare_selected(self, matches!(a, DurtyMerge))? {
                self.accept_import(prepared)?;
            }
            return Ok(());
        }
        let p = self
            .durty_picker
            .as_mut()
            .context("Choose a Durty or grzy project")?;
        match a {
            DurtyCancel => self.durty_picker = None,
            DurtyVersion(i) => {
                anyhow::ensure!(
                    p.selected.is_empty(),
                    "Clear the selection before changing saves."
                );
                let path = p.versions.get(i).context("Unknown Durty save")?.clone();
                let mut next = Picker::load(path, true)?;
                next.versions = std::mem::take(&mut p.versions);
                next.folder = p.folder.take();
                *p = next;
            }
            DurtyRow(row) => p.toggle(row),
            DurtyReview => p.review(),
            DurtySettings => p.show_settings = !p.show_settings && !p.settings.lines.is_empty(),
            DurtyClearVisible => p.clear_visible(),
            DurtyAll(true) => p.selected.extend(p.visible.iter().copied()),
            DurtyAll(false) => {
                p.selected.clear();
                if p.reviewing {
                    p.review();
                }
            }
            _ => unreachable!(),
        }
        Ok(())
    }
    pub(super) fn durty_key(&mut self, e: &KeyDownEvent, cx: &mut Context<Self>) {
        use crate::Action::*;
        if !accepts_picker_key(e) {
            return;
        }
        let p = self.durty_picker.as_mut().unwrap();
        let key = &e.keystroke;
        if matches!(key.key.as_str(), "left" | "right") && p.selected.is_empty() {
            if let Some(i) = p.versions.iter().position(|path| path == &p.source) {
                let next = if key.key == "left" {
                    i.checked_sub(1)
                } else {
                    Some(i + 1)
                };
                if let Some(index) = next.filter(|&index| index < p.versions.len()) {
                    self.act(DurtyVersion(index), cx);
                }
            }
            return;
        }
        if p.unreadable && key.key != "escape" {
            return;
        }
        if p.show_settings && matches!(key.key.as_str(), "pageup" | "pagedown") {
            p.settings_row = if key.key == "pageup" {
                p.settings_row.saturating_sub(4)
            } else {
                (p.settings_row + 4).min(p.settings.lines.len().saturating_sub(1))
            };
            p.reveal_settings = true;
            cx.notify();
            return;
        }
        let end = p.visible.len().saturating_sub(1);
        let action = match key.key.as_str() {
            "escape" if p.show_settings => DurtySettings,
            "escape" => DurtyCancel,
            "f2" if !p.settings.lines.is_empty() => DurtySettings,
            "insert" if self.path.is_some() && self.p.addon => DurtyMerge,
            "enter" => DurtyImport,
            "tab" => DurtyReview,
            "space" if p.reviewing || p.query.is_empty() || key.modifiers.control => {
                DurtyRow(p.cursor)
            }
            "d" if key.modifiers.control => DurtyClearVisible,
            "a" if key.modifiers.control => DurtyAll(true),
            k => {
                match k {
                    "down" => p.cursor = (p.cursor + 1).min(end),
                    "up" => p.cursor = p.cursor.saturating_sub(1),
                    "home" => p.cursor = 0,
                    "end" => p.cursor = end,
                    "pageup" => p.cursor = p.cursor.saturating_sub(10),
                    "pagedown" => p.cursor = (p.cursor + 10).min(end),
                    _ if p.reviewing => return,
                    "space" if p.query.len() < 128 => {
                        p.query.push(' ');
                        p.filter();
                    }
                    "backspace" => {
                        p.query.pop();
                        p.filter();
                    }
                    _ if !key.modifiers.control && !key.modifiers.alt => {
                        let text = key.key_char.as_deref().unwrap_or(k);
                        if text.chars().count() == 1 && p.query.len() < 128 {
                            p.query.push_str(text);
                            p.filter();
                        }
                    }
                    _ => return,
                }
                p.reveal = true;
                cx.notify();
                return;
            }
        };
        self.act(action, cx);
    }
    pub(super) fn durty_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        use crate::Action::*;
        let scroll = window
            .use_state(cx, |_, _| UniformListScrollHandle::default())
            .read(cx)
            .clone();
        let settings_scroll = window
            .use_state(cx, |_, _| UniformListScrollHandle::default())
            .read(cx)
            .clone();
        let p = self.durty_picker.as_mut().unwrap();
        if p.show_settings && std::mem::take(&mut p.reveal_settings) {
            settings_scroll.scroll_to_item(p.settings_row, ScrollStrategy::Top);
        }
        if std::mem::take(&mut p.reveal) && !p.visible.is_empty() {
            scroll.scroll_to_item(p.cursor, ScrollStrategy::Center);
        }
        let panel = col()
            .p_6()
            .gap_3()
            .flex_1()
            .min_h_0()
            .child(
                row()
                    .gap_3()
                    .child(div().text_2xl().child("Select garments and artwork"))
                    .when(!p.settings.lines.is_empty(), |r| {
                        r.child(Self::button(
                            "Source settings   F2",
                            DurtySettings,
                            p.show_settings,
                            cx,
                        ))
                        .when(p.settings.disabled > 0, |r| {
                            r.child(
                                div()
                                    .text_color(rgb(0xffcf79))
                                    .child(format!("{} off in Durty", p.settings.disabled)),
                            )
                        })
                    }),
            )
            .when(p.show_settings, |panel| {
                panel.child(
                    col()
                        .gap_1()
                        .child(note(
                            "Durty values only · Studio keeps its own checks · PgUp/PgDn to scroll",
                        ))
                        .child(
                            uniform_list(
                                "durty-source-settings",
                                p.settings.lines.len(),
                                cx.processor(|s, range: std::ops::Range<usize>, _, _| {
                                    let Some(p) = s.durty_picker.as_ref() else {
                                        return Vec::new();
                                    };
                                    range
                                        .filter_map(|i| p.settings.lines.get(i))
                                        .map(|line| div().h_6().child(line.clone()))
                                        .collect()
                                }),
                            )
                            .track_scroll(&settings_scroll)
                            .h(px(24. * p.settings.lines.len().min(5) as f32)),
                        ),
                )
            })
            .when(!p.versions.is_empty(), |panel| {
                let i = p
                    .versions
                    .iter()
                    .position(|path| path == &p.source)
                    .unwrap_or(0);
                panel.child(
                    row()
                        .gap_2()
                        .child(note(
                            p.source
                                .file_name()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .into_owned(),
                        ))
                        .when(i > 0, |r| {
                            r.child(Self::button("Newer save", DurtyVersion(i - 1), false, cx))
                        })
                        .when(i + 1 < p.versions.len(), |r| {
                            r.child(Self::button("Older save", DurtyVersion(i + 1), false, cx))
                        }),
                )
            });
        if p.unreadable {
            return panel
                .child(note(
                    "Cannot preview this save. Use ← or → to choose another version.",
                ))
                .child(row().child(Self::button("Cancel   Esc", DurtyCancel, false, cx)));
        }
        panel
            .child(
                row()
                    .gap_2()
                    .child(div().flex_1().overflow_hidden().child(if p.reviewing {
                        "Selected garments".to_string()
                    } else if p.query.is_empty() {
                        "Search name, category, tag or creator".to_string()
                    } else {
                        format!("Search · {}", p.query)
                    }))
                    .child(note(format!(
                        "{} shown · {} selected",
                        p.visible.len(),
                        p.selected.len()
                    )))
                    .when(!p.reviewing, |r| {
                        r.child(Self::button("Select visible", DurtyAll(true), false, cx))
                            .when(!p.query.is_empty(), |r| {
                                r.child(Self::button("Clear visible", DurtyClearVisible, false, cx))
                            })
                    })
                    .when(!p.selected.is_empty(), |r| {
                        r.child(Self::button(
                            if p.reviewing {
                                "Back to search"
                            } else {
                                "Review selected"
                            },
                            DurtyReview,
                            p.reviewing,
                            cx,
                        ))
                    })
                    .child(Self::button("Clear all", DurtyAll(false), false, cx)),
            )
            .child(
                uniform_list(
                    "durty-rows",
                    p.visible.len(),
                    cx.processor(|s, range: std::ops::Range<usize>, _, cx| {
                        let Some(p) = s.durty_picker.as_ref() else {
                            return Vec::new();
                        };
                        range
                            .filter_map(|k| {
                                let &i = p.visible.get(k)?;
                                let entry = &p.entries[i];
                                let checked = p.selected.contains(&i);
                                Some(
                                    row()
                                        .id(("durty-row", i))
                                        .p_2()
                                        .gap_3()
                                        .when(k == p.cursor, |r| r.bg(rgb(0x284660)))
                                        .child(Self::button(
                                            if checked { "✓ Selected" } else { "Select" },
                                            DurtyRow(k),
                                            checked,
                                            cx,
                                        ))
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .truncate()
                                                .child(entry.title.clone()),
                                        )
                                        .child(note(entry.detail.clone())),
                                )
                            })
                            .collect()
                    }),
                )
                .track_scroll(&scroll)
                .flex_1()
                .min_h_0(),
            )
            .child(
                row()
                    .gap_2()
                    .child(
                        note(if p.reviewing {
                            "Space Remove   Tab Back"
                        } else if p.query.is_empty() {
                            "Space Select   Ctrl+A All   Tab Review"
                        } else {
                            "Ctrl+Space Select   Ctrl+A Visible   Tab Review"
                        })
                        .flex_1(),
                    )
                    .child(Self::button("Cancel   Esc", DurtyCancel, false, cx))
                    .when(
                        self.path.is_some() && self.p.addon && !p.selected.is_empty(),
                        |r| r.child(Self::button("Merge into copy   Ins", DurtyMerge, false, cx)),
                    )
                    .when(!p.selected.is_empty(), |r| {
                        r.child(Self::button(
                            "Import selected   Enter",
                            DurtyImport,
                            true,
                            cx,
                        ))
                    }),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::Picker;
    use crate::dct;
    #[test]
    fn held_picker_keys_only_repeat_text_and_navigation() {
        let accepts = |name, is_held| {
            super::accepts_picker_key(&gpui::KeyDownEvent {
                keystroke: gpui::Keystroke::parse(name).unwrap(),
                is_held,
                prefer_character_input: false,
            })
        };
        for key in [
            "space",
            "ctrl-space",
            "ctrl-a",
            "ctrl-d",
            "tab",
            "insert",
            "enter",
            "escape",
            "f2",
        ] {
            assert!(accepts(key, false), "{key}");
            assert!(!accepts(key, true), "{key}");
        }
        for key in ["down", "up", "pageup", "backspace", "m", "shift-w"] {
            assert!(accepts(key, true), "{key}");
        }
        for key in ["alt-left", "ctrl-enter", "shift-insert", "ctrl-alt-d"] {
            assert!(!accepts(key, false), "{key}");
        }
    }

    #[test]
    fn unreadable_primary_keeps_auto_and_dated_versions_available() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let primary = root.join("main.dctproj");
        let auto = root.join("lastautobackup.dctproj");
        let dated = root.join("backups/backup_2026-12-19_15-40-46.dctproj");
        std::fs::create_dir(root.join("backups"))?;
        std::fs::create_dir(root.join("data"))?;
        for path in [&primary, &auto, &dated] {
            std::fs::write(path, b"truncated")?;
        }
        assert!(Picker::open(primary.clone()).is_err());
        let mut picker = Picker::folder(root.to_owned())?;
        assert_eq!(dct::backup_root(&auto)?, Some(root.join("data")));
        assert_eq!(picker.versions, vec![primary, auto, dated]);
        assert!(picker.unreadable);
        picker.toggle(0);
        assert!(picker.selected.is_empty());
        Ok(())
    }

    use anyhow::Result;
    #[test]
    fn selected_indices_reject_reordered_save_even_with_original_timestamp() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let root = temp.path();
        let path = root.join("save.json");
        let row = |name| {
            serde_json::json!({
                "TypeName":"jbib","SexName":"female","Number":0,"FilePath":name,
                "Textures":[{"FilePath":"missing.ytd","TxtNumber":0}]
            })
        };
        let mut save = serde_json::json!({"Addons":[{"Name":"Summer",
            "Drawables":[row("blue.ydd"),row("pink.ydd")]}]});
        std::fs::write(&path, serde_json::to_vec(&save)?)?;
        let picker = Picker::open(path.clone())?;
        let len = path.metadata()?.len();
        save["Addons"][0]["Drawables"]
            .as_array_mut()
            .unwrap()
            .reverse();
        std::fs::write(&path, serde_json::to_vec(&save)?)?;
        std::fs::File::options()
            .write(true)
            .open(&path)?
            .set_modified(picker.modified)?;
        assert_eq!(path.metadata()?.len(), len);
        assert_eq!(path.metadata()?.modified()?, picker.modified);
        let selected = super::Selection {
            indices: Some(&[0]),
            reviewed: picker.digest,
        };
        let full = super::Selection {
            indices: None,
            reviewed: picker.digest,
        };
        let error = crate::grzy::read_selected(&path, root, root, false, Some(full), false)
            .err()
            .unwrap();
        assert!(error.to_string().contains("Project changed"));
        let result = crate::grzy::read_selected_with_relocation(
            &path,
            root,
            root,
            Some(selected),
            |_| panic!("unexpected reservation"),
            |_, _| panic!("unexpected relocation"),
        );
        assert!(
            result
                .err()
                .unwrap()
                .to_string()
                .contains("Project changed")
        );
        Ok(())
    }

    #[test]
    fn picker_finds_texture_names_before_linking_assets() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let source = temp.path().join("save.json");
        let row = |number, name| {
            serde_json::json!({
                "TypeName":"jbib","SexName":"female","Number":number,"Tags":[if number==1 {"Winter"}else{"Spring"}],"FilePath":"missing.ydd",
                "Textures":[{"FilePath":"missing.ytd","TxtNumber":0,"DisplayName":name}]
            })
        };
        let save = serde_json::json!({"Addons":[{"Name":"Summer","Drawables":[row(0,"Blue"),row(1,"Été vert")]}]});
        std::fs::write(&source, serde_json::to_vec(&save)?)?;
        let mut picker = Picker::open(source)?;
        assert!(picker.settings.lines.is_empty());
        picker.query = "summer ÉTÉ winter".into();
        picker.filter();
        assert_eq!(picker.visible, [1]);
        picker.selected.extend([0, 1]);
        picker.clear_visible();
        assert_eq!(picker.selected.iter().copied().collect::<Vec<_>>(), [0]);
        picker.toggle(0);
        picker.review();
        assert_eq!(picker.visible, [0, 1]);
        picker.toggle(1);
        assert_eq!(picker.cursor, 0);
        assert_eq!(picker.visible, [0]);
        picker.review();
        assert_eq!(picker.visible, [1]);
        picker.review();
        picker.toggle(0);
        assert!(!picker.reviewing && picker.selected.is_empty());
        assert_eq!(picker.visible, [1]);
        Ok(())
    }
}
