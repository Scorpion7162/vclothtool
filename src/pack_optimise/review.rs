mod compare;
mod duplicates;
use super::{Item, Map, Report, merges, size};
use crate::{
    Action, ButtonHint, Studio, asset_leaf,
    ui::{self, BtnStyle, rgb},
};
use gpui::prelude::FluentBuilder;
use gpui::*;
use std::{path::PathBuf, sync::Arc};
use tempfile::TempDir;

const ROWS: usize = 10;
pub(crate) struct Review {
    pub(super) report: Report,
    pub(super) plan: merges::Plan,
    pub(super) stage: TempDir,
    pub(super) dest: PathBuf,
    pub(super) merge: bool,
    pub(super) save_report: bool,
    pub(super) candidates: Vec<[usize; 2]>,
    pub(super) merge_error: Option<String>,
    requested: Option<Arc<Vec<[usize; 2]>>>,
    pub(super) choices: super::choices::Choices,
    maps: Vec<(usize, usize)>,
    // Immutable proposals, one flag pair per resource regardless of map count.
    size_flags: Vec<[bool; 2]>,
    size_counts: [usize; 2],
    map_sort: Option<(usize, bool)>,
    warnings: Vec<(usize, usize)>,
    findings: Vec<(usize, usize)>,
    query: String,
    searching: bool,
    matches: Vec<usize>,
    tab: usize,
    page: usize,
    keyboard_row: Option<usize>,
    jump: Option<String>,
    comparison: Option<compare::Comparison>,
    duplicates: duplicates::Projection,
}

fn concerns(map: &Map) -> Vec<&'static str> {
    let mut labels = Vec::new();
    if map.same_pixels_as.is_some() {
        labels.push("Duplicate");
    }
    if map.unreferenced_candidate {
        labels.push("Possibly unused");
    }
    if map.transparent_diffuse {
        labels.push("Transparent base");
    }
    if map.oversized {
        labels.push("Oversized");
    }
    if u32::from(map.old_levels) < map.before[0].max(map.before[1]).ilog2() + 1 {
        labels.push("Incomplete mips");
    }
    labels
}

fn dims([w, h]: [u32; 2]) -> String {
    format!("{w} × {h}")
}
fn signed_size(change: i128) -> String {
    if change == 0 {
        return "0 B".into();
    }
    let sign = if change < 0 { "−" } else { "+" };
    format!("{sign}{}", size(change.unsigned_abs() as u64))
}

fn delta(old: u64, new: u64) -> String {
    if new == old {
        return "Unchanged".into();
    }
    let sign = if new < old { "−" } else { "+" };
    let change = old.abs_diff(new);
    if old == 0 {
        return format!("{sign}{}", size(change));
    }
    format!(
        "{sign}{}  ({:.1}%)",
        size(change),
        change as f64 * 100. / old as f64
    )
}

fn summary(label: &str, old: u64, new: u64) -> Div {
    div()
        .accessible_name(format!("{label}. Before {}. After {}", size(old), size(new)))
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap_1()
        .child(
            div()
                .text_xs()
                .text_color(rgb(ui::TEXT_DIM))
                .child(label.to_owned()),
        )
        .child(
            div()
                .text_base()
                .font_weight(FontWeight::SEMIBOLD)
                .child(format!("{}  →  {}", size(old), size(new))),
        )
        .child(
            div()
                .text_sm()
                .text_color(rgb(match new.cmp(&old) {
                    std::cmp::Ordering::Less => ui::SUCCESS_TEXT,
                    std::cmp::Ordering::Greater => ui::WARNING_TEXT,
                    _ => ui::TEXT_MUTED,
                }))
                .child(delta(old, new)),
        )
}

impl Review {
    pub(super) fn new(mut report: Report, stage: TempDir, dest: PathBuf, plan: merges::Plan, project: &crate::project::Project) -> Self {
        let items = &project.items;
        let choices=super::choices::Choices::new(items,&plan,&mut report);
        let mut size_flags = Vec::with_capacity(report.files.len());
        let mut size_counts = [0; 2];
        let mut maps = Vec::new();
        let mut warnings = Vec::new();
        let mut findings = Vec::new();
        for (file, info) in report.files.iter().enumerate() {
            let memory_delta: i128 = info.maps.iter()
                .map(|map| map.bytes as i128 - map.old_bytes as i128).sum();
            let flags = [
                info.copy.is_some() && info.after_disk > info.before_disk,
                info.copy.is_some() && info.after_disk < info.before_disk && memory_delta < 0,
            ];
            for i in 0..2 {
                size_counts[i] += usize::from(flags[i]);
            }
            size_flags.push(flags);
            maps.extend(
                info.maps
                    .iter()
                    .enumerate()
                    .filter(|(_, map)| map.output.is_some())
                    .map(|(index, _)| (file, index)),
            );
            findings.extend(
                info.maps
                    .iter()
                    .enumerate()
                    .filter(|(_, map)| !concerns(map).is_empty())
                    .map(|(index, _)| (file, index)),
            );
            warnings.extend((0..info.warnings.len()).map(|index| (file, index)));
        }
        let tab = [
            maps.len(),
            plan.rows.len(),
            warnings.len(),
            findings.len(),
            plan.changes.len() + plan.looks.len(),
            report.unavailable.len() + plan.skipped.len(),
        ]
        .into_iter()
        .position(|n| n > 0)
        .unwrap_or(0);
        Self {
            duplicates: duplicates::Projection::new(project,&plan,&report),
            report,
            stage,
            dest,
            merge: true,
            save_report: false,
            candidates: plan.rows.clone(),
            merge_error: None,
            requested: None,
            plan,
            choices,
            maps,
            size_flags,
            size_counts,
            map_sort: None,
            warnings,
            findings,
            query: String::new(),
            searching: false,
            matches: Vec::new(),
            tab,
            page: 0,
            keyboard_row: None,
            jump: None,
            comparison: None,
        }
    }
    pub(super) fn pending(&self) -> bool {
        self.requested.is_some()
    }

    pub(super) fn can_apply(&self) -> bool {
        !self.pending() && self.merge_error.is_none() && !self.report.files.is_empty()
    }

    pub(crate) fn confirm_key(&mut self) -> bool {
        if self.searching || self.jump.is_some() || !self.can_apply() {
            return false;
        }
        self.save_report = self.report_only();
        true
    }

    pub(super) fn report_only(&self) -> bool {
        self.can_apply() && self.report.changed == 0 && (!self.merge || self.plan.rows.is_empty())
    }

    fn skipped_count(&self) -> usize {
        self.report.unavailable.len() + self.plan.skipped.len()
    }

    fn selected(&self, remove: usize) -> bool {
        let pairs = self.requested.as_deref().unwrap_or(&self.plan.rows);
        (self.pending() || self.merge) && pairs.binary_search_by_key(&remove, |p| p[1]).is_ok()
    }

    fn toggled(&self, remove: usize) -> Vec<[usize; 2]> {
        self.candidates.iter().copied()
            .filter(|p| self.selected(p[1]) != (p[1] == remove)).collect()
    }

