use super::*;
use project::Details;

pub(super) const CAP_FIELD: usize = 4;
const BYTES_PER_MB: u64 = 1_000_000;

pub(super) fn cap_mb(bytes: u64) -> String {
    let whole = bytes / BYTES_PER_MB;
    let fraction = bytes % BYTES_PER_MB;
    if fraction == 0 {
        whole.to_string()
    } else {
        format!("{whole}.{fraction:06}")
            .trim_end_matches('0')
            .to_owned()
    }
}

fn cap_bytes(text: &str) -> Result<Option<u64>> {
    if text.is_empty() {
        return Ok(None);
    }
    let (whole, fraction) = text.split_once('.').unwrap_or((text, ""));
    let invalid = || {
        anyhow::anyhow!(
            "Enter a positive size in MB with up to six decimal places, or leave it blank."
        )
    };
    let whole = if whole.is_empty() {
        0
    } else {
        whole.parse::<u64>().map_err(|_| invalid())?
    };
    let fraction_bytes = if fraction.is_empty() {
        0
    } else {
        let fraction_value = fraction.parse::<u64>().map_err(|_| invalid())?;
        fraction_value * 10_u64.pow(6 - fraction.len() as u32)
    };
    whole
        .checked_mul(BYTES_PER_MB)
        .and_then(|bytes| bytes.checked_add(fraction_bytes))
        .filter(|&bytes| bytes > 0)
        .map(Some)
        .ok_or_else(invalid)
}

pub(super) struct Draft {
    fields: [String; 5],
    tattoo: Option<usize>,
    field: usize,
    cursor: usize,
    selected: bool,
}

impl Draft {
    pub(super) fn text(&self, field: usize) -> &str {
        &self.fields[field]
    }
    fn project_values(&self) -> Details {
        let [title, author, version, notes, _] = self.fields.clone();
        Details {
            title,
            author,
            version,
            notes,
        }
    }
    fn tattoo_values(&self, original: &tattoo::TattooSpec) -> Result<tattoo::TattooSpec> {
        let [name, collection, id, cost, _] = &self.fields;
        anyhow::ensure!(!name.is_empty(), "Enter a preset name.");
        let mut spec = original.clone();
        spec.name = name.clone();
        spec.collection = (!collection.is_empty()).then(|| collection.clone());
        spec.checked_collection()?;
        spec.shop_id =
            if id.is_empty() {
                None
            } else {
                Some(id.parse().map_err(|_| {
                    anyhow::anyhow!("Shop ID must be a whole number up to 4294967295.")
                })?)
            };
        spec.cost = cost
            .parse()
            .map_err(|_| anyhow::anyhow!("Enter a whole price up to 4294967295."))?;
        Ok(spec)
    }
    fn focus(&mut self, field: usize) {
        self.field = field;
        self.cursor = self.text(field).len();
        self.selected = false;
    }
    fn insert(&mut self, input: &str, back: bool, delete: bool) -> Result<()> {
        let text = self.text(self.field);
        let start = if self.selected {
            0
        } else if back {
            text[..self.cursor]
                .char_indices()
                .next_back()
                .map_or(0, |(i, _)| i)
        } else {
            self.cursor
        };
        let end = if self.selected {
            text.len()
        } else if delete {
            self.cursor + text[self.cursor..].chars().next().map_or(0, char::len_utf8)
        } else {
            self.cursor
        };
        let mut next = text.to_owned();
        next.replace_range(start..end, input);
        if self.tattoo.is_some() {
            anyhow::ensure!(
                next.len() <= [48, 128, 10, 10][self.field],
                "Field is too long."
            );
            anyhow::ensure!(
                next.bytes().all(|b| match self.field {
                    0 => b.is_ascii_alphanumeric() || b == b'_',
                    1 => b.is_ascii_alphanumeric() || b"_-".contains(&b),
                    _ => b.is_ascii_digit(),
                }),
                "Use letters, digits and underscores for names. IDs and prices use digits only."
            );
        }
        if self.field == CAP_FIELD {
            let (whole, fraction) = next.split_once('.').unwrap_or((&next, ""));
            anyhow::ensure!(
                whole.bytes().all(|b| b.is_ascii_digit())
                    && fraction.bytes().all(|b| b.is_ascii_digit())
                    && fraction.len() <= 6
                    && next.len() <= 21,
                "Use digits and up to six decimal places for MB."
            );
        }
        let prev = std::mem::replace(&mut self.fields[self.field], next);
        if self.tattoo.is_none()
            && let Err(e) = self.project_values().validate()
        {
            self.fields[self.field] = prev;
            return Err(e);
        }
        self.cursor = start + input.len();
        self.selected = false;
        Ok(())
    }
    fn for_project(project: &project::Project, focus_cap: bool) -> Self {
        let mut draft = Self {
            fields: [
                project.details.title.clone(),
                project.details.author.clone(),
                project.details.version.clone(),
                project.details.notes.clone(),
                project
                    .resource_size_cap_bytes
                    .map(cap_mb)
                    .unwrap_or_default(),
            ],
            tattoo: None,
            field: 0,
            cursor: 0,
            selected: false,
        };
        draft.focus(if focus_cap { CAP_FIELD } else { 0 });
        draft.selected = focus_cap;
        draft
    }
}

