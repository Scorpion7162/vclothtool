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
    fields: [ui::TextInput; 5],
    tattoo: Option<usize>,
    field: usize,
    notes: NotesLayout,
}

#[derive(Default)]
struct NotesLayout {
    layout: Option<Entity<std::cell::RefCell<TextLayout>>>,
    end_of_row: bool,
    preferred_x: Option<Pixels>,
}

// A soft wrap shares one byte offset between the previous row's end and the next row's start.
fn notes_origin(layout: &TextLayout, cursor: usize, end_of_row: bool) -> Option<Point<Pixels>> {
    let mut p = layout.position_for_index(cursor)?;
    if !end_of_row && cursor < layout.len() && p.x > layout.bounds().left() {
        let start = point(layout.bounds().left(), p.y + layout.line_height() * 1.5);
        if layout.index_for_position(start).unwrap_or_else(|i| i) == cursor {
            p.x = start.x;
            p.y += layout.line_height();
        }
    }
    Some(p)
}

impl NotesLayout {
    fn navigate(&mut self, input: &mut ui::TextInput, key: &str, shift: bool, cx: &App) {
        let Some(layout) = &self.layout else { return };
        let layout = layout.read(cx).borrow();
        let Some(mut p) = notes_origin(&layout, input.cursor, self.end_of_row) else {
            return;
        };
        let h = layout.line_height();
        p.y += h * 0.5;
        match key {
            "home" => p.x = layout.bounds().left(),
            "end" => p.x = layout.bounds().right() + px(1.),
            _ => {
                p.x = *self.preferred_x.get_or_insert(p.x);
                p.y += if key == "up" { -h } else { h };
            }
        }
        let hit = layout.index_for_position(p);
        self.end_of_row = hit.is_err();
        let cursor = hit.unwrap_or_else(|i| i);
        let anchor = if shift {
            input.anchor.unwrap_or(input.cursor)
        } else {
            cursor
        };
        input.select(anchor, cursor);
    }
}