    fn request_pairs(&mut self, pairs: Vec<[usize; 2]>, index: usize, texture: usize, cx: &mut Context<Studio>) {
        let request = Arc::new(pairs);
        self.requested = Some(request.clone());
        self.merge_error = None;
        let inputs = self.duplicates.inputs(&self.plan);
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(65)).await;
            if Arc::strong_count(&request) == 1 {
                return;
            }
            let pairs = request.clone();
            let result = cx.background_spawn(async move {
                inputs.compute(index, texture, &pairs)
            }).await;
            let _ = this.update(cx, |s, cx| {
                let Some(r) = &mut s.pack_review else { return };
                if !r.requested.as_ref().is_some_and(|latest| Arc::ptr_eq(latest, &request)) {
                    return;
                }
                r.requested = None;
                match result {
                    Ok((plan, choices)) => {
                        r.accept_pairs(&s.p, plan, choices);
                        r.update_duplicates(cx);
                    }
                    Err(e) => {
                        r.merge_error = Some(e.to_string());
                        if r.tab == 1 && !r.query.is_empty() {
                            r.filter(&s.p.items);
                        }
                    }
                }
                cx.notify();
            });
        }).detach();
    }

    #[cfg(test)]
    fn toggle_pair(&mut self, project: &crate::project::Project, index: usize, texture: usize,
        remove: usize) -> anyhow::Result<()> {
        let (plan, choices) = self.duplicates.inputs(&self.plan).compute(index, texture, &self.toggled(remove))?;
        self.accept_pairs(project, plan, choices);
        Ok(())
    }

    fn accept_pairs(&mut self, project: &crate::project::Project, mut plan: merges::Plan,
        mut choices: super::choices::Choices) {
        plan.inherit_review(&mut self.plan);
        choices.kept = std::mem::take(&mut self.choices.kept);
        choices.sync_merges(&mut self.report);
        self.choices = choices;
        self.merge = true;
        self.plan = plan;
        if !self.query.is_empty() {
            let (page, row, jump) = (self.page, self.keyboard_row, self.jump.take());
            self.filter(&project.items);
            (self.page, self.keyboard_row, self.jump) = (page, row, jump);
        }
        self.page = self.page.min(self.count().saturating_sub(1) / ROWS);
    }

    // Keep the report and file-level decisions in source order. Sort only the
    // row references, then rebuild the search positions used by Compare.
    fn sort_maps(&mut self, column: usize, items: &[Item]) {
        if self.tab != 0 || column > 6 {
            return;
        }
        self.map_sort = match self.map_sort {
            Some((active, false)) if active == column => Some((column, true)),
            Some((active, true)) if active == column => None,
            _ => Some((column, false)),
        };
        if let Some((_, reverse)) = self.map_sort {
            let files = &self.report.files;
            let key = |&(f, m): &(usize, usize)| {
                let file = &files[f];
                let map = &file.maps[m];
                let pixels = |[w, h]: [u32; 2]| i128::from(w) * i128::from(h);
                match column {
                    0 => (0, asset_leaf(&file.source).to_lowercase()),
                    1 => (0, map.name.to_lowercase()),
                    2 => (-pixels(map.before), String::new()),
                    3 => (-pixels(map.after), String::new()),
                    4 => (0, map.output.unwrap_or_default().to_owned()),
                    5 => (map.bytes as i128 - map.old_bytes as i128, String::new()),
                    _ => (i128::from(file.after_disk) - i128::from(file.before_disk), String::new()),
                }
            };
            if reverse {
                self.maps.sort_by_cached_key(|row| (std::cmp::Reverse(key(row)), *row));
            } else {
                self.maps.sort_by_cached_key(|row| (key(row), *row));
            }
        } else {
            self.maps.sort_unstable();
        }
        self.searching = false;
        self.filter(items);
    }

    fn total(&self) -> usize {
        [
            self.maps.len(),
            self.candidates.len(),
            self.warnings.len(),
            self.findings.len(),
            self.plan.changes.len() + self.plan.looks.len(),
            self.skipped_count(),
        ][self.tab]
    }
    fn count(&self) -> usize {
        if self.query.is_empty() {
            self.total()
        } else {
            self.matches.len()
        }
    }
    fn filter(&mut self, items: &[Item]) {
        self.page = 0;
        self.keyboard_row = None;
        self.jump = None;
        self.matches.clear();
        let query = self.query.to_lowercase();
        let mut size_flags = [false; 2];
        let terms: Vec<_> = query.split_whitespace().filter(|&term| {
            if self.tab == 0 && matches!(term, "disk+" | "both-") {
                size_flags[usize::from(term == "both-")] = true;
                return false;
            }
            true
        }).collect();
        if self.query.is_empty() {
            return;
        }
        let mut line = String::new();
        for idx in 0..self.total() {
            if size_flags != [false; 2] {
                let flags = self.size_flags[self.maps[idx].0];
                if (size_flags[0] && !flags[0]) || (size_flags[1] && !flags[1]) {
                    continue;
                }
                if terms.is_empty() {
                    self.matches.push(idx);
                    continue;
                }
            }
            line.clear();
            if let Some(source) = self.source(items, idx) {
                line.push_str(source);
            }
            if self.tab == 0 {
                let (f,m)=self.maps[idx];
                let map=&self.report.files[f].maps[m];
                line.push(' ');
                line.push_str(map.role);
                line.push(' ');
                line.push_str(map.reason.unwrap_or_default());
                if map.opacity_weighted {line.push_str(" alpha weighted");}
                if map.transparent_diffuse {line.push_str(" transparent base");}
            }
            for cell in self.row(items, idx) {
                line.push(' ');
                line.push_str(&cell);
            }
            let lower = line.to_lowercase();
            if terms.iter().all(|term| lower.contains(term)) {
                self.matches.push(idx);
            }
        }
    }
    fn select(&mut self, tab: usize, items: &[Item]) {
        self.tab = tab;
        self.filter(items);
    }
    pub(crate) fn find(&mut self, text: &str, items: &[Item]) {
        self.searching = true;
        self.query.extend(
            text.chars()
                .filter(|c| !c.is_control())
                .take(160usize.saturating_sub(self.query.chars().count())),
        );
        self.filter(items);
    }
    fn index(&self, n: usize) -> usize {
        if self.query.is_empty() {
            n
        } else {
            self.matches[n]
        }
    }
    fn matching_pairs(&self, keep: bool) -> Vec<[usize; 2]> {
        self.candidates.iter().copied().enumerate()
            .filter_map(|(i, pair)| {
                let matched = self.query.is_empty() || self.matches.binary_search(&i).is_ok();
                let merge = if matched { !keep } else { self.selected(pair[1]) };
                merge.then_some(pair)
            }).collect()
    }

    fn toggle_size_filter(&mut self, token: &str, items: &[Item]) {
        let mut terms: Vec<_> = self.query.split_whitespace().collect();
        let active = terms.iter().any(|s| s.eq_ignore_ascii_case(token));
        terms.retain(|s| !s.eq_ignore_ascii_case("disk+") && !s.eq_ignore_ascii_case("both-"));
        if !active {
            terms.push(token);
        }
        self.query = terms.join(" ");
        self.searching = false;
        self.filter(items);
    }

    // Until the new plan arrives, file choices still follow the previous merges.
    fn toggle_file(&mut self, file: usize) -> bool {
        if self.pending() {
            return false;
        }
        self.choices.toggle(file, self.merge, &mut self.report);
        true
    }

    fn choose_matches(&mut self, keep: bool) {
        if self.tab != 0 || self.count() == 0 || self.pending() {
            return;
        }
        let mut files: Vec<_> = (0..self.count())
            .map(|n| self.maps[self.index(n)].0)
            .collect();
        // A texture sort can separate maps from the same file.
        files.sort_unstable();
        files.dedup();
        self.choices.set(files, keep, self.merge, &mut self.report);
        self.searching = false;
        self.jump = None;
    }
    fn pages(&self) -> usize {
        self.count().div_ceil(ROWS).max(1)
    }

    pub(crate) fn accessibility(&self, items: &[Item]) -> String {
        if let Some(summary) = self.comparison_accessibility() {
            return summary;
        }
        let tab = [
            "Textures", "Merges", "Geometry", "Findings", "Impact", "Skipped",
        ][self.tab];
        if self.searching {
            return format!(
                "Search {tab}. {}. {} matches. Enter returns to the list.",
                self.query,
                self.count()
            );
        }
        if let Some(page) = &self.jump {
            return format!(
                "{tab}. Go to page {page} of {}. Enter confirms.",
                self.pages()
            );
        }
        let action = if self.pending() {
            "Updating merge impact"
        } else if let Some(error) = &self.merge_error {
            error.as_str()
        } else if !self.can_apply() {
            "Apply disabled"
        } else if self.report_only() {
            "Ctrl+Enter saves a report"
        } else {
            "Ctrl+Enter applies choices across all pages"
        };
        let Some(pos) = self.focused_position() else {
            return format!("Optimise pack. {tab}. No matching rows. {action}.");
        };
        let index = self.index(pos);
        let row = self
            .row(items, index)
            .into_iter()
            .filter(|v| !v.is_empty())
            .collect::<Vec<_>>()
            .join(", ");
        let hint = match self.tab {
            0 if self.choices.kept.contains(&self.maps[index].0) => {
                "Keep original. Space compares. "
            }
            0 => "Optimise. Space compares. ",
            1 => "Space toggles merge. ",
            _ => "",
        };
        format!(
            "Optimise pack. {tab}. {} of {}. {row}. Ctrl+Up or Down moves. {hint}{action}.",
            pos + 1,
            self.count()
        )
    }

    fn focused_position(&self) -> Option<usize> {
        (!self.searching && self.jump.is_none() && self.count() > 0)
            .then(|| (self.page * ROWS + self.keyboard_row.unwrap_or(0)).min(self.count() - 1))
    }

    pub(crate) fn move_row(&mut self, down: bool) {
        let Some(pos) = self.focused_position() else { return };
        let pos = if down { (pos + 1).min(self.count() - 1) } else { pos.saturating_sub(1) };
        self.page = pos / ROWS;
        self.keyboard_row = Some(pos % ROWS);
    }

    pub(crate) fn activate_row(&mut self, index: usize, texture: usize, cx: &mut Context<Studio>) -> bool {
        if self.tab > 1 { return false; }
        let Some(pos) = self.focused_position() else { return false };
        if self.tab == 0 {
            self.compare(pos, cx);
        } else {
            self.keyboard_row = Some(pos % ROWS);
            let remove = self.candidates[self.index(pos)][1];
            self.request_pairs(self.toggled(remove), index, texture, cx);
        }
        true
    }

    pub(crate) fn key(&mut self, key: &str, typed: Option<&str>, items: &[Item]) {
        if matches!(key, "tab" | "up" | "down") {
            let tabs = if self.skipped_count() == 0 { 5 } else { 6 };
            self.select(
                (self.tab + if key == "up" { tabs - 1 } else { 1 }) % tabs,
                items,
            );
            return;
        }
        if self.searching {
            match key {
                "enter" => {
                    self.searching = false;
                    return;
                }
                "backspace" => {
                    self.query.pop();
                    self.filter(items);
                    return;
                }
                "space" => return self.find(" ", items),
                k if k.chars().count() == 1 => return self.find(typed.unwrap_or(k), items),
                _ => {}
            }
        }
        if key.len() == 1 && key.as_bytes()[0].is_ascii_digit() {
            let value = self.jump.get_or_insert_with(String::new);
            if value.len() < 8 {
                value.push_str(key);
            }
            return;
        }
        if key == "backspace"
            && let Some(value) = &mut self.jump
        {
            value.pop();
            return;
        }
        let jump = self.jump.take();
        let page = match key {
            "enter" => jump
                .and_then(|text| text.parse::<usize>().ok())
                .map_or(self.page, |n| n.clamp(1, self.pages()) - 1),
            "home" => 0,
            "left" | "pageup" => self.page.saturating_sub(1),
            "right" | "pagedown" => (self.page + 1).min(self.pages() - 1),
            "end" => self.pages() - 1,
            _ => self.page,
        };
        if self.page != page {
            self.page = page;
            self.keyboard_row = None;
        }
    }

    pub(crate) fn cancel_jump(&mut self) -> bool {
        if self.jump.take().is_some() {
            return true;
        }
        if self.searching || !self.query.is_empty() {
            self.searching = false;
            self.query.clear();
            self.matches.clear();
            self.page = 0;
            self.keyboard_row = None;
            return true;
        }
        false
    }
    fn source<'a>(&'a self, items: &'a [Item], idx: usize) -> Option<&'a str> {
        match self.tab {
            0 => Some(&self.report.files[self.maps[idx].0].source),
            5 if idx < self.report.unavailable.len() => Some(&self.report.unavailable[idx].0),
            5 => Some(&items[self.plan.skipped[idx - self.report.unavailable.len()].pair[1]].model),
            1 => Some(&items[self.candidates[idx][1]].model),
            2 => Some(&self.report.files[self.warnings[idx].0].source),
            3 => Some(&self.report.files[self.findings[idx].0].source),
            _ => None,
        }
    }
    fn row(&self, items: &[Item], idx: usize) -> [String; 5] {
        match self.tab {
            3 => {
                let (file, index) = self.findings[idx];
                let info = &self.report.files[file];
                let map = &info.maps[index];
                [
                    asset_leaf(&info.source),
                    map.name.clone(),
                    concerns(map).join(" · "),
                    format!(
                        "{}/{}",
                        map.old_levels,
                        map.before[0].max(map.before[1]).ilog2() + 1
                    ),
                    map.same_pixels_as.clone().unwrap_or_else(|| "—".into()),
                ]
            }
            4 => {
                if let Some(row) = self.plan.looks.get(idx) {
                    return row.clone();
                }
                let mut change = self.plan.changes[idx - self.plan.looks.len()].clone();
                if !self.merge {
                    change[3] = change[2].clone();
                    change[4] = "Keep".into();
                }
                change
            }
            5 => {
                if let Some((path, reason)) = self.report.unavailable.get(idx) {
                    return [asset_leaf(path), String::new(), "Resource".into(), String::new(), reason.clone()];
                }
                let skipped = &self.plan.skipped[idx - self.report.unavailable.len()];
                let [first, second] = skipped.pair;
                let item = &items[second];
                [
                    asset_leaf(&item.model),
                    asset_leaf(&items[first].model),
                    format!("{} · {}", item.gender, item.slot),
                    format!("#{} / #{}", second + 1, first + 1),
                    skipped.reason.into(),
                ]
            }
            1 => {
                let [keep, remove] = self.candidates[idx];
                let a = &items[remove];
                let b = &items[keep];
                [
                    asset_leaf(&a.model),
                    asset_leaf(&b.model),
                    format!("{} · {}", a.gender, a.slot),
                    format!("#{} → #{}", a.index, b.index),
                    if self.selected(remove) { "Merge" } else { "Keep" }.into(),
                ]
            }
            2 => {
                let (file, warning) = self.warnings[idx];
                let info = &self.report.files[file];
                [
                    asset_leaf(&info.source),
                    info.warnings[warning].clone(),
                    info.lods.len().to_string(),
                    String::new(),
                    String::new(),
                ]
            }
            _ => {
                let (file, index) = self.maps[idx];
                let info = &self.report.files[file];
                let map = &info.maps[index];
                [
                    asset_leaf(&info.source),
                    map.name.clone(),
                    dims(map.before),
                    dims(map.after),
                    format!("{}    ›",map.output.unwrap_or_default()),
                ]
            }
        }
    }

    pub(crate) fn overlay(
        &self,
        studio: &Studio,
        viewport: Size<Pixels>,
        cx: &Context<Studio>,
    ) -> Div {
        if self.comparing_maps() {
            return self.comparison_panel(viewport, cx);
        }
        let r = &self.report;
        let duplicate_hint = SharedString::from(self.duplicates.hint(r));
        let w = (f32::from(viewport.width) - 16.).clamp(740., 860.);
        let mut body=div().relative().flex_none().w(px(w)).h(px(600.))
            .text_color(rgb(ui::TEXT_PRIMARY)).text_sm().bg(rgb(ui::BG_PANEL))
            .border_1().border_color(rgb(ui::BORDER_STRONG)).shadow_lg()
            .child(div().absolute().top(px(if r.unavailable.is_empty() { 14. } else { 3. })).left(px(20.)).flex().items_center().gap_2()
                .child(ui::icon("\u{e945}")).child(div().text_lg().font_weight(FontWeight::SEMIBOLD).child("Optimise entire pack")))
            .when(!r.unavailable.is_empty(), |d| d.child(
                    div().absolute().left(px(20.)).top(px(28.)).w(px(240.)).truncate()
                    .text_xs().text_color(rgb(ui::WARNING_TEXT)).child(
                        if r.files.is_empty() {
                            format!("No files processed · {} skipped", r.unavailable.len())
                        } else {
                            format!("Partial totals · {} skipped · {} read", r.unavailable.len(), r.files.len())
                        }
                    )))
            .child(div().absolute().right(px(20.)).top(px(18.)).text_color(rgb(ui::TEXT_DIM))
                .id("projected-duplicates")
                .accessible_name(duplicate_hint.clone())
                .tooltip(move |_,cx|cx.new(|_|ButtonHint(duplicate_hint.clone())).into())
                .child(self.duplicates.label(r)))
            .child(div().absolute().top(px(51.)).left_0().w_full().px(px(20.)).py(px(10.)).flex().gap_3().bg(rgb(ui::BG_CARD))
                .child(summary("Linked resources",r.before_disk,if self.merge {r.linked_disk_after}else{r.after_disk}))
                .child(summary("Estimated VRAM",r.before_vram,if self.merge {r.linked_vram_after}else{r.after_vram}))
                .child(div().flex_1().flex().flex_col().gap_1()
                    .child(div().text_xs().text_color(rgb(ui::TEXT_DIM)).child("Texture checks"))
                    .child(format!("Oversized   {} → {}",r.oversized,if self.merge {r.linked_oversized_after} else {r.oversized_after}))
                    .child(format!("Incomplete mips   {} → {}",r.incomplete_mips,if self.merge {r.linked_incomplete_mips_after} else {r.incomplete_mips_after}))))
            .child(div().absolute().left(px(20.)).top(px(149.)).text_xs().text_color(rgb(ui::TEXT_MUTED))
                .right(px(250.)).truncate()
                .child(format!("Limits   {} / {} / {} px   ·   Duplicate maps   {}   ·   Possibly unused   {}",r.role_limits[0],r.role_limits[1],r.role_limits[2],r.duplicate_maps,r.unreferenced_candidates)));
        if self.tab == 0 {
            let mut filters = div().absolute().top(px(141.)).right(px(18.)).flex().gap_1();
            for (i, token, label, hint) in [
                (0, "disk+", "Disk ↑", "Show proposed files that grow on disk. Counted once per file."),
                (1, "both-", "Both ↓", "Show proposed files that save both disk space and estimated texture memory."),
            ] {
                let active = self.query.split_whitespace().any(|s| s.eq_ignore_ascii_case(token));
                filters = filters.child(ui::styled_button_enabled(
                    token, format!("{label}  {}", self.size_counts[i]), BtnStyle::Chip(active),
                    active || self.size_counts[i] > 0,
                ).accessible_name(format!("{hint} {} files", self.size_counts[i]))
                .accessible_checked(active)
                .tooltip(move |_,cx|cx.new(|_|ButtonHint(hint.into())).into())
                .on_click(cx.listener(move |s,_,_,cx| {
                    if let Some(r) = &mut s.pack_review {
                        r.toggle_size_filter(token, &s.p.items);
                        cx.notify();
                    }
                })));
            }
            body = body.child(filters);
        }
        let search = if self.searching {
            format!("{}▏", self.query)
        } else if self.query.is_empty() {
            "Search   Ctrl+F".to_string()
        } else {
            self.query.clone()
        };
        body = body.child(
            div()
                .absolute()
                .left(px(267.))
                .top(px(12.))
                .w(px(225.))
                .h(px(29.))
                .flex()
                .items_center()
                .bg(rgb(ui::BG_INPUT))
                .when(self.searching, |d| d.border_1().border_color(rgb(ui::FOCUS_RING)))
                .child(
                    div()
                        .id("pack-search")
                        .accessible_name("Search optimisation review")
                        .accessible_value(self.query.clone())
                        .on_accessible_value(cx.listener(|s, text: &SharedString, _, cx| {
                            if let Some(review) = &mut s.pack_review {
                                review.query.clear();
                                review.find(text, &s.p.items);
                                cx.notify();
                            }
                        }))
                        .accessible_focused(self.searching)
                        .cursor_text()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .px_2()
                        .child(search)
                        .on_click(cx.listener(|s, _, _, cx| {
                            if let Some(r) = &mut s.pack_review {
                                r.jump = None;
                                r.searching = true;
                                cx.notify();
                            }
                        })),
                )
                .when(self.searching || !self.query.is_empty(), |d| {
                    d.child(
                        ui::styled_button("clear-pack-filter", "×", BtnStyle::Secondary)
                            .accessible_name("Clear optimisation search")
                            .on_click(cx.listener(|s, _, _, cx| {
                                if let Some(r) = &mut s.pack_review {
                                    r.jump = None;
                                    r.cancel_jump();
                                    cx.notify();
                                }
                            })),
                    )
                }),
        );
        let mut tabs = div()
            .absolute()
            .top(px(173.))
            .left(px(16.))
            .right(px(16.))
            .h(px(38.))
            .flex()
            .items_center()
            .gap_1();
        for (index, (title, n)) in [
            ("Textures", self.maps.len()),
            ("Merges", self.candidates.len()),
            ("Geometry", self.warnings.len()),
            ("Findings", self.findings.len()),
            ("Impact", self.plan.changes.len() + self.plan.looks.len()),
            ("Skipped", self.skipped_count()),
        ]
        .into_iter()
        .enumerate()
        {
            if index == 5 && n == 0 {
                continue;
            }
            tabs = tabs.child(
                ui::styled_button(
                    ("review-tab", index),
                    format!("{title}  {n}"),
                    BtnStyle::Chip(self.tab == index),
                )
                .when(self.tab == index, |d| d.accessible_name(format!("{title}, {n}, selected")))
                .on_click(cx.listener(move |s, _, _, cx| {
                    if let Some(review) = &mut s.pack_review {
                        review.select(index, &s.p.items);
                        cx.notify();
                    }
                })),
            );
        }
        let active = self.requested.as_ref().map_or_else(
            || if self.merge { self.plan.rows.len() } else { 0 }, |pairs| pairs.len());
        if !self.candidates.is_empty() {
            tabs = tabs.child(div().flex_1()).child(
                div()
                    .id("merge-identical")
                    .accessible_name("Merge identical models")
                    .accessible_checked(active > 0)
                    .cursor_pointer()
                    .h(px(32.))
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_2()
                    .hover(|s| s.bg(rgb(ui::BG_CONTROL_HOVER)))
                    .child(ui::checkbox(active > 0))
                    .child("Merge identical models")
                    .on_click(cx.listener(move |s, _, _, cx| {
                        if let Some(review) = &mut s.pack_review {
                            review.merge_error = None;
                            if review.pending() || review.plan.rows.is_empty() {
                                let pairs = if active > 0 { Vec::new() } else { review.candidates.clone() };
                                review.request_pairs(pairs, s.index, s.texture, cx);
                                return;
                            }
                            review.merge = !review.merge;
                            if review.merge {
                                review.choices.sync_merges(&mut review.report);
                            }
                            review.update_duplicates(cx);
                            if !review.query.is_empty() {
                                review.filter(&s.p.items);
                            }
                            cx.notify();
                        }
                    })),
            );
        }
        body = body.child(tabs);
        let headers = match self.tab {
            3 => ["Asset", "Texture", "Finding", "Mips", "Same pixels as"],
            4 => ["Look / asset", "Layer / group", "Before", "After", "Status"],
            5 if self.plan.skipped.is_empty() => ["Resource", "", "", "", "Reason skipped"],
            5 => ["Asset", "Match", "Group", "Rows", "Reason skipped"],
            1 => ["Remove", "Keep", "Group", "Source ID", "Action"],
            2 => ["Model", "Check", "LODs", "", ""],
            _ => ["Asset", "Texture", "Before", "After", "Format"],
        };
        let mut table = div()
            .absolute()
            .top(px(217.))
            .left(px(16.))
            .right(px(16.))
            .flex()
            .flex_col();
        let start = self.page * ROWS;
        let focused = self.focused_position();
        for row in 0..=ROWS.min(self.count() - start) {
            let mut cells = if row == 0 {
                headers.map(String::from)
            } else {
                self.row(&studio.p.items, self.index(start + row - 1))
            };
            let mut line = div()
                .h(px(27.))
                .flex()
                .items_center()
                .border_b_1()
                .border_color(rgb(ui::BORDER_SUBTLE))
                .when(row == 0, |d| {
                    d.bg(rgb(ui::BG_CONTROL))
                        .text_color(rgb(ui::TEXT_MUTED))
                        .text_xs()
                })
                .when(row != 0, |d| d.hover(|d| d.bg(rgb(ui::BG_CARD))))
                .when(row > 0 && focused == Some(start + row - 1), |d| {
                    d.bg(rgb(ui::ACCENT_SOFT)).border_l_2().border_color(rgb(ui::FOCUS_RING))
                });
            if self.tab == 1 {
                let slot = div().w(px(30.)).flex_shrink_0().flex().items_center().justify_center();
                line = line.child(slot.when(row > 0, |d| {
                    d.child(ui::checkbox(self.selected(self.candidates[self.index(start + row - 1)][1])))
                }));
            }
            if self.tab == 0 {
                let slot = div().w(px(30.)).flex_shrink_0().flex().items_center().justify_center();
                if row == 0 {
                    line = line.child(slot);
                } else {
                    let file = self.maps[self.index(start + row - 1)].0;
                    let selected = !self.choices.kept.contains(&file);
                    line = line.child(slot.id(("use-copy", row)).h_full()
                        .accessible_name(format!("Optimise {} including all its maps and merged copies", cells[0]))
                        .accessible_checked(selected)
                        .accessible_disabled(self.pending())
                        .when(self.pending(), |d| d.opacity(0.45))
                        .when(!self.pending(), |d| d.cursor_pointer())
                        .child(ui::checkbox(selected))
                        .tooltip(|_,cx| cx.new(|_| ButtonHint("Optimise this file, including all its maps and any merged copies".into())).into())
                        .on_click(cx.listener(move |s,_,_,cx| {
                            cx.stop_propagation();
                            if let Some(r) = &mut s.pack_review && r.toggle_file(file) {
                                r.update_duplicates(cx);
                                cx.notify();
                            }
                        })));
                    if !selected {
                        cells[3] = "Original".into();
                        cells[4] = "Kept    ›".into();
                    }
                }
            }
            let mut display = Vec::from(cells);
            if self.tab == 0 {
                if row == 0 {
                    display.extend(["VRAM".to_owned(), "File".to_owned()]);
                    if let Some((column, reverse)) = self.map_sort {
                        display[column].push_str(if reverse ^ matches!(column, 2 | 3) { " ↓" } else { " ↑" });
                    }
                } else {
                    let (f, m) = self.maps[self.index(start + row - 1)];
                    let file = &r.files[f];
                    let map = &file.maps[m];
                    display.push(signed_size(map.bytes as i128 - map.old_bytes as i128));
                    display.push(signed_size(i128::from(file.after_disk) - i128::from(file.before_disk)));
                }
            }
            if row > 0 {
                let name = display.join(" · ");
                line = line
                    .accessible_name(match self.tab {
                        0 => format!("Compare texture. {name}"),
                        1 => format!("Merge models. {name}"),
                        _ => name,
                    })
                    .accessible_focused(focused == Some(start + row - 1));
            }
            for (column, text) in display.into_iter().enumerate() {
                let fraction: &[f32] = if self.tab == 0 {
                    &[0.195, 0.165, 0.135, 0.135, 0.11, 0.13, 0.13]
                } else if self.tab == 5 && self.plan.skipped.is_empty() {
                    &[0.38, 0., 0., 0., 0.62]
                } else if self.tab == 5 {
                    &[0.19, 0.19, 0.16, 0.13, 0.33]
                } else if self.tab == 2 {
                    &[0.36, 0.5, 0.14, 0., 0.]
                } else if self.tab == 3 {
                    &[0.21, 0.19, 0.23, 0.09, 0.28]
                } else if self.tab == 4 {
                    &[0.2, 0.2, 0.23, 0.23, 0.14]
                } else {
                    &[0.27, 0.26, 0.17, 0.17, 0.13]
                };
                if fraction[column] == 0. {
                    continue;
                }
                let hint = SharedString::from(if self.tab == 0 && row == 0 {
                    let label = match column {
                        5 => "Proposed memory change for this map",
                        6 => "Proposed disk change for the whole file, shown for each map",
                        _ => headers[column],
                    };
                    format!("{label} · Click to sort, reverse, then reset")
                } else if self.tab == 0 && row > 0 && column == 6 {
                    let file = &r.files[self.maps[self.index(start + row - 1)].0];
                    format!("Whole file · {} → {} · Counted once across all maps", size(file.before_disk), size(file.after_disk))
                } else if self.tab == 0 && row > 0 && column >= 3 {
                    let (file, index) = self.maps[self.index(start + row - 1)];
                    let map = &self.report.files[file].maps[index];
                    format!("{} · {} · {} → {}{}", map.role,map.reason.unwrap_or_default(),size(map.old_bytes as u64),size(map.bytes as u64),if map.opacity_weighted {" · Alpha weighted"}else{""})
                } else if column == 0 && row > 0 {
                    self.source(&studio.p.items, self.index(start + row - 1))
                        .unwrap_or(&text)
                        .to_owned()
                } else {
                    text.clone()
                });
                let text = if self.tab == 3
                    && column == 4
                    && let Some((file, map)) = text.rsplit_once(" / ")
                {
                    format!("{} / {map}", asset_leaf(file))
                } else {
                    text
                };
                line = line.child(
                    div()
                        .id(("plan-cell", row * 7 + column))
                        .w(relative(fraction[column]))
                        .min_w_0()
                        .px(px(if self.tab == 0 { 5. } else { 8. }))
                        .when(self.tab == 0 && row == 0, |d| {
                            d.accessible_name(format!("Sort by {text}"))
                                .cursor_pointer().hover(|d| d.text_color(rgb(ui::TEXT_PRIMARY)))
                                .on_click(cx.listener(move |s, _, _, cx| {
                                    if let Some(review) = &mut s.pack_review {
                                        review.sort_maps(column, &s.p.items);
                                        cx.notify();
                                    }
                                }))
                        })
                        .when(column >= 5 && row > 0, |d| {
                            let f = self.maps[self.index(start + row - 1)].0;
                            d.text_xs().when(self.choices.kept.contains(&f), |d| d.text_color(rgb(ui::TEXT_DIM)))
                                .when(!self.choices.kept.contains(&f) && text.starts_with('+'), |d| d.text_color(rgb(ui::WARNING_TEXT)))
                        })
                        .truncate()
                        .tooltip(move |_, cx| cx.new(|_| ButtonHint(hint.clone())).into())
                        .child(text),
                );
            }
            if self.tab == 1 && row > 0 {
                let remove = self.candidates[self.index(start + row - 1)][1];
                let line = line.id(("merge-pair",remove)).cursor_pointer()
                    .accessible_checked(self.selected(remove))
                    .tooltip(|_,cx|cx.new(|_|ButtonHint("Click to keep separately or merge textures".into())).into())
                    .on_click(cx.listener(move |s,_,_,cx| {
                        if let Some(r) = &mut s.pack_review {
                            r.searching = false;
                            r.jump = None;
                            r.keyboard_row = None;
                            r.request_pairs(r.toggled(remove), s.index, s.texture, cx);
                        }
                    }));
                #[cfg(all(test, feature = "ui-tests", debug_assertions))]
                let line = line.when(focused == Some(start + row - 1), |d| {
                    d.debug_selector(move || format!("focused-merge-{remove}"))
                });
                table = table.child(line);
            } else if self.tab == 0 && row > 0 {
                let position = start + row - 1;
                let line = line.id(("preview-map",position)).cursor_pointer()
                    .tooltip(|_,cx|cx.new(|_|ButtonHint("Compare original and optimised texture".into())).into())
                    .on_click(cx.listener(move |s,_,_,cx| {
                        if let Some(r) = s.pack_review.as_mut() {
                            r.compare(position,cx);
                        }
                    }));
                table = table.child(line);
            } else {
                table = table.child(line);
            }
        }
        if self.count() == 0 {
            table = table.child(
                div()
                    .p_5()
                    .text_center()
                    .text_color(rgb(ui::TEXT_DIM))
                    .child(match self.tab {
                        _ if !self.query.is_empty() => "No matching rows · Esc clears the filter",
                        1 if studio.p.keep_ids_on_remove => {
                            "Keep IDs is on. No models will be removed."
                        }
                        1 => "No compatible identical models",
                        2 => "No geometry warnings",
                        3 => "No texture findings",
                        4 => "No saved layers or export ID changes",
                        _ => "No textures need optimisation",
                    }),
            );
        }
        body = body.child(table);

        body=body.child(div().absolute().left(px(20.)).right(px(20.)).top(px(517.)).truncate().text_xs()
            .text_color(rgb(if self.merge_error.is_some() { ui::WARNING_TEXT } else { ui::TEXT_DIM }))
            .child(if self.pending() {
                format!("Updating impact for {active} merges…")
            } else if let Some(error) = &self.merge_error {
                format!("Change the merge selection to continue. {error}")
            } else if !self.query.is_empty() && self.can_apply() {
                format!("Showing {} / {} rows · All pages, including hidden rows · {} files · {active} merges · Esc clears filter",self.count(),self.total(),self.report.changed)
            } else if self.tab == 5 {
                format!("Rows   {} / {}   ·   Skipped resources   {}   ·   Models kept separate   {}",
                    self.count(), self.total(), r.unavailable.len(), self.plan.skipped.len())
            } else if r.files.is_empty() {
                "No files processed".into()
            } else if self.tab==1 {
                format!("Merge {active} / {} · Ctrl+↑/↓ selects a row · Space or click toggles merge · Applies across all pages",self.candidates.len())
            } else if self.tab == 0 && !self.maps.is_empty() {
                format!("All pages · {} files to optimise · {} kept · {active} merges · Ctrl+↑/↓ selects a row · Space compares", self.report.changed,self.choices.kept.len())
            } else if self.tab==3 {
                format!("Transparent diffuse bases   {}   ·   Mips present / required   ·   No maps removed",self.report.transparent_diffuse_maps)
            } else if self.tab == 4 {
                format!("Saved layers   {}   ·   Export ID changes   {}   ·   T = texture ID   ·   pack = default collection",self.plan.looks.len(),if self.merge {self.plan.changes.len()}else{0})
            } else {
                format!("All pages   ·   Files to optimise   {}   ·   Keep original   {}   ·   Model merges   {active}",self.report.changed,self.choices.kept.len())
            }));
        let mut footer = div()
            .absolute()
            .bottom_0()
            .left_0()
            .right_0()
            .h(px(60.))
            .border_t_1()
            .border_color(rgb(ui::BORDER_SUBTLE))
            .flex()
            .items_center()
            .px(px(14.))
            .gap(px(4.));
        for (key, label) in [("home", "|‹"), ("left", "‹"), ("right", "›"), ("end", "›|")] {
            if key == "right" {
                let text = if let Some(number) = &self.jump {
                    format!("Go to  {number}▏ / {}", self.pages())
                } else {
                    format!("Page {} / {}", self.page + 1, self.pages())
                };
                footer = footer.child(
                    div()
                        .id("pack-page")
                        .accessible_name(format!("Go to page, {} pages", self.pages()))
                        .accessible_value(self.jump.clone().unwrap_or_else(|| (self.page + 1).to_string()))
                        .accessible_focused(self.jump.is_some())
                        .on_accessible_value(cx.listener(|s, text: &SharedString, _, cx| {
                            if let Some(review) = &mut s.pack_review
                                && text.len() <= 8 && text.bytes().all(|b| b.is_ascii_digit())
                            {
                                review.searching = false;
                                review.jump = Some(text.to_string());
                                cx.notify();
                            }
                        }))
                        .w(px(if w < 800. { 116. } else { 142. }))
                        .text_center()
                        .cursor_pointer()
                        .when(self.jump.is_some(), |d| {
                            d.bg(rgb(ui::BG_INPUT)).text_color(rgb(ui::ACCENT_BORDER))
                        })
                        .hover(|d| d.bg(rgb(ui::BG_CONTROL_HOVER)))
                        .tooltip(|_, cx| {
                            cx.new(|_| ButtonHint("Type a page number and press Enter".into()))
                                .into()
                        })
                        .child(text)
                        .on_click(cx.listener(|s, _, _, cx| {
                            if let Some(review) = &mut s.pack_review {
                                review.searching = false;
                                review.jump = Some(String::new());
                                cx.notify();
                            }
                        })),
                );
            }
            let enabled = if matches!(key, "home" | "left") {
                self.page > 0
            } else {
                self.page + 1 < self.pages()
            };
            footer = footer.child(
                ui::styled_button_enabled(key, label, BtnStyle::Secondary, enabled)
                    .accessible_name(match key {
                        "home" => "First page",
                        "left" => "Previous page",
                        "right" => "Next page",
                        _ => "Last page",
                    })
                    .w(px(34.))
                    .justify_center()
                    .on_click(cx.listener(move |s, _, _, cx| {
                        if let Some(review) = &mut s.pack_review {
                            review.key(key, None, &s.p.items);
                            cx.notify();
                        }
                    })),
            );
        }
        footer = footer.child(div().flex_1());
        if self.tab <= 1 {
            let filtered = !self.query.is_empty();
            let actions = if self.tab == 1 {
                [
                    (true, if filtered {"Keep matches"} else {"Keep all"},
                        "Keep matching models separate across all pages"),
                    (false, if filtered {"Merge matches"} else {"Merge all"},
                        "Merge matching models and combine their variations across all pages"),
                ]
            } else { [
                (true, if filtered {"Keep matches"} else {"Keep all"},
                    "Keep original files across all matching pages, including linked merge copies"),
                (false, if filtered {"Use matches"} else {"Use all"},
                    "Use optimised files across all matching pages, including linked merge copies"),
            ] };
            for (keep,label,hint) in actions {
                footer = footer.child(
                    ui::styled_button_enabled(label, label, BtnStyle::Secondary,
                        self.count() > 0 && (self.tab == 1 || !self.pending()))
                        .accessible_name(hint)
                        .tooltip(move |_,cx|cx.new(|_|ButtonHint(hint.into())).into())
                        .on_click(cx.listener(move |s,_,_,cx| {
                            if let Some(r) = &mut s.pack_review {
                                if r.count() == 0 { return; }
                                if r.tab == 1 {
                                    r.searching = false;
                                    r.jump = None;
                                    r.request_pairs(r.matching_pairs(keep), s.index, s.texture, cx);
                                    return;
                                }
                                r.choose_matches(keep);
                                r.update_duplicates(cx);
                                cx.notify();
                            }
                        })),
                );
            }
            footer = footer.child(div().flex_1());
        }
        let report_only = self.report_only();
        let action = if report_only {
            "Save report"
        } else if self.choices.kept.is_empty() && active == self.candidates.len() {
            "Apply all"
        } else {
            "Apply choices"
        };
        for (apply, label, width) in [(false, "Cancel", 72.), (true, action, 160.)] {
            let enabled = !apply || self.can_apply();
            let hint = if r.files.is_empty() {
                "No files were processed. Check the skipped resources before trying again."
            } else if self.pending() {
                "Wait for the merge impact to update."
            } else if self.merge_error.is_some() {
                "Change the merge selection before applying."
            } else if report_only {
                "Save optimisation.json in the project assets folder without changing any garments."
            } else if !r.unavailable.is_empty() {
                "Apply across all pages. Skipped resources stay unchanged."
            } else {
                "Apply to this project across all pages. Undo restores the original links."
            };
            footer = footer.child(
                ui::styled_button_enabled(
                    label,
                    if apply && !self.searching && self.jump.is_none() {
                        format!("{label}   Ctrl+Enter")
                    } else {
                        label.to_owned()
                    },
                    if apply {
                        BtnStyle::Primary
                    } else {
                        BtnStyle::Secondary
                    },
                    enabled,
                )
                .w(px(width))
                .justify_center()
                .when(apply, |d| d.tooltip(move |_,cx| cx.new(|_| ButtonHint(hint.into())).into()))
                .when(enabled, |d| d.on_click(cx.listener(move |s, _, _, cx| {
                    if apply {
                        let Some(review) = &mut s.pack_review else { return };
                        if !review.can_apply() || report_only != review.report_only() {
                            return;
                        }
                        review.save_report = report_only;
                    }
                    s.act(Action::PackDecision(apply), cx);
                }))),
            );
        }
        div()
            .absolute()
            .inset_0()
            .accessible_scope()
            .occlude()
            .bg(rgba(0x00000099))
            .child(
                div()
                    .id("optimisation-review")
                    .size_full()
                    .overflow_scroll()
                    .flex()
                    .when(f32::from(viewport.height) >= 600., |d| d.items_center())
                    .when(f32::from(viewport.width) >= w, |d| d.justify_center())
                    .child(body.child(footer)),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{PathBuf, Review, merges};

    #[test]
    fn keyboard_review_tracks_pages_and_blocks_stale_confirmations() -> anyhow::Result<()> {
        let (p, report) = merges::tests::fixture();
        let plan = merges::plan(&p, &report, Default::default(), 0, 0)?;
        let mut r = Review::new(report, tempfile::tempdir()?, PathBuf::new(), plan, &p);
        assert_eq!(r.tab, 1);
        r.candidates.resize(super::ROWS + 1, [0, 2]);
        for _ in 0..=super::ROWS {
            r.move_row(true);
        }
        assert_eq!((r.page, r.keyboard_row), (1, Some(0)));
        r.move_row(false);
        assert_eq!(r.focused_position(), Some(super::ROWS - 1));
        r.key("right", None, &p.items);
        assert_eq!(r.focused_position(), Some(super::ROWS));
        r.find("model1", &p.items);
        assert!(r.focused_position().is_none() && !r.confirm_key());
        r.key("enter", None, &p.items);
        assert_eq!(r.focused_position(), Some(0));
        r.key("2", None, &p.items);
        assert!(!r.confirm_key());
        assert!(r.cancel_jump());
        r.requested = Some(std::sync::Arc::new(Vec::new()));
        assert!(!r.confirm_key());
        r.requested = None;
        r.merge_error = Some("Protected ID".into());
        assert!(!r.can_apply() && !r.confirm_key());
        r.merge_error = None;
        assert!(r.confirm_key() && !r.save_report);
        r.merge = false;
        assert!(r.confirm_key() && r.save_report);
        Ok(())
    }

    #[cfg(all(feature = "ui-tests", debug_assertions))]
    #[gpui::test]
    fn keyboard_merge_changes_only_the_focused_pair_and_escape_discards(cx: &mut gpui::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let (editor, view) = cx.add_window_view(|window, cx| {
            let mut studio = super::Studio::blank(cx.focus_handle());
            studio.focus.focus(window, cx);
            studio.set_project(dir.path().join("pack.vcloth"), true).unwrap();
            let (project, report) = merges::tests::fixture();
            let plan = merges::plan(&project, &report, Default::default(), 0, 0).unwrap();
            studio.p = project;
            studio.pack_review = Some(Box::new(Review::new(
                report, tempfile::tempdir().unwrap(), PathBuf::new(), plan, &studio.p,
            )));
            studio
        });
        view.run_until_parked();
        assert!(view.debug_bounds("focused-merge-1").is_some());
        view.simulate_keystrokes("space");
        editor.update(view, |s, _| {
            let r = s.pack_review.as_ref().unwrap();
            assert!(!r.selected(1) && r.selected(2));
        });
        view.simulate_keystrokes("space ctrl-down space");
        editor.update(view, |s, _| {
            let r = s.pack_review.as_ref().unwrap();
            assert!(r.selected(1) && !r.selected(2));
        });
        view.simulate_keystrokes("ctrl-f m space ctrl-enter");
        editor.update(view, |s, _| {
            assert_eq!(s.pack_review.as_ref().unwrap().query, "m ");
        });
        view.simulate_keystrokes("escape escape");
        view.run_until_parked();
        editor.update(view, |s, _| {
            assert!(s.pack_review.is_none());
            assert_eq!(s.p.items.len(), 3);
            assert!(s.undo.is_empty());
        });
    }

    #[test]
    fn size_filters_use_whole_files_and_warnings_follow_merged_links() -> anyhow::Result<()> {
        let (p, mut report) = merges::tests::fixture();
        let map = |bytes| super::Map {
            name: "trim".into(), role: "diffuse", reason: None, opacity_weighted: false,
            original_format_id: 21, before: [8, 8], after: [4, 4], old_levels: 1, levels: 3,
            old_bytes: 100, bytes, output: Some("DXT1"), alpha: false, oversized: true,
            unreferenced_candidate: false, transparent_diffuse: false, same_pixels_as: None, digest: [0; 32],
        };
        for i in [1, 3, 5] {
            let f = &mut report.files[i];
            f.maps = vec![map(70), map(20)];
            f.before_disk = 100;
            f.after_disk = if i == 3 { 90 } else { 130 };
            f.copy = Some(format!("copy{i}"));
        }
        let plan = merges::plan(&p, &report, Default::default(), 0, 0)?;
        let mut r = Review::new(report, tempfile::tempdir()?, PathBuf::new(), plan, &p);
        assert_eq!(r.size_counts, [2, 1]);
        r.toggle_size_filter("disk+", &p.items);
        assert_eq!(r.count(), 4);
        r.find(" colour0", &p.items);
        assert_eq!(r.count(), 2);
        // Removing a merge must not let the previous plan's peer links change
        // colour2 while only colour0 is visible. Two maps share each file.
        r.requested = Some(std::sync::Arc::new(vec![[0, 1]]));
        assert!(!r.toggle_file(1));
        r.choose_matches(true);
        assert!(r.choices.kept.is_empty());
        assert_eq!((r.report.linked_disk_after, r.report.linked_vram_after), (220, 180));
        r.requested = None;
        r.toggle_pair(&p, 0, 0, 2)?;
        r.choose_matches(true);
        assert_eq!(r.choices.kept.iter().copied().collect::<Vec<_>>(), [1]);
        assert_eq!((r.report.linked_disk_after, r.report.linked_vram_after), (320, 380));
        r.toggle_pair(&p, 0, 0, 2)?;
        r.choose_matches(true);
        assert_eq!(r.choices.kept.iter().copied().collect::<Vec<_>>(), [1, 5]);
        assert_eq!(r.report.oversized_after, 4);
        assert_eq!(r.report.incomplete_mips_after, 4);
        assert_eq!(r.report.linked_oversized_after, 2);
        assert_eq!(r.report.linked_incomplete_mips_after, 2);
        r.cancel_jump();
        r.toggle_size_filter("both-", &p.items);
        r.sort_maps(5, &p.items);
        assert_eq!(r.count(), 2);
        assert!(r.matches.iter().all(|&n| r.maps[n].0 == 3));
        r.toggle_size_filter("disk+", &p.items);
        assert_eq!(r.count(), 4);
        r.choose_matches(false);
        assert!(r.choices.kept.is_empty());
        assert_eq!(r.report.linked_oversized_after, 0);
        assert_eq!(r.report.linked_incomplete_mips_after, 0);
        Ok(())
    }

    #[test]
    fn sort_savings_keeps_file_decisions_and_filtered_map_identity() -> anyhow::Result<()> {
        let (p, mut report) = merges::tests::fixture();
        let map = |name: &str, bytes| super::Map {
            name: name.into(), role: "diffuse", reason: None, opacity_weighted: false,
            original_format_id: 21, before: [8, 8], after: [4, 4], old_levels: 4, levels: 3,
            old_bytes: 100, bytes, output: Some("DXT1"), alpha: false, oversized: false,
            unreferenced_candidate: false, transparent_diffuse: false, same_pixels_as: None, digest: [0; 32],
        };
        report.files[1].maps = vec![map("plain", 150), map("trim", 20)];
        report.files[3].maps = vec![map("pattern", 50)];
        let flagged = &mut report.files[3].maps[0];
        flagged.transparent_diffuse = true;
        flagged.alpha = true;
        flagged.output = Some("DXT5");
        assert_eq!(super::concerns(flagged), ["Transparent base"]);
        for (i, after) in [(1, 900), (3, 500)] {
            report.files[i].before_disk = 1000;
            report.files[i].after_disk = after;
            report.files[i].copy = Some(format!("copy{i}"));
        }
        let plan = merges::plan(&p, &report, Default::default(), 1, 0)?;
        let mut r = Review::new(report, tempfile::tempdir()?, PathBuf::new(), plan, &p);
        r.merge = false;
        r.find("transparent", &p.items);
        assert_eq!(r.count(), 1);
        r.cancel_jump();
        r.sort_maps(5, &p.items);
        assert_eq!(r.maps, [(1,1), (3,0), (1,0)]);
        r.find("colour0", &p.items);
        assert_eq!(r.count(), 2);
        r.choose_matches(true);
        assert_eq!(r.report.after_vram, 250);
        assert_eq!(r.report.after_disk, 1500);
        r.sort_maps(5, &p.items);
        assert_eq!(r.maps[r.index(0)], (1,0));
        assert_eq!(r.maps[r.index(1)], (1,1));
        r.choose_matches(false);
        assert_eq!(r.report.after_vram, 220);
        assert_eq!(r.report.after_disk, 1400);
        r.sort_maps(5, &p.items);
        assert_eq!(r.maps, [(1,0), (1,1), (3,0)]);
        r.cancel_jump();
        r.sort_maps(6, &p.items);
        assert_eq!(r.maps[0], (3,0));
        assert_eq!(super::signed_size(-1024), "−1.0 KiB");
        assert_eq!(super::signed_size(50), "+50 B");
        Ok(())
    }

    #[test]
    fn selective_merges_keep_decisions_and_recalculate_impact() -> anyhow::Result<()> {
        let (p, report) = merges::tests::fixture();
        let plan = merges::plan(&p, &report, Default::default(), 1, 0)?;
        let mut r = Review::new(report, tempfile::tempdir()?, PathBuf::new(), plan, &p);
        r.select(1, &p.items);
        r.find("model1 merge", &p.items);
        r.key("enter", None, &p.items);
        assert_eq!(r.focused_position(), Some(0));
        assert_eq!(r.count(), 1);
        assert_eq!(r.matching_pairs(true), [[0, 2]]);
        r.requested = Some(std::sync::Arc::new(r.matching_pairs(true)));
        assert!(r.toggled(2).is_empty());
        assert_eq!(r.matching_pairs(false), [[0, 1], [0, 2]]);
        r.requested = None;
        r.toggle_pair(&p, 1, 0, 1)?;
        assert_eq!(r.count(), 0);
        assert!(r.focused_position().is_none());
        assert_eq!(r.plan.rows, [[0, 2]]);
        assert!(!r.report_only(), "A merge alone still changes the project");
        let group = &r.plan.merge_groups[0];
        assert_eq!(group.mappings.iter().map(|m| (m.source_row, m.after.texture))
            .collect::<Vec<_>>(), [(0, 0), (2, 0)]);
        assert_eq!(r.plan.items[1], p.items[1]);
        assert_eq!(r.plan.changes.len(), 1);
        r.toggle_pair(&p, 1, 0, 2)?;
        assert_eq!(*r.plan.items, p.items);
        assert!(r.report_only());
        assert!(r.plan.changes.is_empty());
        assert!(r.plan.merge_groups.is_empty());
        assert_eq!(r.total(), 2);
        r.toggle_pair(&p, 1, 0, 1)?;
        assert_eq!(r.plan.rows, [[0, 1]]);
        assert_eq!(r.plan.items[0].textures, ["colour0.ytd", "colour1.ytd"]);
        assert_eq!(r.plan.changes[1][4], "Shift");
        assert_eq!(r.count(), 1);
        r.cancel_jump();
        r.find("model", &p.items);
        r.key("enter", None, &p.items);
        r.move_row(true);
        r.toggle_pair(&p, 1, 0, 2)?;
        assert_eq!(r.focused_position(), Some(1));
        Ok(())
    }

    #[test]
    fn unavailable_files_share_search_with_skipped_merges() -> anyhow::Result<()> {
        let (project, mut report) = merges::tests::fixture();
        report.unavailable.push(("summer/broken.ytd".into(), "Unsupported format".into()));
        let plan = merges::plan(&project, &report, Default::default(), 0, 0)?;
        let mut review = Review::new(report, tempfile::tempdir()?, PathBuf::new(), plan, &project);
        let items = &project.items;
        assert!(review.can_apply());
        assert_eq!(review.tab, 5);
        assert_eq!(review.total(), 3);
        review.find("SUMMER unsupported", items);
        assert_eq!(review.count(), 1);
        assert_eq!(review.row(items, review.index(0))[0], "broken.ytd");
        assert!(review.cancel_jump());
        review.find("model2 unavailable", items);
        assert_eq!(review.count(), 1);
        assert_eq!(review.row(items, review.index(0))[3], "#3 / #1");
        Ok(())
    }

    #[test]
    fn unavailable_only_review_is_read_only_and_keyboard_accessible() -> anyhow::Result<()> {
        let (project, mut report) = merges::tests::fixture();
        report.files.clear();
        report.unavailable.push(("model.ydd".into(), "Missing file".into()));
        let plan = merges::plan(&project, &report, Default::default(), 0, 0)?;
        let mut review = Review::new(report, tempfile::tempdir()?, PathBuf::new(), plan, &project);
        assert!(!review.can_apply());
        assert_eq!(review.tab, 5);
        review.key("tab", None, &project.items);
        assert_eq!(review.tab, 0);
        review.key("up", None, &project.items);
        assert_eq!(review.tab, 5);
        assert_eq!(review.row(&project.items, 0)[4], "Missing file");
        let summary = review.accessibility(&project.items);
        assert!(summary.contains("Missing file") && summary.contains("Apply disabled"));
        Ok(())
    }

    #[test]
    fn skipped_pairs_are_searchable_and_do_not_enable_merges() -> anyhow::Result<()> {
        let (mut project, report) = merges::tests::fixture();
        project.keep_ids_on_remove = true;
        let plan = merges::plan(&project, &report, Default::default(), 0, 0)?;
        let mut review = Review::new(report, tempfile::tempdir()?, PathBuf::new(), plan, &project);
        let items = &project.items;
        review.select(0, items);
        review.key("up", None, items);
        assert_eq!(review.tab, 5);
        assert_eq!(review.total(), 2);
        review.find("model2 remove", items);
        assert_eq!(review.count(), 1);
        assert_eq!(review.row(items, review.index(0))[3], "#3 / #1");
        assert!(review.plan.rows.is_empty());
        review.key("tab", None, items);
        assert_eq!(review.tab, 0);
        Ok(())
    }
}
