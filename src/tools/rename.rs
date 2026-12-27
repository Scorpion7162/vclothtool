use super::*;
use catalog::series::{Review, Series};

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
        let button = |label, cmd| Self::button(label, action(cmd), false, cx);
        let prompt = series.jump.as_ref().map_or_else(
            || format!("{}–{} / {total}", range.start + 1, range.end),
            |digits| format!("Row {digits}▏"),
        );
        let mut panel = col().gap_1().child(
            row()
                .items_center()
                .gap_1()
                .child(button("|‹", Review::First))
                .child(button("‹", Review::Previous))
                .child(
                    div()
                        .id("rename-range")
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
                .child(button("›", Review::Next))
                .child(button("›|", Review::Last)),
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