impl Studio {
    pub(super) fn show_details(&mut self, focus_cap: bool) {
        self.details = Some(Draft::for_project(&self.p, focus_cap));
        self.message = "Tab changes field · Ctrl+A selects text · Ctrl+Enter applies".into();
    }

    pub(super) fn show_tattoo_details(&mut self, index: usize) -> Result<()> {
        let spec = &self
            .p
            .tattoos
            .get(index)
            .ok_or_else(|| anyhow::anyhow!("Select a saved tattoo."))?
            .spec;
        self.details = Some(Draft {
            fields: [
                spec.name.clone(),
                spec.collection.clone().unwrap_or_default(),
                spec.shop_id.map(|id| id.to_string()).unwrap_or_default(),
                spec.cost.to_string(),
                String::new(),
            ],
            tattoo: Some(index),
            field: 0,
            cursor: spec.name.len(),
            selected: true,
        });
        self.message = "Tab changes field · Ctrl+Enter applies".into();
        Ok(())
    }
    pub(super) fn finish_details(&mut self, apply: bool) -> Result<()> {
        let Some(draft) = self.details.as_ref() else {
            return Ok(());
        };
        if !apply {
            self.details = None;
            self.message = "Changes cancelled.".into();
            return Ok(());
        }
        if let Some(index) = draft.tattoo {
            let old = &self.p.tattoos[index].spec;
            let next = draft.tattoo_values(old)?;
            let selected = self.tools.tattoo.identity() == old.identity();
            let mut designs = self.p.tattoos.clone();
            designs[index].spec = next.clone();
            tattoo::validate_identities(&designs)?;
            if selected {
                self.tools.tattoo.name = next.name.clone();
                self.tools.tattoo.collection = next.collection.clone();
                self.tools.tattoo.shop_id = next.shop_id;
                self.tools.tattoo.cost = next.cost;
            }
            if (old.name.as_str(), &old.collection, old.shop_id, old.cost)
                != (
                    next.name.as_str(),
                    &next.collection,
                    next.shop_id,
                    next.cost,
                )
            {
                self.edit();
                self.p.tattoos[index].spec = next;
            }
            self.message = "Tattoo details applied. Ctrl+S to save.".into();
        } else {
            let value = draft.project_values();
            value.validate()?;
            let cap = cap_bytes(draft.text(CAP_FIELD))?;
            if self.p.details != value || self.p.resource_size_cap_bytes != cap {
                self.edit();
                self.p.details = value;
                self.p.resource_size_cap_bytes = cap;
                self.message = "Project details updated. Ctrl+S to save.".into();
            } else {
                self.message = "Project details unchanged.".into();
            }
        }
        self.details = None;
        Ok(())
    }

