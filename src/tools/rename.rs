use super::*;
use catalog::series::{Review, Series};

pub(super) fn label_field(
    label: &'static str,
    text: &str,
    code: bool,
    active: bool,
    cx: &Context<Studio>,
) -> Stateful<Div> {
    div()
        .id(("label-input", usize::from(code)))
        .when(!active, |field| {
            field.cursor_pointer().on_click(cx.listener(move |s, _, _, cx| {
                s.act(Action::Tool(Tool::NameField(code)), cx)
            }))
        })
        .accessible_name(label)
        .accessible_value(text.to_owned())
        .accessible_focused(active)
        .on_accessible_value(cx.listener(move |s, text: &SharedString, _, cx| {
            let Some(draft) = &mut s.tools.label else { return };
            let Some(item) = s.p.items.get(s.index) else { return };
            let previous = (draft.editing_code, draft.selected);
            draft.focus(code);
            if let Err(error) = draft.input(&item.labels, Some(text)) {
                (draft.editing_code, draft.selected) = previous;
                s.message = error.to_string();
            } else if let Some(series) = &mut draft.series {
                series.jump = None;
            }
            cx.notify();
        }))
}

impl Studio {
    pub(super) fn rename_review(
        &self,
        draft: &catalog::LabelDraft,
        series: &Series,
        cx: &Context<Self>,
    ) -> Div {
        let range = series.visible();
        let total = series.rows.len();
        let action = |cmd| Action::Tool(Tool::ReviewName(cmd));
        let button = |label, name: &'static str, cmd| {
            Self::button(label, action(cmd), false, cx).accessible_name(name)
        };
        let prompt = series.jump.as_ref().map_or_else(
            || format!("{}–{} / {total}", range.start + 1, range.end),
            |digits| format!("Row {digits}▏"),
        );
        let mut panel = col().gap_1().child(
            row()
                .items_center()
                .gap_1()
                .child(button("|‹", "First rename page", Review::First))
                .child(button("‹", "Previous rename page", Review::Previous))
                .child(
                    div()
                        .id("rename-range")
                        .accessible_name(format!("Go to rename row, Ctrl+G. {prompt}"))
                        .when_some(series.jump.as_ref(), |d, value| {
                            d.accessible_name("Rename row number")
                                .accessible_value(value.clone())
                                .accessible_focused(true)
                                .on_accessible_value(cx.listener(|s, text: &SharedString, _, cx| {
                                    if let Some(jump) = s.tools.label.as_mut()
                                        .and_then(|draft| draft.series.as_mut())
                                        .and_then(|series| series.jump.as_mut())
                                        && text.len() <= 9 && text.bytes().all(|b| b.is_ascii_digit())
                                    {
                                        text.as_str().clone_into(jump);
                                        cx.notify();
                                    }
                                }))
                        })
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_center()
                        .cursor_pointer()
                        .bg(rgb(ui::BG_CONTROL))
                        .child(prompt)
                        .tooltip(|_, cx| cx.new(|_| ButtonHint("Go to row · Ctrl+G".into())).into())
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.act(Action::Tool(Tool::ReviewName(Review::Jump)), cx)
                        })),
                )
                .child(button("›", "Next rename page", Review::Next))
                .child(button("›|", "Last rename page", Review::Last)),
        );
        let valid = draft.validate_series(total);
        for offset in range {
            let index = series.rows[offset];
            let Some(item) = self.p.items.get(index) else {
                continue;
            };
            let before = item
                .labels
                .get(&draft.language)
                .cloned()
                .unwrap_or_else(|| asset_leaf(&item.model));
            let rename = !series.excluded.contains(&offset);
            let after = if !rename {
                "Keep".to_string()
            } else if valid.is_ok() {
                draft.numbered_name(offset + 1)
            } else {
                "—".to_string()
            };
            let hint = SharedString::from(format!(
                "#{} · {}\n{before} → {after}",
                index + 1,
                item.model
            ));
            let cmd = action(Review::Toggle(offset));
            panel = panel.child(
                row()
                    .id(("rename-row", offset))
                    .accessible_name(format!("Rename row {}. {before} to {after}", offset + 1))
                    .accessible_checked(rename)
                    .h(px(22.))
                    .gap_1()
                    .items_center()
                    .cursor_pointer()
                    .border_l_2()
                    .border_color(rgb(if offset == series.cursor {
                        ui::ACCENT_BORDER
                    } else {
                        ui::BG_PANEL
                    }))
                    .hover(|d| d.bg(rgb(ui::BG_CONTROL_HOVER)))
                    .tooltip(move |_, cx| cx.new(|_| ButtonHint(hint.clone())).into())
                    .child(ui::checkbox(rename))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_color(rgb(ui::TEXT_MUTED))
                            .child(before),
                    )
                    .child(note("→"))
                    .child(div().flex_1().min_w_0().truncate().child(after))
                    .on_click(cx.listener(move |s, _, _, cx| s.act(cmd, cx))),
            );
        }
        panel.child(note(match valid {
            Err(e) => e.to_string(),
            Ok(_) => format!(
                "Rename {} · Keep {} · Ctrl+Space to toggle",
                series.count(),
                series.excluded.len()
            ),
        }))
    }
}
