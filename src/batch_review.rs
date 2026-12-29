//! Review the proposed garment, dictionary or export-limit changes before applying.
use crate::{
    Action, AssetHint, Studio, asset_leaf,
    tools::Tool,
    ui::{self, BtnStyle, rgb},
};
use gpui::prelude::FluentBuilder;
use gpui::*;

const ROWS: usize = 8;

pub(crate) enum BatchContent {
    Tool(Tool, Vec<String>),
    Folder(FolderImpact),
}

type Table = Vec<[String; 4]>;

pub(crate) struct FolderImpact {
    pub tables: [Table; 3],
    tab: usize,
    warnings: usize,
}

fn warning(status: &str) -> bool {
    !matches!(status, "Unchanged" | "Restored")
}

impl FolderImpact {
    pub fn new(tables: [Table; 3]) -> Self {
        let warnings = tables[2].iter().filter(|row| warning(&row[1])).count();
        Self {
            tables,
            tab: 0,
            warnings,
        }
    }

    fn headers(&self) -> [&'static str; 4] {
        match self.tab {
            1 => ["Garment", "Slot", "Collection", "Old → New ID"],
            2 => ["Saved outfit", "Status", "Before", "After"],
            _ => ["Garment", "Slot", "Collection", "ID · Colours"],
        }
    }
}

pub(crate) struct BatchReview {
    pub title: &'static str,
    pub summary: String,
    pub content: BatchContent,
    pub inputs: std::collections::BTreeMap<String, String>,
    pub refreshed: bool,
    pub page: usize,
}

// Match the two plan formats from the right so separators in filenames survive.
fn cells(line: &str, export: bool) -> [String; 4] {
    if export {
        if let Some((prefix, count)) = line.rsplit_once(" · ")
            && let Some((row, name)) = prefix.split_once(" · ")
        {
            return [
                format!("{row} · {}", asset_leaf(name)),
                count.to_owned(),
                String::new(),
                String::new(),
            ];
        }
    } else if let Some((prefix, dimensions)) = line.rsplit_once(" · ")
        && let Some((name, map)) = prefix.rsplit_once(" · map ")
        && let Some((before, after)) = dimensions.split_once(" → ")
    {
        return [
            asset_leaf(name),
            map.to_owned(),
            before.to_owned(),
            after.to_owned(),
        ];
    }
    [line.to_owned(), String::new(), String::new(), String::new()]
}

impl BatchReview {
    pub(crate) fn accessibility(&self) -> String {
        let mut parts = vec![format!(
            "{}. {}. Page {} of {}",
            self.title,
            self.summary,
            self.page + 1,
            self.pages()
        )];
        if self.refreshed {
            parts.push("Changes detected. Review again".into());
        }
        let start = self.page * ROWS;
        match &self.content {
            BatchContent::Tool(_, rows) => {
                parts.extend(rows.iter().skip(start).take(ROWS).cloned())
            }
            BatchContent::Folder(impact) => {
                parts.push(format!(
                    "{}. {} outfit warnings. Keys 1 to 3 change tabs",
                    impact.headers().join(", "),
                    impact.warnings
                ));
                parts.extend(
                    impact.tables[impact.tab]
                        .iter()
                        .skip(start)
                        .take(ROWS)
                        .map(|row| row.join(", ")),
                );
            }
        }
        let hint = match &self.content {
            BatchContent::Folder(_) => "Enter imports all pages. Escape goes back",
            BatchContent::Tool(_, rows) if rows.is_empty() => "Apply disabled. Escape closes",
            BatchContent::Tool(_, _) => "Enter applies all pages. Escape cancels",
        };
        parts.push(hint.into());
        parts.join(". ")
    }

    fn len(&self) -> usize {
        match &self.content {
            BatchContent::Tool(_, rows) => rows.len(),
            BatchContent::Folder(impact) => impact.tables[impact.tab].len(),
        }
    }

    fn pages(&self) -> usize {
        self.len().div_ceil(ROWS).max(1)
    }

    pub fn key(&mut self, key: &str) {
        if let BatchContent::Folder(impact) = &mut self.content
            && let Some(tab) = ["1", "2", "3"].iter().position(|&v| v == key)
        {
            if impact.tab != tab {
                impact.tab = tab;
                self.page = 0;
            }
            return;
        }
        let last = self.pages() - 1;
        self.page = match key {
            "home" => 0,
            "left" | "pageup" => self.page.saturating_sub(1),
            "right" | "pagedown" => (self.page + 1).min(last),
            "end" => last,
            _ => self.page,
        };
    }