    pub(super) fn details_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let k = &event.keystroke;
        let ctrl = k.modifiers.control;
        let Some(draft) = self.details.as_mut() else {
            return;
        };
        let text = draft.text(draft.field);
        let field_count = if draft.tattoo.is_some() { 4 } else { 5 };
        let mut paste = String::new();
        let input = match k.key.as_str() {
            "escape" => {
                self.act(Action::FinishDetails(false), cx);
                return;
            }
            "enter"
                if ctrl
                    || draft.field == CAP_FIELD
                    || (draft.tattoo.is_some() && draft.field == 3) =>
            {
                self.act(Action::FinishDetails(true), cx);
                return;
            }
            "tab" | "enter" if k.key == "tab" || draft.field != 3 => {
                draft.focus(
                    (draft.field
                        + if k.modifiers.shift {
                            field_count - 1
                        } else {
                            1
                        })
                        % field_count,
                );
                None
            }
            "a" if ctrl => {
                draft.selected = true;
                None
            }
            "c" | "x" if ctrl && draft.selected => {
                cx.write_to_clipboard(ClipboardItem::new_string(text.to_owned()));
                (k.key == "x").then_some("")
            }
            "v" if ctrl => {
                let Some(value) = cx.read_from_clipboard().and_then(|e| e.text()) else {
                    return;
                };
                paste.push_str(&value.replace("\r\n", "\n").replace('\r', "\n"));
                Some(paste.as_str())
            }
            "left" | "right" | "home" | "end" => {
                draft.cursor = match k.key.as_str() {
                    "home" => 0,
                    "end" => text.len(),
                    "left" => text[..draft.cursor]
                        .char_indices()
                        .next_back()
                        .map_or(0, |(i, _)| i),
                    _ => {
                        draft.cursor
                            + text[draft.cursor..]
                                .chars()
                                .next()
                                .map_or(0, char::len_utf8)
                    }
                };
                draft.selected = false;
                None
            }
            _ if ctrl || k.modifiers.alt => return,
            "backspace" | "delete" => Some(""),
            "enter" => Some("\n"),
            "space" => Some(" "),
            key => k
                .key_char
                .as_deref()
                .or_else(|| (key.chars().count() == 1).then_some(key)),
        };
        if let Some(value) = input {
            self.message = match draft.insert(value, k.key == "backspace", k.key == "delete") {
                Ok(()) => "Tab changes field · Ctrl+Enter applies".into(),
                Err(e) => e.to_string(),
            };
        }
        cx.notify();
    }

    pub(super) fn details_panel(&self, cx: &mut Context<Self>) -> Div {
        let draft = self.details.as_ref().unwrap();
        let ink = draft.tattoo.is_some();
        let labels: &[&str] = if ink {
            &[
                "Preset name",
                "Collection (blank for automatic)",
                "Shop ID (blank for automatic)",
                "Price",
            ]
        } else {
            &[
                "Title",
                "Author",
                "Version",
                "Notes",
                "FiveM resource size cap (MB, blank for no cap)",
            ]
        };
        let mut form = col()
            .w(px(580.))
            .p_4()
            .child(
                div()
                    .text_2xl()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(if ink {
                        "Tattoo details"
                    } else {
                        "Project details"
                    }),
            )
            .child(note(if ink {
                "Changing names or IDs can affect scripts that use them."
            } else {
                "Title, author, version and notes are saved with the project and project ZIP."
            }));
        for (field, label) in labels.iter().enumerate() {
            let active = field == draft.field;
            let mut value = draft.text(field).to_owned();
            if active && !draft.selected {
                value.insert(draft.cursor, '▏');
            }
            form = form.child(
                col().gap_1().child(note(*label)).child(
                    div()
                        .id(("project-detail", field))
                        .cursor_pointer()
                        .border_1()
                        .rounded_md()
                        .px_3()
                        .py_2()
                        .min_h(px(if field == 3 && !ink { 96. } else { 38. }))
                        .border_color(rgb(if active { 0xff78cf } else { 0x665966 }))
                        .bg(rgb(if active && draft.selected {
                            ACTIVE
                        } else {
                            PANEL
                        }))
                        .child(value)
                        .on_click(cx.listener(move |s, _, _, cx| {
                            if let Some(draft) = s.details.as_mut() {
                                draft.focus(field);
                            }
                            cx.notify();
                        })),
                ),
            );
        }
        let actions = row()
            .justify_end()
            .child(Self::button(
                "Cancel   Esc",
                Action::FinishDetails(false),
                false,
                cx,
            ))
            .child(Self::button(
                "Apply   Ctrl+Enter",
                Action::FinishDetails(true),
                true,
                cx,
            ));
        col()
            .flex_1()
            .min_h_0()
            .items_center()
            .child(
                div()
                    .id("details-scroll")
                    .overflow_y_scroll()
                    .flex_1()
                    .min_h_0()
                    .child(form),
            )
            .child(actions.w(px(580.)).pb_3())
    }
}