impl Draft {
    fn labels(&self) -> &'static [&'static str] {
        if self.tattoo.is_some() {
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
        }
    }

    pub(super) fn accessibility(&self, message: &str) -> String {
        format!(
            "{} details. {}. {}. {}{message}",
            if self.tattoo.is_some() {
                "Tattoo"
            } else {
                "Project"
            },
            self.labels()[self.field],
            self.text(self.field),
            if self.fields[self.field].selection().is_some() {
                "Selection active. "
            } else {
                ""
            }
        )
    }

    pub(super) fn text(&self, field: usize) -> &str {
        &self.fields[field].text
    }
    fn project_values(&self) -> Details {
        let [title, author, version, notes, _] = self.fields.each_ref().map(|f| f.text.clone());
        Details {
            title,
            author,
            version,
            notes,
        }
    }
    fn tattoo_values(&self, original: &tattoo::TattooSpec) -> Result<tattoo::TattooSpec> {
        let [name, collection, id, cost, _] = self.fields.each_ref().map(|f| &f.text);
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
        self.notes.end_of_row = false;
        self.notes.preferred_x = None;
        self.fields[self.field].anchor = None;
        self.field = field;
        let input = &mut self.fields[field];
        input.select(input.text.len(), input.text.len());
    }

    fn select_all(&mut self) {
        let input = &mut self.fields[self.field];
        input.select(0, input.text.len());
    }

    fn edit(&mut self, input: &str, back: bool, delete: bool) -> String {
        match self.insert(input, back, delete) {
            Ok(()) => "Tab changes field · Ctrl+Enter applies".into(),
            Err(e) => e.to_string(),
        }
    }

    fn insert(&mut self, input: &str, back: bool, delete: bool) -> Result<()> {
        let field = &self.fields[self.field];
        let text = &field.text;
        let (start, end) = field.selection().unwrap_or_else(|| {
            let mut start = field.cursor;
            let mut end = start;
            if back {
                start = ui::previous_grapheme(text, start);
            } else if delete {
                end = ui::next_grapheme(text, end);
            }
            (start, end)
        });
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
        let prev = std::mem::replace(&mut self.fields[self.field].text, next);
        if self.tattoo.is_none()
            && let Err(e) = self.project_values().validate()
        {
            self.fields[self.field].text = prev;
            return Err(e);
        }
        let field = &mut self.fields[self.field];
        let mut cursor = start + input.len();
        if ui::floor_grapheme(&field.text, cursor) != cursor {
            cursor = ui::next_grapheme(&field.text, cursor);
        }
        field.select(cursor, cursor);
        self.notes.end_of_row = false;
        self.notes.preferred_x = None;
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
            ]
            .map(ui::TextInput::new),
            tattoo: None,
            field: 0,
            notes: NotesLayout::default(),
        };
        draft.focus(if focus_cap { CAP_FIELD } else { 0 });
        if focus_cap {
            draft.select_all();
        }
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
        let mut draft = Draft {
            fields: [
                spec.name.clone(),
                spec.collection.clone().unwrap_or_default(),
                spec.shop_id.map(|id| id.to_string()).unwrap_or_default(),
                spec.cost.to_string(),
                String::new(),
            ]
            .map(ui::TextInput::new),
            tattoo: Some(index),
            field: 0,
            notes: NotesLayout::default(),
        };
        draft.select_all();
        self.details = Some(draft);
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
        let field = &draft.fields[draft.field];
        let field_count = draft.labels().len();
        let mut paste = String::new();
        if !matches!(k.key.as_str(), "up" | "down") {
            draft.notes.preferred_x = None;
        }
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
                draft.select_all();
                None
            }
            "c" | "x" if ctrl => {
                let Some((start, end)) = field.selection() else {
                    return;
                };
                cx.write_to_clipboard(ClipboardItem::new_string(field.text[start..end].to_owned()));
                (k.key == "x").then_some("")
            }
            "v" if ctrl => {
                let Some(value) = cx.read_from_clipboard().and_then(|e| e.text()) else {
                    return;
                };
                paste.push_str(&value.replace("\r\n", "\n").replace('\r', "\n"));
                Some(paste.as_str())
            }
            "up" | "down" | "home" | "end"
                if draft.field == 3 && draft.tattoo.is_none() && !ctrl && !k.modifiers.alt =>
            {
                draft
                    .notes
                    .navigate(&mut draft.fields[3], &k.key, k.modifiers.shift, cx);
                None
            }
            "left" | "right" | "home" | "end" => {
                draft.notes.end_of_row = false;
                draft.fields[draft.field].handle_key(event, || None, |_| {});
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
            self.message = draft.edit(value, k.key == "backspace", k.key == "delete");
        }
        cx.notify();
    }

    fn notes_input(
        input: &ui::TextInput,
        notes: &mut NotesLayout,
        active: bool,
        scroll: ScrollHandle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let cursor = input.cursor;
        let selected = input.selection().filter(|_| active);
        let text = StyledText::new(input.text.clone()).with_highlights(selected.map(|(a, b)| {
            (
                a..b,
                HighlightStyle {
                    color: Some(ui::on_accent().into()),
                    background_color: Some(rgb(ui::ACCENT).into()),
                    ..Default::default()
                },
            )
        }));
        let layout = text.layout().clone();
        let state = window.use_state(cx, |_, _| std::cell::RefCell::new(TextLayout::default()));
        state.read(cx).replace(layout.clone());
        notes.layout = Some(state);
        let end_of_row = notes.end_of_row;
        let last = window.use_state(cx, |_, _| std::cell::Cell::new(None));
        let current =
            active.then_some((cursor, end_of_row, input.text.len(), window.viewport_size()));
        let reveal = last.read(cx).replace(current) != current;
        let hit = {
            let layout = layout.clone();
            move |point| match layout.index_for_position(point) {
                Ok(index) => (index, false),
                Err(index) => (index, point.x > layout.bounds().left()),
            }
        };
        let down = hit.clone();
        let release = hit.clone();
        fn dragging(s: &mut Studio) -> Option<&mut Draft> {
            let draft = s.details.as_mut()?;
            (draft.tattoo.is_none() && draft.field == 3 && draft.fields[3].dragging)
                .then_some(draft)
        }
        div()
            .relative()
            .min_h(px(76.))
            .accessible_selection(input.anchor.unwrap_or(cursor), cursor)
            .accessible_text_run(layout.clone(), 0..input.text.len(), false)
            .accessible_text_scroll(scroll.clone(), end_of_row)
            .child(text)
            .when(active, |d| {
                d.child(
                    canvas(
                        |_, _, _| (),
                        move |_, _, window, _| {
                            let Some(origin) = notes_origin(&layout, cursor, end_of_row) else {
                                return;
                            };
                            let caret = Bounds::new(origin, size(px(2.), layout.line_height()));
                            if selected.is_none() {
                                window.paint_quad(fill(caret, rgb(ui::ACCENT_BORDER)));
                            }
                            // Follow the caret on edits without resetting manual scroll on repaint.
                            if reveal {
                                let viewport = scroll.bounds();
                                let delta = (viewport.top() - caret.top()).max(px(0.))
                                    + (viewport.bottom() - caret.bottom()).min(px(0.));
                                if delta != px(0.) {
                                    scroll.set_offset(scroll.offset() + point(px(0.), delta));
                                    window.request_animation_frame();
                                }
                            }
                        },
                    )
                    .absolute()
                    .size_full(),
                )
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |s, e: &MouseDownEvent, _, cx| {
                    let Some(draft) = s.details.as_mut().filter(|d| d.tattoo.is_none()) else {
                        return;
                    };
                    if draft.field != 3 {
                        draft.focus(3);
                    }
                    draft.notes.preferred_x = None;
                    draft.notes.end_of_row = false;
                    let input = &mut draft.fields[3];
                    if e.click_count >= 2 {
                        input.select(0, input.text.len());
                    } else {
                        let (index, end) = down(e.position);
                        draft.notes.end_of_row = end;
                        let anchor = if e.modifiers.shift {
                            input.anchor.unwrap_or(input.cursor)
                        } else {
                            index
                        };
                        input.select(anchor, index);
                        input.dragging = true;
                    }
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(move |s, e: &MouseMoveEvent, _, cx| {
                let Some(draft) = dragging(s) else { return };
                let input = &mut draft.fields[3];
                if e.pressed_button != Some(MouseButton::Left) {
                    input.dragging = false;
                    return;
                }
                let (index, end) = hit(e.position);
                if input.cursor != index || draft.notes.end_of_row != end {
                    draft.notes.end_of_row = end;
                    input.select(input.anchor.unwrap_or(input.cursor), index);
                    input.dragging = true;
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |s, _, _, _| {
                    if let Some(draft) = dragging(s) {
                        draft.fields[3].dragging = false;
                    }
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(move |s, e: &MouseUpEvent, _, cx| {
                    if let Some(draft) = dragging(s) {
                        let input = &mut draft.fields[3];
                        let (index, end) = release(e.position);
                        draft.notes.end_of_row = end;
                        input.select(input.anchor.unwrap_or(input.cursor), index);
                        cx.notify();
                    }
                }),
            )
    }

    pub(super) fn details_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let draft = self.details.as_mut().unwrap();
        let ink = draft.tattoo.is_some();
        let labels = draft.labels();
        // Two introductory children precede the field rows.
        let scroll = review_scroll(window, cx, labels.len(), draft.field + 2);
        let mut form = col()
            .w_full()
            .max_w(px(580.))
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
            let input = &draft.fields[field];
            let multiline = field == 3 && !ink;
            let content = if multiline {
                Self::notes_input(input, &mut draft.notes, active, scroll.clone(), window, cx)
            } else {
                input
                    .render("", active, cx, |s| {
                        let draft = s.details.as_mut()?;
                        Some(&mut draft.fields[draft.field])
                    })
                    .min_h(rems(1.))
                    .text_sm()
            }
            .when(!active || multiline, |d| {
                d.on_accessible_selection(cx.listener(
                    move |s, &(anchor, caret): &(usize, usize), _, cx| {
                        if let Some(draft) = &mut s.details
                            && field < draft.labels().len()
                        {
                            draft.focus(field);
                            draft.fields[field].select(anchor, caret);
                            cx.notify();
                        }
                    },
                ))
            });
            form = form.child(
                col().flex_none().gap_1().child(note(*label)).child(
                    div()
                        .id(("project-detail", field))
                        .accessible_name(*label)
                        .accessible_value(draft.text(field).to_owned())
                        .accessible_multiline(multiline)
                        .accessible_focused(active)
                        .on_accessible_value(cx.listener(move |s, text: &SharedString, _, cx| {
                            if let Some(draft) = &mut s.details
                                && field < draft.labels().len()
                            {
                                draft.focus(field);
                                draft.select_all();
                                let text = text.replace("\r\n", "\n").replace('\r', "\n");
                                s.message = draft.edit(&text, false, false);
                                cx.notify();
                            }
                        }))
                        .cursor_text()
                        .border_1()
                        .rounded_md()
                        .px_3()
                        .py_2()
                        .min_h(px(if multiline { 96. } else { 38. }))
                        .border_color(rgb(if active {
                            ui::FOCUS_RING
                        } else {
                            ui::BORDER_STRONG
                        }))
                        .bg(rgb(PANEL))
                        .child(content)
                        .on_click(cx.listener(move |s, _, _, cx| {
                            if let Some(draft) = s.details.as_mut()
                                && draft.field != field
                            {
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
            .accessible_scope()
            .flex_1()
            .min_h_0()
            .items_center()
            .child(
                form.id("details-scroll")
                    .track_scroll(&scroll)
                    .overflow_y_scroll()
                    .flex_1()
                    .min_h_0(),
            )
            .child(actions.w_full().max_w(px(580.)).pb_3())
    }
}

#[cfg(test)]
mod tests {
    use super::Draft;

    #[cfg(all(feature = "ui-tests", debug_assertions))]
    #[gpui::test]
    fn accessible_details_validate_replacements_and_reveal_focus(cx: &mut gpui::TestAppContext) {
        let (editor, view) = cx.add_window_view(|window, cx| {
            let mut studio = super::Studio::blank(cx.focus_handle());
            studio.focus.focus(window, cx);
            studio.path = Some("pack.vcloth".into());
            studio.show_details(false);
            studio
        });
        view.simulate_resize(gpui::size(gpui::px(800.), gpui::px(360.)));
        view.simulate_keystrokes("shift-tab");
        view.run_until_parked();
        let controls = view.update(|window, _| window.accessible_controls());
        let cap = controls
            .iter()
            .find(|c| c.focused && c.name.contains("size cap"))
            .unwrap();
        assert!(cap.writable);
        for input in ["1.25", "bad"] {
            view.simulate_event(gpui::AccessibleRequest {
                selection: None,
                id: cap.id,
                focus: false,
                value: Some(input.into()),
            });
        }
        editor.update(view, |studio, _| {
            let draft = studio.details.as_ref().unwrap();
            assert_eq!(draft.text(super::CAP_FIELD), "1.25");
            assert!(
                studio
                    .review_accessibility()
                    .unwrap()
                    .contains("Use digits")
            );
            assert_eq!(studio.p.resource_size_cap_bytes, None);
        });
    }

    #[cfg(feature = "ui-tests")]
    #[gpui::test]
    fn accessible_details_select_replace_and_cancel(cx: &mut gpui::TestAppContext) {
        let (editor, view) = cx.add_window_view(|window, cx| {
            let mut s = super::Studio::blank(cx.focus_handle());
            s.focus.focus(window, cx);
            s.path = Some("pack.vcloth".into());
            s.p.details.author = "Mélodie".into();
            s.p.details.notes = "Line 1\nLine 2".into();
            s.show_details(false);
            s
        });
        view.simulate_resize(gpui::size(gpui::px(1280.), gpui::px(900.)));
        view.run_until_parked();
        let author = |window: &mut gpui::Window, _: &mut gpui::App| {
            window
                .accessible_controls()
                .into_iter()
                .find(|c| c.name.as_str() == "Author")
                .unwrap()
        };
        let field = view.update(author);
        assert_eq!(field.selection, Some((8, 8)));
        assert!(!field.text_positions.is_empty());
        view.simulate_event(gpui::AccessibleRequest {
            id: field.id,
            focus: false,
            value: None,
            selection: Some(gpui::AccessibleSelection {
                text: field.value.unwrap(),
                anchor: 1,
                caret: 3,
                scroll_to_top: None,
            }),
        });
        let selected = view.update(author);
        assert!(selected.focused);
        assert_eq!(selected.selection, Some((1, 3)));
        view.simulate_keystrokes("a shift-left ctrl-x ctrl-v");
        assert_eq!(view.update(author).value.unwrap().as_str(), "Malodie");
        view.simulate_keystrokes("home shift-right shift-right");
        assert_eq!(view.update(author).selection, Some((0, 2)));
        view.simulate_keystrokes("delete tab tab shift-left z");
        editor.update(view, |s, _| {
            let draft = s.details.as_ref().unwrap();
            assert_eq!(draft.text(1), "lodie");
            assert_eq!(draft.text(3), "Line 1\nLine z");
            assert_eq!(s.p.details.author, "Mélodie");
        });
        view.simulate_keystrokes("escape");
        editor.update(view, |s, _| {
            assert!(s.details.is_none());
            assert_eq!(s.p.details.author, "Mélodie");
            assert_eq!(s.p.details.notes, "Line 1\nLine 2");
        });
    }

    #[cfg(feature = "ui-tests")]
    #[gpui::test]
    fn notes_select_across_lines_by_pointer_and_accessibility(cx: &mut gpui::TestAppContext) {
        use gpui::{Modifiers, MouseButton, point, px};
        let (editor, view) = cx.add_window_view(|window, cx| {
            let mut s = super::Studio::blank(cx.focus_handle());
            s.focus.focus(window, cx);
            s.path = Some("pack.vcloth".into());
            s.p.details.notes = format!("été\n{}", "wrapped words ".repeat(11));
            s.show_details(false);
            s
        });
        view.simulate_resize(gpui::size(px(1280.), px(900.)));
        view.run_until_parked();
        let notes = |window: &mut gpui::Window, _: &mut gpui::App| {
            window
                .accessible_controls()
                .into_iter()
                .find(|c| c.name.as_str() == "Notes")
                .unwrap()
        };
        let field = view.update(notes);
        assert!(field.text_rows.len() >= 3);
        let start = |i: usize| {
            let row = &field.text_rows[i];
            point(
                field.text_positions[row.positions.start].1 + px(1.),
                row.bounds.center().y,
            )
        };
        let first = start(0);
        let second = start(1);
        let third = start(2);
        view.simulate_mouse_down(first, MouseButton::Left, Modifiers::default());
        view.simulate_mouse_move(second, MouseButton::Left, Modifiers::default());
        view.simulate_mouse_up(second, MouseButton::Left, Modifiers::default());
        assert_eq!(view.update(notes).selection, Some((0, "été\n".len())));
        view.simulate_mouse_down(third, MouseButton::Left, Modifiers::shift());
        view.simulate_mouse_up(third, MouseButton::Left, Modifiers::shift());
        assert_eq!(
            view.update(notes).selection,
            Some((0, field.text_rows[2].start))
        );
        view.simulate_keystrokes("home shift-up");
        assert_eq!(
            view.update(notes).selection,
            Some((field.text_rows[2].start, field.text_rows[1].start))
        );
        view.simulate_keystrokes("end shift-home");
        assert_eq!(
            view.update(notes).selection,
            Some((field.text_rows[2].start, field.text_rows[1].start))
        );
        view.simulate_keystrokes("ctrl-home down down");
        let wrapped = field.text_rows[2].start;
        assert_eq!(view.update(notes).selection, Some((wrapped, wrapped)));
        view.simulate_keystrokes("ctrl-end");
        let end = field.value.as_ref().unwrap().len();
        assert_eq!(view.update(notes).selection, Some((end, end)));
        view.simulate_event(gpui::AccessibleRequest {
            id: field.id,
            focus: false,
            value: None,
            selection: Some(gpui::AccessibleSelection {
                text: field.value.unwrap(),
                anchor: 2,
                caret: 6,
                scroll_to_top: None,
            }),
        });
        assert_eq!(view.update(notes).selection, Some((2, 6)));
        view.simulate_keystrokes("z");
        assert!(view.update(notes).value.unwrap().starts_with("ézwrapped"));
        view.simulate_resize(gpui::size(px(800.), px(360.)));
        // TestWindow has no animation-frame callback for caret scroll after a resize.
        view.update(|window, cx| window.draw(cx).clear());
        let resized = view.update(notes);
        assert!(resized.focused);
        assert_eq!(resized.selection, Some((3, 3)));
        view.simulate_event(gpui::AccessibleRequest {
            id: resized.id,
            focus: false,
            value: Some("a\n".repeat(80).into()),
            selection: None,
        });
        view.update(|window, cx| window.draw(cx).clear());
        let long = view.update(notes);
        assert_eq!(long.selection, Some((160, 160)));
        assert_eq!(long.text_rows.len(), 81);
        assert!(
            !long.text_rows.last().unwrap().positions.is_empty(),
            "Last row {:?}, field {:?}, visible {:?}",
            long.text_rows.last(),
            long.bounds,
            long.visible_text,
        );
        view.simulate_keystrokes("ctrl-home");
        view.update(|window, cx| window.draw(cx).clear());
        let long = view.update(notes);
        assert!(!long.text_rows.first().unwrap().positions.is_empty());
        view.simulate_keystrokes("tab shift-tab");
        assert!(view.update(notes).focused);
        view.simulate_keystrokes("escape");
        editor.update(view, |s, _| assert!(s.p.details.notes.starts_with("été\n")));
    }

    #[test]
    fn tattoo_price_preserves_selection_when_replacement_is_invalid() {
        let mut draft = Draft::for_project(&Default::default(), false);
        draft.tattoo = Some(0);
        draft.focus(3);
        draft.fields[3].set_text("12345");
        draft.fields[3].select(4, 1);
        assert!(draft.insert("bad", false, false).is_err());
        assert_eq!(draft.fields[3].selection(), Some((1, 4)));
        assert_eq!(draft.text(3), "12345");
        draft.insert("0", false, false).unwrap();
        assert_eq!(draft.text(3), "105");
        assert_eq!(draft.fields[3].cursor, 2);
    }

    #[test]
    fn details_announce_the_active_field_and_value() {
        let mut draft = Draft::for_project(&Default::default(), true);
        assert!(draft.accessibility("").contains("size cap"));
        draft.focus(1);
        draft.fields[1].set_text("Éloïse");
        assert!(draft.accessibility("").contains("Author. Éloïse."));
        draft.tattoo = Some(0);
        assert!(
            draft
                .accessibility("")
                .contains("Tattoo details. Collection")
        );
    }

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
            notes: Default::default(),
        };
        draft.insert("A🎨", false, false).unwrap();
        draft.insert("", true, false).unwrap();
        assert_eq!(draft.text(0), "A");
        draft.select_all();
        assert!(draft.insert("bad\nname", false, false).is_err());
        assert_eq!(draft.text(0), "A");
        draft.focus(3);
        draft.insert("e\u{301}👩‍💻", false, false).unwrap();
        draft.insert("", true, false).unwrap();
        assert_eq!(draft.text(3), "e\u{301}");
        draft.fields[3].select(0, 0);
        draft.insert("", false, true).unwrap();
        assert_eq!(draft.text(3), "");
        draft.insert("Line one\nLine two", false, false).unwrap();
        assert!(draft.insert(&"x".repeat(4097), false, false).is_err());
        assert_eq!(draft.text(3), "Line one\nLine two");
    }
    #[test]
    fn tattoo_details_validation() -> anyhow::Result<()> {
        use crate::tattoo;
        let mut draft = Draft {
            fields: ["ink", "", "", "100", ""].map(crate::ui::TextInput::new),
            tattoo: Some(0),
            field: 0,
            notes: Default::default(),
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
        draft.select_all();
        draft.insert("500", false, false)?;
        let changed = draft.tattoo_values(&spec)?;
        assert_eq!(changed.collection.as_deref(), Some("new_group"));
        assert_eq!(changed.shop_id, Some(500));
        Ok(())
    }
}