    pub fn overlay(&self, _s: &Studio, size: Size<Pixels>, cx: &Context<Studio>) -> Div {
        let width = (f32::from(size.width) - 24.).clamp(540., 760.);
        let export = matches!(self.content, BatchContent::Tool(Tool::ApplyMapLimits(_), _));
        let folder = matches!(self.content, BatchContent::Folder(_));
        let outfits = matches!(&self.content, BatchContent::Folder(impact) if impact.tab == 2);
        let headers = if let BatchContent::Folder(impact) = &self.content {
            impact.headers()
        } else if export {
            ["Garment", "Variations", "", ""]
        } else {
            ["Asset", "Map", "Before", "After"]
        };
        let mut table = div()
            .absolute()
            .top(px(88.))
            .left(px(16.))
            .right(px(16.))
            .flex()
            .flex_col();
        let start = self.page * ROWS;
        for n in 0..=self.len().saturating_sub(start).min(ROWS) {
            let (values, hint) = if n == 0 {
                (headers.map(String::from), None)
            } else {
                let idx = start + n - 1;
                match &self.content {
                    BatchContent::Tool(_, rows) => {
                        (cells(&rows[idx], export), Some(rows[idx].clone()))
                    }
                    BatchContent::Folder(impact) => {
                        let mut cells = impact.tables[impact.tab][idx].clone();
                        let hint = cells.join(" · ");
                        if !outfits {
                            cells[0] = asset_leaf(&cells[0]);
                        }
                        (cells, Some(hint))
                    }
                }
            };
            let mut row = div()
                .flex()
                .items_center()
                .h(px(29.))
                .border_b_1()
                .border_color(rgb(ui::BORDER_SUBTLE))
                .when(n == 0, |d| {
                    d.bg(rgb(ui::BG_CONTROL))
                        .text_color(rgb(ui::TEXT_MUTED))
                        .text_xs()
                })
                .when(n > 0, |d| d.hover(|d| d.bg(rgb(ui::BG_CARD))));
            for (i, value) in values
                .into_iter()
                .take(if export { 2 } else { 4 })
                .enumerate()
            {
                row = row.child(
                    div()
                        .px_2()
                        .truncate()
                        .when(outfits && n > 0 && i == 1 && warning(&value), |d| {
                            d.text_color(rgb(ui::WARNING_TEXT))
                        })
                        .when(i == 0, |d| d.flex_1().min_w_0())
                        .when(i != 0, |d| {
                            d.flex_none().w(px(if outfits {
                                [0., 120., width * 0.22, width * 0.22][i]
                            } else if folder {
                                [0., 84., width * 0.29, 113.][i]
                            } else if i == 1 && !export {
                                58.
                            } else {
                                110.
                            }))
                        })
                        .child(value),
                );
            }
            if let Some(hint) = hint {
                table = table.child(
                    row.id(("batch-review-row", start + n))
                        .accessible_name(hint.clone())
                        .tooltip(move |_, cx| cx.new(|_| AssetHint(hint.clone())).into()),
                );
            } else {
                table = table.child(row);
            }
        }
        if self.len() == 0 {
            let message = if matches!(&self.content, BatchContent::Folder(impact) if impact.tab == 0) {
                "Artwork only"
            } else if outfits {
                "No affected saved outfits"
            } else {
                "No existing IDs change"
            };
            table = table.child(
                div()
                    .h(px(29.))
                    .flex()
                    .items_center()
                    .px_2()
                    .text_color(rgb(ui::TEXT_MUTED))
                    .child(message),
            );
        }
        let mut footer = div()
            .absolute()
            .bottom_0()
            .left(px(16.))
            .right(px(16.))
            .h(px(60.))
            .flex()
            .items_center()
            .gap(px(8.));
        for (key, label, enabled) in [
            ("left", "Previous", self.page > 0),
            ("right", "Next", self.page + 1 < self.pages()),
        ] {
            if key == "right" {
                footer = footer.child(
                    div()
                        .text_xs()
                        .text_color(rgb(ui::TEXT_MUTED))
                        .child(format!("Page {} of {}", self.page + 1, self.pages())),
                );
            }
            footer = footer.child(
                ui::styled_button_enabled(key, label, BtnStyle::Secondary, enabled).when(
                    enabled,
                    |d| {
                        d.on_click(cx.listener(move |s, _, _, cx| {
                            if let Some(review) = &mut s.batch_review {
                                review.key(key);
                                cx.notify();
                            }
                        }))
                    },
                ),
            );
        }
        footer = footer.child(div().flex_1());
        let actions = if folder {
            [(false, "Back   Esc", 88.), (true, "Import   Enter", 126.)]
        } else {
            [(false, "Cancel   Esc", 88.), (true, "Apply all   Enter", 126.)]
        };
        for (apply, label, w) in actions {
            let enabled = !apply || folder || self.len() > 0;
            let style = if apply { BtnStyle::Primary } else { BtnStyle::Secondary };
            footer = footer.child(
                ui::styled_button_enabled(label, label, style, enabled)
                    .w(px(w))
                    .justify_center()
                    .when(enabled, |d| {
                        d.on_click(
                            cx.listener(move |s, _, _, cx| s.act(Action::PackDecision(apply), cx)),
                        )
                    }),
            );
        }
        let body = div()
            .relative()
            .flex_none()
            .w(px(width))
            .h(px(420.))
            .text_color(rgb(ui::TEXT_PRIMARY))
            .text_sm()
            .bg(rgb(ui::BG_PANEL))
            .border_1()
            .border_color(rgb(ui::BORDER_STRONG))
            .shadow_lg()
            .child(
                div()
                    .absolute()
                    .top(px(12.))
                    .left(px(16.))
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(ui::icon("\u{e945}"))
                    .child(
                        div()
                            .text_lg()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(self.title),
                    )
                    .when(self.refreshed, |d| {
                        d.child(
                            div()
                                .text_xs()
                                .text_color(rgb(ui::WARNING_TEXT))
                                .child("Changes detected · Review again"),
                        )
                    }),
            )
            .child(
                div()
                    .absolute()
                    .top(px(42.))
                    .left(px(16.))
                    .right(px(16.))
                    .text_xs()
                    .text_color(rgb(ui::TEXT_MUTED))
                    .accessible_name(self.summary.clone())
                    .child(self.summary.clone()),
            )
            .when(folder, |body| {
                let BatchContent::Folder(impact) = &self.content else {
                    return body;
                };
                let mut tabs = div().absolute().top(px(61.)).left(px(16.)).flex().gap_1();
                for (tab, (key, label)) in [
                    ("1", "Garments"),
                    ("2", "Changed IDs"),
                    ("3", "Saved outfits"),
                ]
                .into_iter()
                .enumerate()
                {
                    let count = impact.tables[tab].len();
                    let name = format!("{key}  {label} · {count}");
                    tabs = tabs.child(
                        ui::styled_button(
                            ("merge-tab", tab),
                            name,
                            BtnStyle::Chip(tab == impact.tab),
                        )
                        .when(tab == impact.tab, |d| d.accessible_name(format!("{label}, {count}, selected")))
                        .h(px(24.))
                        .text_xs()
                        .when(tab == 2 && impact.warnings > 0, |d| {
                            d.text_color(rgb(ui::WARNING_TEXT))
                        })
                        .on_click(cx.listener(move |s, _, _, cx| {
                            if let Some(review) = &mut s.batch_review {
                                review.key(key);
                                cx.notify();
                            }
                        })),
                    );
                }
                body.child(tabs)
            })
            .child(table)
            .child(footer);
        div()
            .absolute()
            .inset_0()
            .accessible_scope()
            .occlude()
            .bg(rgba(0x00000099))
            .child(
                div()
                    .id("batch-review")
                    .size_full()
                    .overflow_scroll()
                    .flex()
                    .when(f32::from(size.height) >= 420., |d| d.items_center())
                    .when(f32::from(size.width) >= width, |d| d.justify_center())
                    .child(body),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{BatchContent, BatchReview, FolderImpact, Tool, cells};

    #[test]
    fn folder_impact_switches_tables_and_resets_paging() {
        let garment = ["coat.ydd", "F · jbib", "summer", "0 · 2"].map(String::from);
        let lost = ["Winter", "Lost link", "#2", "Missing"].map(String::from);
        let impact = FolderImpact::new([vec![garment; 9], Vec::new(), vec![lost]]);
        assert_eq!(impact.warnings, 1);
        let mut review = BatchReview {
            title: "Preview folder merge",
            summary: String::new(),
            content: BatchContent::Folder(impact),
            inputs: Default::default(),
            refreshed: false,
            page: 0,
        };
        review.key("right");
        assert_eq!(review.page, 1);
        review.key("2");
        assert_eq!((review.len(), review.page, review.pages()), (0, 0, 1));
        review.key("3");
        assert_eq!((review.len(), review.page), (1, 0));
        assert!(review.accessibility().contains("Winter, Lost link"));
        review.key("1");
        assert_eq!((review.len(), review.page), (9, 0));
    }

    #[test]
    fn batch_review_pages_stop_at_both_ends() {
        let mut review = BatchReview {
            title: "Preview texture changes",
            summary: String::new(),
            content: BatchContent::Tool(Tool::BatchResources, vec![String::new(); 17]),
            inputs: Default::default(),
            refreshed: false,
            page: 0,
        };
        for (key, page) in [
            ("left", 0),
            ("pagedown", 1),
            ("end", 2),
            ("right", 2),
            ("pageup", 1),
            ("home", 0),
        ] {
            review.key(key);
            assert_eq!(review.page, page);
        }
        assert_eq!(
            cells("mp_f_pack^top · a.ytd · map 2 · 1024×512 → 512×256", false),
            ["top · a.ytd", "2", "1024×512", "512×256"]
        );
        assert_eq!(
            cells("Row 12 · winter/mp_f_pack^top · blue.ydd · 7 colours", true),
            ["Row 12 · top · blue.ydd", "7 colours", "", ""]
        );
    }
}