#[cfg(test)]
mod tests {
    use super::Draft;

    #[test]
    fn editing_only_the_cap_preserves_the_saved_author() -> anyhow::Result<()> {
        for author in ["", "grzyClothTool", "GRZYCLOTHTOOL", "Éloïse"] {
            let mut project = crate::project::Project::default();
            project.details.author = author.into();
            project.resource_size_cap_bytes = Some(500_000);
            let mut draft = Draft::for_project(&project, true);
            draft.insert("1.25", false, false)?;
            assert_eq!(
                super::cap_bytes(draft.text(super::CAP_FIELD))?,
                Some(1_250_000)
            );
            assert_eq!(draft.project_values(), project.details);
        }
        Ok(())
    }

    #[test]
    fn edits_unicode_and_rejects_invalid_paste_atomically() {
        let mut draft = Draft {
            fields: Default::default(),
            tattoo: None,
            field: 0,
            cursor: 0,
            selected: false,
        };
        draft.insert("A🎨", false, false).unwrap();
        draft.insert("", true, false).unwrap();
        assert_eq!(draft.fields[0], "A");
        draft.selected = true;
        assert!(draft.insert("bad\nname", false, false).is_err());
        assert_eq!(draft.fields[0], "A");
        draft.focus(3);
        draft.insert("Line one\nLine two", false, false).unwrap();
        assert!(draft.insert(&"x".repeat(4097), false, false).is_err());
        assert_eq!(draft.fields[3], "Line one\nLine two");
    }
    #[test]
    fn tattoo_details_validation() -> anyhow::Result<()> {
        use crate::tattoo;
        let mut draft = Draft {
            fields: ["ink".into(), "".into(), "".into(), "100".into(), "".into()],
            tattoo: Some(0),
            cursor: 0,
            field: 0,
            selected: false,
        };
        let spec = tattoo::TattooSpec::default();
        let auto = draft.tattoo_values(&spec)?;
        assert_eq!((auto.collection, auto.shop_id), (None, None));
        draft.focus(1);
        assert!(draft.insert("../bad", false, false).is_err());
        draft.insert("new_group", false, false)?;
        draft.focus(2);
        draft.insert("4294967296", false, false)?;
        assert!(draft.tattoo_values(&spec).is_err());
        draft.selected = true;
        draft.insert("500", false, false)?;
        let changed = draft.tattoo_values(&spec)?;
        assert_eq!(changed.collection.as_deref(), Some("new_group"));
        assert_eq!(changed.shop_id, Some(500));
        Ok(())
    }
}
