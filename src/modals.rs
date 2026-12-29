use super::*;
use crate::Action;
use crate::ui::{self, BtnStyle, Tone};

pub(super) struct ExportOutput {
    pub(super) path: PathBuf,
    resource: bool,
}

#[cfg(all(test, feature = "ui-tests"))]
mod build_tests {
    use crate::{Action, Studio, pack};

    #[gpui::test]
    fn build_wizard_respects_target_and_rechecks_filtered_errors(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            let mut s = Studio::blank(cx.focus_handle());
            let dir = tempfile::tempdir().unwrap();
            s.path = Some(dir.path().join("summer.vcloth"));
            s.p.addon = true;
            s.p.items.push(pack::Item {
                gender: "female".into(),
                slot: "jbib".into(),
                model: dir.path().join("missing.ydd").to_string_lossy().into_owned(),
                tags: vec!["skip".into()],
                ..Default::default()
            });
            s.p.remove_from_build_tags.push("skip".into());
            s.tools.run_checks(&s.p).unwrap();
            assert!(s.health_counts().0 > 0);
            for target in 0..=4 {
                s.run(Action::SelectBuildTarget(target)).unwrap();
                assert_eq!(s.build_uses_tag_rules(), target <= 1);
            }
            s.run(Action::SelectBuildTarget(0)).unwrap();
            // Removing every garment is invalid, even if none of the bad files remain.
            assert!(s.tools.check_fivem_export(&s.p).is_err());
            s.p.items.push(pack::Item {
                tags: vec![],
                ..s.p.items[0].clone()
            });
            assert!(s.tools.check_fivem_export(&s.p).is_err());
            assert!(s.tools.findings.iter().any(|f| f.fatal && f.item == 1));
            let model = dir.path().join("jbib_000_u.ydd");
            let mut files = zip::ZipArchive::new(std::io::Cursor::new(crate::FREEMODE_ZIP)).unwrap();
            std::io::copy(
                &mut files.by_name("mp_f_freemode_01/jbib_000_u.ydd").unwrap(),
                &mut std::fs::File::create(&model).unwrap(),
            )
            .unwrap();
            s.p.items[1].model = model.to_string_lossy().into_owned();
            s.tools.run_checks(&s.p).unwrap();
            let before = s.health_counts();
            let (_, build, _) = s.tools.check_fivem_export(&s.p).unwrap();
            assert_eq!(build.items.len(), 1);
            assert_eq!(s.p.items.len(), 2);
            assert_eq!(s.health_counts(), before);
            assert!(s.tools.findings.iter().any(|f| f.fatal && f.item == 0));
            s.p.addon = false;
            assert!(!s.build_uses_tag_rules());
        });
    }
}

impl tools::State {
    pub(super) fn record_output(&mut self, path: PathBuf) {
        self.output = Some(ExportOutput {
            path,
            resource: false,
        });
    }

    pub(super) fn record_fivem_folder(&mut self, path: PathBuf) {
        // Paired and split builds contain multiple resources below this folder.
        let resource = path.join("fxmanifest.lua").is_file();
        self.output = Some(ExportOutput { path, resource });
    }
}

pub(super) struct LibraryHealth {
    rows: Vec<Option<Tone>>,
    pub(super) affected: usize,
    pub(super) has_blocked_garments: bool,
}

pub(super) struct ModalScroll {
    handle: ScrollHandle,
    anchor: ScrollAnchor,
    settings: Vec<Action>,
    focus_label: Option<String>,
}

const SETTINGS_SECTIONS: [&str; 3] = ["Graphics", "Project", "Automation"];

fn checked_state(checked: bool) -> &'static str {
    if checked { "on" } else { "off" }
}

impl ModalScroll {
    // Register controls in visual order so a hidden option never gets a keyboard stop.
    fn control(
        &mut self,
        cursor: Option<usize>,
        button: Stateful<Div>,
        action: Action,
        label: std::fmt::Arguments<'_>,
        cx: &Context<Studio>,
    ) -> Stateful<Div> {
        let i = self.settings.len();
        self.settings.push(action);
        let focused = cursor == Some(i);
        if focused {
            self.focus_label = Some(label.to_string());
        }
        start::highlight(button, focused)
            .accessible_focused(focused)
            .anchor_scroll(focused.then(|| self.anchor.clone()))
            .on_click(cx.listener(move |s, _, _, cx| {
                s.modal_cursor = Some(i);
                s.activate_setting(action, cx);
            }))
    }

    pub(super) fn reveal(&self, window: &mut Window, cx: &mut Context<Studio>) {
        self.anchor.scroll_to(window, cx);
        window.on_next_frame(|window, _| window.refresh());
    }

    pub(super) fn page(&self, key: &str, cx: &mut Context<Studio>) {
        tools::scroll_page(&self.handle, key, cx);
    }
}

fn next_row(key: &str, cursor: Option<usize>, len: usize) -> Option<usize> {
    let last = len.checked_sub(1)?;
    match key {
        "home" => Some(0),
        "end" => Some(last),
        "up" => Some(cursor.and_then(|i| i.checked_sub(1)).unwrap_or(last)),
        "down" => Some(cursor.map_or(0, |i| (i + 1) % len)),
        _ => None,
    }
}

fn tab_direction(event: &KeyDownEvent) -> Option<&'static str> {
    let key = &event.keystroke;
    if key.key != "tab" || event.is_held {
        return None;
    }
    if key.modifiers == Modifiers::shift() {
        Some("up")
    } else if key.modifiers == Modifiers::default() {
        Some("down")
    } else {
        None
    }
}

fn context_menu_horizontal(
    garment: bool,
    rem: Pixels,
    pointer: Pixels,
    viewport: Pixels,
) -> (Pixels, Pixels) {
    let base = if garment { 228. } else { 210. };
    let available = (viewport - px(4.)).max(px(0.));
    let width = (rem * (base / 16.)).ceil().min(available);
    (pointer.clamp(px(0.), available - width), width)
}

fn recovery_action(
    event: &KeyDownEvent,
    versions: bool,
    cursor: Option<usize>,
    len: usize,
) -> Option<Action> {
    use Action::*;
    let key = &event.keystroke;
    let restore = versions && key.modifiers == Modifiers::shift();
    if event.is_held || !(restore || key.modifiers == Modifiers::default()) {
        return None;
    }
    let i = match key.key.as_str() {
        "escape" if !restore => return Some(CloseModals),
        "r" if !restore => {
            return Some(if versions {
                BrowseVersions
            } else {
                BrowseLocalCopies
            });
        }
        "enter" => cursor?,
        digit => digit.parse::<usize>().ok()?.checked_sub(1)?,
    };
    (i < len).then_some(if restore {
        RestoreVersion(i)
    } else if versions {
        CompareVersion(i)
    } else {
        RecoverLocal(i)
    })
}

impl Studio {
    pub(super) fn modal(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (Option<Stateful<Div>>, Option<ModalScroll>) {
        if self.busy
            || !(self.build_wizard
                || self.settings_modal
                || self.local_copies.is_some()
                || self.history_panel.is_some()
                || self.versions.is_some())
        {
            return (None, None);
        }
        let state = window.use_keyed_state(("modal-body", self.settings_section), cx, |_, _| {
            let handle = ScrollHandle::new();
            let anchor = ScrollAnchor::for_handle(handle.clone());
            (handle, anchor)
        });
        let (handle, anchor) = state.read(cx).clone();
        let mut scroll = ModalScroll {
            handle,
            anchor,
            settings: Vec::new(),
            focus_label: None,
        };
        let body = if let Some(rows) = &self.versions {
            self.versions_dialog(rows, &scroll, cx)
        } else if let Some(rows) = &self.history_panel {
            self.history_dialog(rows, &scroll, cx)
        } else if let Some(rows) = &self.local_copies {
            self.local_copies_dialog(rows, &scroll, cx)
        } else if self.settings_modal {
            self.settings_dialog(&mut scroll, cx)
        } else {
            self.build_wizard_modal(&mut scroll, cx)
        };
        (Some(body), Some(scroll))
    }

    pub(super) fn modal_accessibility(&self, scroll: Option<&ModalScroll>) -> Option<String> {
        if self.busy {
            return None;
        }
        let cursor = self.modal_cursor;
        if let Some(rows) = &self.versions {
            return Some(match cursor.and_then(|i| rows.get(i)) {
                Some(row) => format!("Project backups. {}. {}. Enter to compare, Shift+Enter to restore.", row.label(), row.details()),
                None if rows.is_empty() => "Project backups. No drafts or previous saves available.".into(),
                None => format!("Project backups. {} available. Use arrow keys to choose.", rows.len()),
            });
        }
        if let Some([undo, redo]) = &self.history_panel {
            let undo = undo.first().map_or("No steps", String::as_str);
            let redo = redo.first().map_or("No steps", String::as_str);
            return Some(format!("Operation history. Undo, {undo}. Redo, {redo}. {}", self.history_warnings.join(". ")));
        }
        if let Some(rows) = &self.local_copies {
            return Some(match cursor.and_then(|i| rows.get(i)) {
                Some(row) => format!("Recover local edits. {}. {}. {}", row.label, row.details,
                    if row.available() { "Enter to recover a copy." } else { "Unavailable." }),
                None if rows.is_empty() => "Recover local edits. No local emergency copies found.".into(),
                None => format!("Recover local edits. {} copies. Use arrow keys to choose.", rows.len()),
            });
        }
        if let Some((target, _)) = self.context_menu {
            let title = match target {
                MenuTarget::Garment(i) => garment_title(self.p.items.get(i)?),
                MenuTarget::Project(_) => "Project".into(),
                MenuTarget::Variation(i) => format!("Variation {}", i + 1),
                MenuTarget::Finding(i) => format!("Issue {}", i + 1),
            };
            let actions = self.contextual_actions(target);
            let label = cursor.and_then(|i| actions.get(i)).map_or("Use arrow keys to choose.", |row| row.1);
            return Some(format!("{title} menu. {label}"));
        }
        let focus = scroll.and_then(|s| s.focus_label.as_deref());
        if self.settings_modal {
            return Some(format!("Settings. {}. {}", SETTINGS_SECTIONS[self.settings_section],
                focus.unwrap_or("Tab switches section. Use arrow keys to select and Space to change.")));
        }
        self.build_wizard.then(|| format!("Build clothing pack. {}", focus.unwrap_or("Choose export target.")))
    }

    pub(super) fn modal_key(
        &mut self,
        event: &KeyDownEvent,
        scroll: Option<&ModalScroll>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(scroll) = scroll else { return };
        let key = &event.keystroke;
        let len = if let Some(entries) = &self.versions {
            entries.len()
        } else if let Some(entries) = &self.local_copies {
            entries.len()
        } else {
            scroll.settings.len()
        };
        let row_key = if self.settings_modal {
            review_key(event, false)
        } else {
            tab_direction(event).or_else(|| review_key(event, false))
        };
        if let Some(i) = row_key.and_then(|key| next_row(key, self.modal_cursor, len)) {
            self.modal_cursor = Some(i);
            scroll.reveal(window, cx);
            cx.notify();
            return;
        }
        if self.local_copies.is_some() || self.versions.is_some() {
            if let Some(action) =
                recovery_action(event, self.versions.is_some(), self.modal_cursor, len)
            {
                if let Action::RecoverLocal(i) = action
                    && !self
                        .local_copies
                        .as_ref()
                        .and_then(|rows| rows.get(i))
                        .is_some_and(|entry| entry.available())
                {
                    return;
                }
                self.act(action, cx);
            }
            return;
        }
        let reverse_tab = key.key == "tab" && key.modifiers == Modifiers::shift();
        if event.is_held || !(reverse_tab || key.modifiers == Modifiers::default()) {
            return;
        }
        match key.key.as_str() {
            "escape" | "enter" => self.act(Action::CloseModals, cx),
            "space" => {
                if let Some(&action) = self.modal_cursor.and_then(|i| scroll.settings.get(i)) {
                    self.activate_setting(action, cx);
                }
            }
            "tab" | "left" | "right" if self.settings_modal => {
                self.modal_cursor = None;
                self.settings_section = if self.path.is_none() {
                    2 - self.settings_section
                } else {
                    (self.settings_section
                        + if reverse_tab || key.key == "left" {
                            2
                        } else {
                            1
                        })
                        % 3
                };
                cx.notify();
            }
            _ => {}
        }
    }

    fn activate_setting(&mut self, action: Action, cx: &mut Context<Self>) {
        if matches!(action, Action::Tool(tools::Tool::CollectionName(_))) {
            self.build_wizard = false;
            self.act(Action::Tool(tools::Tool::Page(4)), cx);
        } else if matches!(
            action,
            Action::Tool(tools::Tool::Check | tools::Tool::Page(2))
        ) {
            self.build_wizard = false;
        }
        if matches!(
            action,
            Action::ProjectDetails | Action::ResourceSizeCap | Action::Shortcut(_)
        ) {
            self.settings_modal = false;
        }
        self.act(action, cx);
    }
    // Build after check results are mapped back to the project's original
    // rows. The dot, issue filter and garment count must agree.
    pub(super) fn library_health(&self) -> &LibraryHealth {
        self.tools.library_health.get_or_init(|| {
            let mut rows: Vec<_> = self
                .p
                .items
                .iter()
                .map(|item| {
                    ((item.textures.is_empty() && !item.reserved_drawable)
                        || item.textures.len() > 26)
                        .then_some(Tone::Warning)
                })
                .collect();
            let mut has_blocked_garments = false;
            for finding in &self.tools.findings {
                if finding.project_level {
                    continue;
                }
                if let Some(row) = rows.get_mut(finding.item) {
                    if finding.fatal {
                        has_blocked_garments |= finding.linked_to(&self.p.items);
                        *row = Some(Tone::Danger);
                    } else {
                        row.get_or_insert(Tone::Warning);
                    }
                }
            }
            let affected = rows.iter().flatten().count();
            LibraryHealth {
                rows,
                affected,
                has_blocked_garments,
            }
        })
    }

    pub(super) fn item_health(&self, idx: usize) -> Option<Tone> {
        self.library_health().rows.get(idx).copied().flatten()
    }

    /// The header counts individual findings, including project-wide warnings.
    pub(super) fn health_counts(&self) -> (usize, usize) {
        self.tools
            .check_counts()
            .unwrap_or_else(|| (0, self.library_health().affected))
    }

    pub(super) fn ensure_command(&self) -> Option<String> {
        let output = self.tools.output.as_ref().filter(|o| o.resource)?;
        let name = output.path.file_name()?.to_str()?;
        pack::validate_name(name).ok()?;
        Some(format!("ensure {name}"))
    }

    pub(super) fn selected_build_target(&self) -> u8 {
        if self.p.addon || self.build_target <= 1 {
            self.build_target
        } else {
            0
        }
    }

    fn build_uses_tag_rules(&self) -> bool {
        self.selected_build_target() <= 1
            && self.p.addon
            && (!self.p.remove_from_build_tags.is_empty()
                || !self.p.keep_empty_slot_tags.is_empty()
                || !self.p.metadata_tag_rules.is_empty())
    }

    pub(super) fn submit_build_dialog(&mut self, cx: &mut Context<Self>) {
        // Full-project errors may belong to omitted garments. The export path
        // always checks the actual build before asking for a destination.
        if self.health_counts().0 > 0 && !self.build_uses_tag_rules() {
            self.build_wizard = false;
            self.act(crate::Action::Tool(tools::Tool::Page(2)), cx);
        } else {
            self.act(crate::Action::RunBuildWizard, cx);
        }
    }

    fn build_wizard_modal(&self, scroll: &mut ModalScroll, cx: &mut Context<Self>) -> Stateful<Div> {
        use crate::Action::*;
        let (errors, warnings) = self.health_counts();
        let target = self.selected_build_target();
        let filtered = self.build_uses_tag_rules();
        let targets: [(u8, &str, &str, bool); 5] = [
            (
                0,
                "FiveM resource",
                "Create a new folder for your server. INSTALL.md explains how to start it.",
                true,
            ),
            (
                1,
                "FiveM resource ZIP",
                "Deployable server files in a ZIP. Use Project ZIP for an editable copy.",
                true,
            ),
            (
                2,
                "alt:V Resource",
                "Freemode add-on pack formatted for alt:V servers",
                self.p.addon,
            ),
            (
                3,
                "RAGE MP DLC",
                "Nested dlc.rpf pack formatted for RAGE Multiplayer",
                self.p.addon,
            ),
            (
                4,
                "Single-player DLC",
                "Standalone GTA V Single-Player dlc.rpf pack",
                self.p.addon,
            ),
        ];

        let mut target_list = div().flex().flex_col().gap_2();
        for (id, title, desc, enabled) in targets {
            if !enabled {
                continue;
            }
            let selected = target == id;
            if selected && self.modal_cursor.is_none() {
                let status = if errors > 0 && filtered {
                    format!("{errors} project errors. Tag rules apply before build checks.")
                } else if errors > 0 {
                    format!("{errors} blocking errors. Review issues before building.")
                } else if self.tools.error_count.is_none() {
                    format!("Full check pending. {warnings} warnings.")
                } else {
                    format!("Check complete. {warnings} warnings.")
                };
                scroll.focus_label = Some(format!("{title} selected. {status} Tab for options. Ctrl+Enter to continue."));
            }
            target_list = target_list.child(
                div()
                    .id(("build-target", id as usize))
                    .accessible_name(format!("{title}{}. {desc}", if selected { ", selected" } else { "" }))
                    .accessible_focused(selected && self.modal_cursor.is_none())
                    .anchor_scroll((selected && self.modal_cursor.is_none()).then(|| scroll.anchor.clone()))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .p_3()
                    .rounded_lg()
                    .cursor_pointer()
                    .border_1()
                    .border_color(rgb(if selected {
                        ui::BORDER_STRONG
                    } else {
                        ui::BORDER_SUBTLE
                    }))
                    .bg(rgb(if selected {
                        ui::ACCENT_SOFT
                    } else {
                        ui::BG_CARD
                    }))
                    .hover(|d| {
                        d.bg(rgb(if selected {
                            ui::ACCENT_SOFT
                        } else {
                            ui::BG_CONTROL_HOVER
                        }))
                    })
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(ui::TEXT_PRIMARY))
                                    .child(title),
                            )
                            .child(div().text_xs().text_color(rgb(ui::TEXT_MUTED)).child(desc)),
                    )
                    .child(if selected {
                        ui::badge("Selected", Tone::Accent)
                    } else {
                        ui::badge("Choose", Tone::Neutral)
                    })
                    .on_click(cx.listener(move |s, _, _, cx| s.act(SelectBuildTarget(id), cx))),
            );
        }

        let pack_name = self
            .path
            .as_deref()
            .and_then(Path::file_stem)
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "my_clothing_pack".into());
        let collection_display = if self.p.collection_name.is_empty() {
            format!("{pack_name} (default)")
        } else {
            self.p.collection_name.clone()
        };

        let mut control = |button, action, name: std::fmt::Arguments<'_>| {
            scroll.control(self.modal_cursor, button, action, name, cx)
        };
        let health_card = if errors > 0 {
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_3()
                .p_3()
                .rounded_lg()
                .bg(rgb(ui::DANGER_BG))
                .border_1()
                .border_color(rgb(ui::DANGER_BORDER))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(ui::DANGER_TEXT))
                                .child(format!("{errors} {} error{}", if filtered { "project" } else { "blocking" }, if errors == 1 { "" } else { "s" })),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(ui::TEXT_MUTED))
                                .child(if filtered {
                                    "Build applies your tag rules first. Errors in the exported items still stop the build."
                                } else {
                                    "Review the affected files in Issues before building."
                                }),
                        ),
                )
                .child(
                    control(ui::styled_button("wizard-open-issues", "View issues", BtnStyle::Danger),
                        Tool(tools::Tool::Page(2)), format_args!("View issues")),
                )
        } else if self.tools.error_count.is_none() || warnings > 0 {
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_3()
                .p_3()
                .rounded_lg()
                .bg(rgb(ui::WARNING_BG))
                .border_1()
                .border_color(rgb(ui::WARNING_BORDER))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(ui::WARNING_TEXT))
                                .child(format!(
                                    "{} · {} garments · {} warning{}",
                                    if self.tools.error_count.is_none() {
                                        if self.tools.stale_check {
                                            "Changes since last check"
                                        } else {
                                            "Full check pending"
                                        }
                                    } else {
                                        "Check complete"
                                    },
                                    self.p.items.len(),
                                    warnings,
                                    if warnings == 1 { "" } else { "s" }
                                )),
                        )
                        .child(div().text_xs().text_color(rgb(ui::TEXT_MUTED)).child(
                            if self.tools.error_count.is_none() {
                                "Build checks the files automatically. Run a full check to review issues now."
                            } else {
                                "No blockers. Review recommendations before building."
                            },
                        )),
                )
                .child(
                    control(ui::styled_button("wizard-check", "Run full check", BtnStyle::Secondary),
                        Tool(tools::Tool::Check), format_args!("Run full check")),
                )
        } else {
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_3()
                .p_3()
                .rounded_lg()
                .bg(rgb(ui::SUCCESS_BG))
                .border_1()
                .border_color(rgb(ui::SUCCESS_BORDER))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(ui::SUCCESS_TEXT))
                                .child(format!("Check complete · {} garments", self.p.items.len())),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(ui::TEXT_MUTED))
                                .child("No blockers in the last check. Build checks the export again."),
                        ),
                )
                .child(
                    control(ui::styled_button("wizard-run-check", "Run full check", BtnStyle::Secondary),
                        Tool(tools::Tool::Check), format_args!("Run full check")),
                )
        };

        let options_card = (target <= 1).then(|| ui::section_card("Build options")
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px_2()
                    .py_1()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(div().text_sm().text_color(rgb(ui::TEXT_PRIMARY)).child("Pack mode"))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(ui::TEXT_DIM))
                                    .child(if self.p.addon {
                                        "Add-on: adds new clothing slots without replacing GTA originals"
                                    } else {
                                        "Replacement: replaces existing GTA clothing by filename ID"
                                    }),
                            ),
                    )
                    .child(
                        control(ui::styled_button(
                            "wizard-mode",
                            if self.p.addon { "Add-on" } else { "Replacement" },
                            BtnStyle::Secondary,
                        ), Mode, format_args!("Pack mode, {}", if self.p.addon { "Add-on" } else { "Replacement" })),
                    ),
            )
            .when(self.p.addon, |d| {
                d.child(ui::divider()).child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .px_2()
                        .py_1()
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .child(div().text_sm().text_color(rgb(ui::TEXT_PRIMARY)).child("Collection name"))
                                .child(div().text_xs().text_color(rgb(ui::TEXT_DIM)).child(collection_display.clone())),
                        )
                        .child(
                            control(ui::styled_button("wizard-collection", "Edit", BtnStyle::Secondary)
                                .accessible_name(format!("Edit collection name, {collection_display}")),
                                Tool(tools::Tool::CollectionName(tools::CollectionTarget::Shared)), format_args!("Edit collection name, {collection_display}")),
                        ),
                )
            })
            .child(ui::divider())
            .child(
                control(ui::toggle_row(
                    "wizard-dual",
                    "Include GTA V Enhanced edition",
                    "Export both Legacy and Enhanced assets (requires an Enhanced source folder)",
                    self.tools.dual,
                ).border_1().border_color(rgba(0)), Tool(tools::Tool::Dual),
                    format_args!("Include GTA V Enhanced edition, {}", checked_state(self.tools.dual))),
            )
            .when(self.tools.dual, |d| {
                d.child(
                    div().px_2().child(
                        control(ui::styled_button(
                            "wizard-enhanced-dir",
                            if self.tools.enhanced_source.is_some() {
                                "Change Enhanced source folder…"
                            } else {
                                "Choose Enhanced source folder…"
                            },
                            BtnStyle::Secondary,
                        ), Tool(tools::Tool::ChooseEnhanced), format_args!("Choose Enhanced source folder")),
                    ),
                )
            })
            .child(ui::divider())
            .child(
                control(ui::toggle_row(
                    "wizard-inspector",
                    "Include FiveM Inspector",
                    "Adds JSON reports and an in-game command to check clothing slots and texture counts.",
                    self.tools.inspector,
                ).border_1().border_color(rgba(0)), Tool(tools::Tool::Inspect),
                    format_args!("Include FiveM Inspector, {}", checked_state(self.tools.inspector))),
            ));

        let body = div()
            .flex()
            .flex_col()
            .gap_4()
            .child(health_card)
            .when(target <= 1, |d| d.child(
                div()
                    .text_xs()
                    .text_color(rgb(ui::TEXT_MUTED))
                    .child(format!(
                        "{} · {} · {} · {} garments with map limits",
                        if self.tools.dual { "Legacy + Enhanced" } else { "Legacy" },
                        if filtered { "Build tag rules active" } else { "Full project" },
                        if self.p.addon {
                            "Add-on colours split after 26 per drawable"
                        } else {
                            "Original replacement IDs"
                        },
                        self.p
                            .items
                            .iter()
                            .filter(|i| i.build_map_limits.is_some())
                            .count()
                    )),
            ))
            .when(target > 1, |d| {
                d.child(div().text_xs().text_color(rgb(ui::TEXT_MUTED)).child(
                    "Single edition · All garments included. FiveM tag rules, Enhanced files and Inspector do not apply."
                ))
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(ui::TEXT_MUTED))
                            .child("Export target"),
                    )
                    .child(target_list),
            )
            .children(options_card);

        let close_btn = ui::styled_button("close-build-wizard", "✕", BtnStyle::Ghost)
            .accessible_name("Close build dialog")
            .on_click(cx.listener(|s, _, _, cx| s.act(CloseModals, cx)))
            .into_any_element();

        let footer = div()
            .flex()
            .items_center()
            .gap_2()
            .child(
                ui::styled_button("cancel-build-wizard", "Cancel", BtnStyle::Secondary)
                    .on_click(cx.listener(|s, _, _, cx| s.act(CloseModals, cx))),
            )
            .child(
                ui::styled_button(
                    "confirm-build-wizard",
                    if errors > 0 && !filtered {
                        if errors == 1 {
                            "Review 1 blocking issue"
                        } else {
                            "Review blocking issues"
                        }
                    } else {
                        match target {
                            1 => "Export resource ZIP",
                            2 => "Build alt:V Pack",
                            3 => "Build RAGE MP DLC",
                            4 => "Build single-player DLC",
                            _ => "Build FiveM resource",
                        }
                    },
                    BtnStyle::Primary,
                )
                .on_click(cx.listener(|s, _, _, cx| s.submit_build_dialog(cx))),
            );

        ui::modal_shell(
            "build-wizard-modal",
            "Build clothing pack",
            "↑ ↓ target · Tab then Space for options · F8 check · Ctrl+Enter continue",
            px(580.),
            close_btn,
            body,
            footer,
            &scroll.handle,
        )
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|s, _, _, cx| s.act(CloseModals, cx)),
        )
    }

    fn local_copies_dialog(
        &self,
        entries: &[session::LocalCopy],
        scroll: &ModalScroll,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        use crate::Action::*;
        let body = col()
            .when(entries.is_empty(), |d| {
                d.child(note("No local emergency copies found."))
            })
            .children(entries.iter().enumerate().map(|(i, entry)| {
                let hint = SharedString::from(entry.label.clone());
                row()
                    .id(("recovery-row", i))
                    .when(!entry.available(), |row| row
                        .accessible_name(format!("Unavailable. {}. {}", entry.label, entry.details))
                        .accessible_disabled(true)
                        .accessible_focused(self.modal_cursor == Some(i)))
                    .anchor_scroll((self.modal_cursor == Some(i)).then(|| scroll.anchor.clone()))
                    .gap_2()
                    .py_1()
                    .border_b_1()
                    .border_color(rgb(ui::BORDER_STRONG))
                    .when(self.modal_cursor == Some(i), |r| {
                        r.bg(rgb(ui::ACCENT_SOFT)).border_1().border_color(rgb(ui::FOCUS_RING))
                    })
                    .child(div().w(px(26.)).child(note((i + 1).to_string())))
                    .child(
                        col()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .id(("recovery-path", i))
                                    .truncate()
                                    .text_sm()
                                    .child(entry.label.clone())
                                    .tooltip(move |_, cx| {
                                        cx.new(|_| ButtonHint(hint.clone())).into()
                                    }),
                            )
                            .child(note(entry.details.clone())),
                    )
                    .when(entry.available(), |d| d.child(
                        ui::styled_button(("local-copy", i), "Recover copy…", BtnStyle::Secondary)
                            .accessible_name(format!("Recover copy. {}. {}", entry.label, entry.details))
                            .accessible_focused(self.modal_cursor == Some(i))
                            .on_click(cx.listener(move |s, _, _, cx| s.act(RecoverLocal(i), cx))),
                    ))
                    .when(!entry.available(), |d| d.child(note("Unavailable")))
            }));
        let close = ui::styled_button("close-local-copies", "Close", BtnStyle::Ghost)
            .on_click(cx.listener(|s, _, _, cx| s.act(CloseModals, cx)))
            .into_any_element();
        let footer = row()
            .w_full()
            .justify_between()
            .child(note(
                "Recovery creates a new project folder. External outfit files are excluded.",
            ))
            .child(Self::button("Refresh", BrowseLocalCopies, false, cx));
        ui::modal_shell(
            "local-recovery",
            "Recover local edits",
            "Newest first · Tab or ↑ ↓ then Enter to recover · 1–9 direct · R to refresh",
            px(720.),
            close,
            body,
            footer,
            &scroll.handle,
        )
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|s, _, _, cx| s.act(CloseModals, cx)),
        )
    }

    fn history_dialog(&self, stacks: &[Vec<String>; 2], scroll: &ModalScroll, cx: &Context<Self>) -> Stateful<Div> {
        use crate::Action::*;
        let columns = ["Undo", "Redo"].into_iter().zip(stacks).map(|(heading, entries)| {
            col().flex_1().min_w_0().gap_1()
                .child(div().text_sm().child(format!("{heading} · {}", entries.len())))
                .when(entries.is_empty(), |d| d.child(note("No steps")))
                .children(entries.iter().enumerate().map(|(index, label)| {
                    let detail = label.clone();
                    row().id((heading, index)).w_full().gap_2().px_2().py_1()
                        .accessible_name(format!("{heading} {}. {label}", index + 1))
                        .when(index == 0, |d| d.bg(rgb(ui::ACCENT_SOFT)))
                        .child(div().w(px(20.)).child(note((index + 1).to_string())))
                        .child(div().flex_1().min_w_0().truncate().text_sm().child(label.clone()))
                        .tooltip(move |_, cx| cx.new(|_|AssetHint(detail.clone())).into())
                }))
        });
        let body = col().gap_2()
            .children(self.history_warnings.iter().map(|warning| {
                div().text_xs().text_color(rgb(ui::WARNING_TEXT)).child(warning.clone())
            }))
            .child(div().flex().gap_3().w_full().children(columns));
        let footer = row().w_full().gap_2()
            .child(div().flex_1().child(note("Save project to keep undo history")))
            .when(!self.undo.is_empty(), |d| d.child(Self::button("Undo", Undo, false, cx)))
            .when(!self.redo.is_empty(), |d| d.child(Self::button("Redo", Redo, false, cx)));
        let close = Self::button("Close", CloseModals, false, cx).into_any_element();
        ui::modal_shell("history", "Operation history", "Next step first · Ctrl+Z undo · Ctrl+Y redo · PgUp/PgDn scroll", px(720.), close, body, footer, &scroll.handle)
            .on_mouse_down(MouseButton::Left, cx.listener(|s, _, _, cx| s.act(CloseModals, cx)))
    }

    fn versions_dialog(
        &self,
        entries: &[project::backups::Entry],
        scroll: &ModalScroll,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        use crate::Action::*;
        let body = col()
            .when(entries.is_empty(), |d| {
                d.child(note("No drafts or previous saves available."))
            })
            .children(entries.iter().enumerate().map(|(i, entry)| {
                row()
                    .id(("backup-row", i))
                    .anchor_scroll((self.modal_cursor == Some(i)).then(|| scroll.anchor.clone()))
                    .gap_2()
                    .py_1()
                    .border_b_1()
                    .border_color(rgb(ui::BORDER_STRONG))
                    .when(self.modal_cursor == Some(i), |r| {
                        r.bg(rgb(ui::ACCENT_SOFT)).border_1().border_color(rgb(ui::FOCUS_RING))
                    })
                    .child(div().w(px(18.)).child(note((i + 1).to_string())))
                    .child(div().w(px(132.)).text_sm().child(entry.label()))
                    .child(div().flex_1().child(note(entry.details())))
                    .child(
                        ui::styled_button(("compare-version", i), "Compare", BtnStyle::Secondary)
                            .accessible_name(format!("Compare {}. {}", entry.label(), entry.details()))
                            .accessible_focused(self.modal_cursor == Some(i))
                            .on_click(cx.listener(move |s, _, _, cx| s.act(CompareVersion(i), cx))),
                    )
                    .child(
                        ui::styled_button(("restore-version", i), "Restore", BtnStyle::Secondary)
                            .accessible_name(format!("Restore {}. {}", entry.label(), entry.details()))
                            .on_click(cx.listener(move |s, _, _, cx| s.act(RestoreVersion(i), cx))),
                    )
            }));
        let close = ui::styled_button("close-backups", "Close", BtnStyle::Ghost)
            .on_click(cx.listener(|s, _, _, cx| s.act(CloseModals, cx)))
            .into_any_element();
        let footer = row()
            .w_full()
            .justify_between()
            .child(note(
                "Restore changes this tab only. Ctrl+Z undoes it. Save to keep it.",
            ))
            .child(Self::button("Refresh", BrowseVersions, false, cx));
        ui::modal_shell(
            "project-backups",
            "Project backups",
            "Tab or ↑ ↓ then Enter or 1–9 to compare · Hold Shift to restore · R to refresh",
            px(670.),
            close,
            body,
            footer,
            &scroll.handle,
        )
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|s, _, _, cx| s.act(CloseModals, cx)),
        )
    }

    fn settings_dialog(&self, scroll: &mut ModalScroll, cx: &mut Context<Self>) -> Stateful<Div> {
        use crate::Action::*;
        let mut control = |button, action, name: std::fmt::Arguments<'_>| {
            scroll.control(self.modal_cursor, button, action, name, cx)
        };
        let setting = |title: &'static str, hint: SharedString, controls: Div| {
            row()
                .gap_3()
                .px_2()
                .py_1()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .text_sm()
                                .text_color(rgb(ui::TEXT_PRIMARY))
                                .child(title),
                        )
                        .child(div().text_xs().text_color(rgb(ui::TEXT_DIM)).child(hint)),
                )
                .child(controls.flex_none())
        };
        let button = |id: &'static str, label: &'static str| {
            ui::styled_button(id, label, BtnStyle::Secondary)
        };
        let card = match self.settings_section {
            1 => {
                let cap_label = self.p.resource_size_cap_bytes.map_or_else(
                    || "Off".into(),
                    |bytes| format!("{} MB", details::cap_mb(bytes)),
                );
                let mut card = ui::section_card("Current project & export")
                    .child(setting(
                        "Project details",
                        "Title, author, version and notes stored in this project".into(),
                        row().child(control(
                            button("settings-details", "Edit details"),
                            ProjectDetails,
                            format_args!("Edit project details"),
                        )),
                    ))
                    .child(ui::divider())
                    .child(setting(
                        "FiveM resource size cap",
                        format!("Automatically split large exports · Currently {cap_label}").into(),
                        row().child(control(button("settings-cap", "Set cap")
                            .accessible_name(format!("FiveM resource size cap, {cap_label}")), ResourceSizeCap,
                            format_args!("FiveM resource size cap, {cap_label}"))),
                    ))
                    .child(ui::divider());
                for (id, label, hint, checked, action) in [
                    (
                        "set-auto-dxt",
                        "Auto-compress new textures on export (DXT)",
                        "Applies to future imports. Original files stay unchanged.",
                        self.p.auto_compress_imports,
                        ToggleAutoCompressImports,
                    ),
                    (
                        "set-review-dups",
                        "Review duplicate models on import",
                        "Ask before importing clothing models that already exist in this project",
                        self.p.review_duplicates,
                        ToggleReviewDuplicates,
                    ),
                    (
                        "set-keep-ids",
                        "Keep slot IDs stable when deleting",
                        "Leaves an empty placeholder ID so existing player outfits don't shift",
                        self.p.keep_ids_on_remove,
                        ToggleKeepIds,
                    ),
                    (
                        "set-fill-ids",
                        "Reuse empty slot IDs on import",
                        "Fills reserved placeholder slots when new clothing is imported",
                        self.p.fill_reserved_ids,
                        ToggleFillIds,
                    ),
                    (
                        "set-group-folders",
                        "Organise output by group folders",
                        "Groups exported stream files into subfolders by garment group",
                        self.p.group_folders,
                        ToggleGroupFolders,
                    ),
                    (
                        "set-cat-folders",
                        "Organise output by category folders",
                        "Groups exported stream files by clothing category",
                        self.p.category_folders,
                        ToggleCategoryFolders,
                    ),
                    (
                        "set-linked-assets",
                        "Link local files instead of copying",
                        "Keep originals in place so the project can still find them.",
                        self.p.link_assets,
                        ToggleLinkedAssets,
                    ),
                    (
                        "set-clothes-dump",
                        "Export Durty-compatible clothes dump",
                        "Generates a clothes dump file for external wardrobe scripts",
                        self.p.clothes_dump,
                        ToggleClothesDump,
                    ),
                    (
                        "set-autosave",
                        "Draft autosave",
                        "Periodically saves crash-recovery drafts in the background",
                        !self.p.disable_draft_autosave,
                        ToggleDraftAutosave,
                    ),
                ] {
                    if (matches!(action, ToggleFillIds | ToggleClothesDump) && !self.p.addon)
                        || (matches!(action, ToggleCategoryFolders) && self.p.group_folders)
                    {
                        continue;
                    }
                    let toggle = ui::toggle_row(id, label, hint, checked)
                        .border_1()
                        .border_color(rgba(0));
                    card = card.child(control(toggle, action, format_args!("{label}, {}", checked_state(checked))));
                }
                card
            }
            2 => {
                let running = self.server.is_some();
                let controls = row()
                    .gap_2()
                    .child(control(
                        button(
                            "settings-mcp",
                            if running { "Stop MCP" } else { "Start MCP" },
                        ),
                        Mcp,
                        format_args!("{}", if running { "Stop MCP" } else { "Start MCP" }),
                    ))
                    .when(running, |r| {
                        r.child(control(
                            button("settings-mcp-copy", "Copy config"),
                            CopyConnection,
                            format_args!("Copy config"),
                        ))
                    });
                ui::section_card("Developer and automation (MCP)").child(setting(
                    "Local automation server",
                    if running {
                        "MCP is running. Share the config only with trusted clients."
                    } else {
                        "Clients can control this window, read unsaved work and write local files."
                    }
                    .into(),
                    controls,
                ))
            }
            _ => {
                let samples = match self.renderer.samples {
                    2 => "MSAA 2x",
                    4 => "MSAA 4x",
                    _ => "MSAA off",
                };
                let budget = match self.renderer.budget_mib {
                    128 => "128 MiB",
                    256 => "256 MiB",
                    512 => "512 MiB",
                    _ => "1024 MiB",
                };
                let gpu = self.renderer.accelerated;
                ui::section_card("3D VIEWER & GRAPHICS")
                    .child(setting(
                        "Texture quality",
                        "Original keeps full texture sharpness in the 3D viewer".into(),
                        row().child(control(
                            button("settings-tex-quality", self.renderer.quality.label())
                                .accessible_name(format!("Texture quality, {}", self.renderer.quality.label())),
                            TextureQuality,
                            format_args!("Texture quality, {}", self.renderer.quality.label()),
                        )),
                    ))
                    .child(ui::divider())
                    .child(setting(
                        "Anti-aliasing and VRAM budget",
                        "MSAA smooths edges. VRAM stores textures.".into(),
                        row()
                            .gap_1()
                            .child(control(button("settings-msaa", samples), Antialiasing, format_args!("{samples}")))
                            .child(control(button("settings-vram", budget).accessible_name(format!("VRAM budget, {budget}")),
                                GpuBudget, format_args!("VRAM budget, {budget}"))),
                    ))
                    .child(ui::divider())
                    .child(setting(
                        "3D renderer",
                        if gpu {
                            "Using Direct3D 11 GPU acceleration"
                        } else {
                            "Using CPU software renderer"
                        }
                        .into(),
                        row().child(control(
                            button(
                                "settings-renderer",
                                if gpu {
                                    "Switch to CPU"
                                } else {
                                    "Switch to GPU"
                                },
                            ),
                            Renderer,
                            format_args!("3D renderer, {}", if gpu { "GPU" } else { "CPU" }),
                        )),
                    ))
                    .child(ui::divider())
                    .child(setting(
                        "Keyboard shortcuts",
                        "Find commands and assign custom shortcuts.".into(),
                        row().child(control(
                            button("settings-shortcuts", "Edit shortcuts"),
                            Shortcut(shortcuts::Command::Menu),
                            format_args!("Edit keyboard shortcuts"),
                        )),
                    ))
            }
        };

        let section = self.settings_section;
        let navigation = div().flex().gap_2().children(
            SETTINGS_SECTIONS
                .into_iter()
                .enumerate()
                .filter(|(i, _)| self.path.is_some() || matches!(i, 0 | 2))
                .map(|(i, label)| {
                    ui::styled_button(("settings-section", i), label, BtnStyle::Chip(i == section))
                        .accessible_focused(i == section && self.modal_cursor.is_none())
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.settings_section = i;
                            s.modal_cursor = None;
                            cx.notify();
                        }))
                }),
        );
        let body = div().flex().flex_col().child(card);

        let close_btn = ui::styled_button("close-settings", "✕", BtnStyle::Ghost)
            .accessible_name("Close settings")
            .on_click(cx.listener(|s, _, _, cx| s.act(CloseModals, cx)))
            .into_any_element();

        let footer = div()
            .w_full()
            .flex()
            .items_center()
            .justify_between()
            .child(navigation)
            .child(
                ui::styled_button("done-settings", "Done", BtnStyle::Secondary)
                    .on_click(cx.listener(|s, _, _, cx| s.act(CloseModals, cx))),
            );

        ui::modal_shell(
            [
                "graphics-modal",
                "project-settings-modal",
                "automation-modal",
            ][section],
            "Settings",
            "Tab switches section · ↑ ↓ select · Space changes · Enter closes",
            px(720.),
            close_btn,
            body,
            footer,
            &scroll.handle,
        )
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|s, _, _, cx| s.act(CloseModals, cx)),
        )
    }

    pub(super) fn open_context(
        &mut self,
        target: MenuTarget,
        pos: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        cx.stop_propagation();
        if !self.busy && self.tools.label.is_none() && self.tools.editor.is_none() {
            self.modal_cursor = None;
            self.context_menu = Some((target, pos));
            cx.notify();
        }
    }

    fn contextual_actions(&self, target: MenuTarget) -> Vec<(&'static str, &'static str, Action)> {
        use crate::Action::*;
        use tools::Tool as T;
        match target {
            MenuTarget::Garment(i) if i < self.p.items.len() => {
                let mut actions = vec![
                    (
                        "\u{e73e}",
                        if self.tools.selected.contains(&i) {
                            "Unmark garment"
                        } else {
                            "Mark for bulk edit"
                        },
                        ToggleRowCheck(i),
                    ),
                    ("\u{e8b7}", "Open containing folder", RevealAsset(i, None)),
                    ("\u{e70f}", "Rename garment", Tool(T::EditName)),
                    ("\u{e8ab}", "Flip gender", Flip),
                    ("\u{e71c}", "Change category…", Tool(T::Categories)),
                    ("\u{e8b7}", "Set subfolder…", Tool(T::SetGroupOne(i))),
                    ("\u{e8c8}", "Duplicate garment", Duplicate),
                    ("\u{e945}", "Optimise textures", Tool(T::OptimizeOne(i))),
                ];
                if !self.p.items[i].reserved_drawable || !self.p.keep_ids_on_remove {
                    actions.push((
                        "\u{e74d}",
                        if self.p.keep_ids_on_remove {
                            "Clear and keep slot ID…"
                        } else {
                            "Delete garment…"
                        },
                        Remove,
                    ));
                }
                actions
            }
            MenuTarget::Project(tab) if self.documents().nth(tab).is_some() => vec![
                ("\u{e8a5}", "Switch to project", Tab(tab)),
                ("\u{e74e}", "Save project", Save),
                ("\u{e792}", "Save as…", SaveAs),
                ("\u{e946}", "Project details", ProjectDetails),
                ("\u{e711}", "Close tab", CloseTab),
            ],
            MenuTarget::Variation(n)
                if self
                    .p
                    .items
                    .get(self.index)
                    .is_some_and(|item| n < item.textures.len()) =>
            {
                vec![
                    ("\u{e890}", "Preview texture", PickTexture(n)),
                    ("\u{e70f}", "Edit / paint", Tool(T::Start)),
                    ("\u{e8ac}", "Export DDS", Tool(T::Dds(Some(false)))),
                    (
                        "\u{e8b7}",
                        "Open containing folder",
                        RevealAsset(self.index, Some(n)),
                    ),
                    (
                        "\u{e8ac}",
                        "Replace texture…",
                        ChangeAsset(pack::Asset::Texture(n)),
                    ),
                    ("\u{e8d2}", "Edit texture name", Tool(T::EditTextureName)),
                ]
            }
            MenuTarget::Finding(j) if j < self.tools.findings.len() + self.tools.warnings.len() => {
                let f = self.tools.findings.get(j);
                let (label, action) = tools::issue_fix(&self.p, j, f);
                let mut actions = vec![("\u{e90f}", label, action)];
                if !matches!(action, Tool(T::ReviewIssue(_))) {
                    actions.push(("\u{e946}", "Review issue", Tool(T::ReviewIssue(j))));
                }
                if let Some(f) = f.filter(|f| f.linked_to(&self.p.items)) {
                    actions.push(("\u{e8a7}", "Go to item", Tool(T::ShowFinding(j))));
                    actions.push(("\u{e8b7}", "Open garment folder", RevealAsset(f.item, None)));
                }
                actions
            }
            _ => Vec::new(),
        }
    }

    pub(super) fn context_key(
        &mut self,
        target: MenuTarget,
        event: &KeyDownEvent,
        cx: &mut Context<Self>,
    ) {
        let Some(key) = tab_direction(event).or_else(|| review_key(event, false)) else {
            return;
        };
        let actions = self.contextual_actions(target);
        if let Some(i) = next_row(key, self.modal_cursor, actions.len()) {
            self.modal_cursor = Some(i);
            cx.notify();
        } else if matches!(key, "enter" | "space")
            && let Some(&(_, _, action)) = self.modal_cursor.and_then(|i| actions.get(i))
        {
            self.activate_context(target, action, cx);
        }
    }

    fn activate_context(&mut self, target: MenuTarget, action: Action, cx: &mut Context<Self>) {
        use Action::*;
        use tools::Tool as T;
        self.context_menu = None;
        cx.notify();
        if self.busy {
            return;
        }
        match target {
            MenuTarget::Project(tab) if self.active != tab => {
                self.act(Tab(tab), cx);
                if self.active != tab || matches!(action, Tab(_)) {
                    return;
                }
            }
            MenuTarget::Variation(n)
                if self.texture != n && !matches!(action, PickTexture(_) | RevealAsset(..)) =>
            {
                self.act(PickTexture(n), cx);
                if self.texture != n {
                    return;
                }
            }
            MenuTarget::Garment(i) if !matches!(action, RevealAsset(..) | ToggleRowCheck(_)) => {
                if i >= self.p.items.len() {
                    return;
                }
                self.act(Select(i), cx);
                if self.index != i || self.busy {
                    return;
                }
                match action {
                    Tool(T::EditName | T::Categories) => self.act(Tool(T::Page(0)), cx),
                    Tool(T::SetGroupOne(_)) => self.act(Tool(T::Page(5)), cx),
                    _ => {}
                }
            }
            _ => {}
        }
        if !self.busy {
            self.act(action, cx);
        }
    }

    pub(super) fn context_menu_overlay(
        &self,
        target: MenuTarget,
        pos: Point<Pixels>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let actions = self.contextual_actions(target);
        let garment = match target {
            MenuTarget::Garment(i) => self.p.items.get(i),
            _ => None,
        };
        let row_height = if garment.is_some() { 32. } else { 26. };
        let height = actions.len() as f32 * row_height + if garment.is_some() { 46. } else { 10. };
        let viewport = window.viewport_size();
        let (x, width) =
            context_menu_horizontal(garment.is_some(), window.rem_size(), pos.x, viewport.width);
        let y = f32::from(pos.y)
            .min(f32::from(viewport.height) - height - 4.)
            .max(0.);
        let mut menu = div()
            .absolute()
            .top(px(y))
            .left(x)
            .w(width)
            .p(px(4.))
            .rounded_lg()
            .bg(rgb(ui::BG_PANEL))
            .border_1()
            .border_color(rgb(ui::BORDER_STRONG))
            .shadow_lg()
            // Let item clicks reach mouse-up before the backdrop dismisses the menu.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .when_some(garment, |d, item| {
                d.child(
                    div()
                        .px_2()
                        .py_1()
                        .text_xs()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(ui::TEXT_DIM))
                        .truncate()
                        .child(garment_title(item)),
                )
                .child(ui::divider())
            });
        for (i, (icon, label, action)) in actions.into_iter().enumerate() {
            let danger = matches!(action, Action::Remove);
            menu = menu.when(danger, |d| d.child(ui::divider())).child(
                div()
                    .id(("context-action", i))
                    .accessible_name(label)
                    .accessible_focused(self.modal_cursor == Some(i))
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_2()
                    .h(px(row_height))
                    .rounded_md()
                    .text_sm()
                    .text_color(rgb(if danger {
                        ui::DANGER_TEXT
                    } else {
                        ui::TEXT_PRIMARY
                    }))
                    .cursor_pointer()
                    .when(self.modal_cursor == Some(i), |d| {
                        d.bg(rgb(ui::ACCENT_SOFT))
                            .border_1()
                            .border_color(rgb(ui::FOCUS_RING))
                    })
                    .hover(move |d| {
                        d.bg(rgb(if danger {
                            ui::DANGER_HOVER
                        } else {
                            ui::BG_CONTROL_HOVER
                        }))
                    })
                    .child(ui::icon(icon))
                    .child(div().flex_1().min_w_0().truncate().child(label))
                    .on_click(
                        cx.listener(move |s, _, _, cx| s.activate_context(target, action, cx)),
                    ),
            );
        }
        div()
            .absolute()
            .inset_0()
            .accessible_scope()
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|s, _, _, cx| s.act(Action::CloseContextMenu, cx)),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|s, _, _, cx| s.act(Action::CloseContextMenu, cx)),
            )
            .child(menu)
    }

    pub(super) fn busy_overlay(&self, cx: &mut Context<Self>) -> Div {
        div()
            .absolute()
            .inset_0()
            .accessible_scope()
            .occlude()
            .bg(rgba(0x090909cc))
            .flex()
            .items_center()
            .justify_center()
            .p_6()
            .child(
                div()
                    .w(px(440.))
                    .p_5()
                    .rounded_xl()
                    .bg(rgb(ui::BG_PANEL))
                    .border_1()
                    .border_color(rgb(ui::BORDER_STRONG))
                    .shadow_lg()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .text_lg()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(ui::TEXT_PRIMARY))
                            .child(if self.message.is_empty() {
                                "Working...".to_owned()
                            } else {
                                self.message.clone()
                            }),
                    )
                    .when(self.pending_close.is_some(), |d| {
                        d.child(
                            div()
                                .text_xs()
                                .text_color(rgb(ui::WARNING_TEXT))
                                .child("Closing after this task finishes..."),
                        )
                    })
                    .child(ui::divider())
                    .child({
                        let detail = if self.diagnostic.is_empty() {
                            SharedString::from("Waiting for the current step to finish…")
                        } else {
                            SharedString::from(self.diagnostic.clone())
                        };
                        div().id("busy-detail").accessible_name(detail.clone())
                            .text_xs().text_color(rgb(ui::TEXT_MUTED)).child(detail)
                    })
                    .when_some(self.cancellation.as_ref(), |d, handle| {
                        if let Some(status) = handle.status() {
                            d.child(div().text_xs().text_color(rgb(ui::TEXT_DIM)).child(status))
                        } else {
                            d.child(
                                div().flex().justify_end().pt_1().child(
                                    ui::styled_button(
                                        "busy-cancel",
                                        "Cancel   Esc",
                                        BtnStyle::Secondary,
                                    )
                                    .accessible_name("Cancel current operation, Escape")
                                    .accessible_focused(true)
                                    .on_click(
                                        cx.listener(|s, _, _, cx| {
                                            s.act(Action::CancelOperation, cx)
                                        }),
                                    ),
                                ),
                            )
                        }
                    }),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{Action, context_menu_horizontal, next_row, recovery_action};
    use gpui::{KeyDownEvent, Keystroke, px};

    #[test]
    fn context_menu_scales_with_text_and_stays_inside_viewport() {
        for (rem, compact, garment) in [(16., 210., 228.), (18., 237., 257.), (20., 263., 285.)] {
            for (has_header, expected) in [(false, compact), (true, garment)] {
                let layout = |x, w| context_menu_horizontal(has_header, px(rem), px(x), px(w));
                assert_eq!(layout(40., 940.), (px(40.), px(expected)));
                assert_eq!(layout(939., 940.), (px(936. - expected), px(expected)));
                assert_eq!(layout(-10., 940.), (px(0.), px(expected)));
                assert_eq!(layout(90., 180.), (px(0.), px(176.)));
                assert_eq!(layout(90., 0.), (px(0.), px(0.)));
            }
        }
    }

    #[test]
    fn recovery_shortcuts_only_act_on_explicit_valid_rows() {
        let action = |name, held, versions| {
            recovery_action(
                &KeyDownEvent {
                    keystroke: Keystroke::parse(name).unwrap(),
                    is_held: held,
                    prefer_character_input: false,
                },
                versions,
                Some(1),
                2,
            )
        };
        for key in ["ctrl-1", "ctrl-shift-1", "alt-1", "0", "3", "ctrl-r"] {
            assert!(action(key, false, true).is_none(), "{key}");
            assert!(action(key, false, false).is_none(), "{key}");
        }
        assert!(action("shift-1", true, true).is_none());
        assert!(action("shift-enter", false, false).is_none());
        assert!(matches!(
            action("1", false, true),
            Some(Action::CompareVersion(0))
        ));
        assert!(matches!(
            action("shift-1", false, true),
            Some(Action::RestoreVersion(0))
        ));
        assert!(matches!(
            action("shift-enter", false, true),
            Some(Action::RestoreVersion(1))
        ));
        assert!(matches!(
            action("enter", false, false),
            Some(Action::RecoverLocal(1))
        ));
        assert_eq!(next_row("down", None, 0), None);
        assert_eq!(next_row("up", None, 14), Some(13));
        assert_eq!(next_row("down", Some(13), 14), Some(0));
    }

    #[cfg(feature = "ui-tests")]
    #[gpui::test]
    fn modal_accessibility_tracks_visible_controls(cx: &mut gpui::TestAppContext) {
        use super::{ModalScroll, ScrollAnchor, ScrollHandle};
        use crate::{MenuTarget, Studio, pack};
        let (editor, view) = cx.add_window_view(|_, cx| Studio::blank(cx.focus_handle()));
        editor.update(view, |s, cx| {
            let handle = ScrollHandle::new();
            let mut scroll = ModalScroll {
                anchor: ScrollAnchor::for_handle(handle.clone()),
                handle,
                settings: vec![],
                focus_label: None,
            };
            assert!(s.modal_accessibility(None).is_none());
            s.path = Some("pack.vcloth".into());
            s.settings_modal = true;
            s.settings_section = 1;
            for addon in [false, true] {
                s.p.addon = addon;
                s.p.disable_draft_autosave = addon;
                scroll.settings.clear();
                drop(s.settings_dialog(&mut scroll, cx));
                s.modal_cursor = Some(scroll.settings.len() - 1);
                scroll.settings.clear();
                drop(s.settings_dialog(&mut scroll, cx));
                assert_eq!(
                    s.modal_accessibility(Some(&scroll)).unwrap(),
                    if addon {
                        "Settings. Project. Draft autosave, off"
                    } else {
                        "Settings. Project. Draft autosave, on"
                    }
                );
            }
            s.run(Action::OpenBuildWizard).unwrap();
            s.run(Action::SelectBuildTarget(1)).unwrap();
            scroll.settings.clear();
            drop(s.build_wizard_modal(&mut scroll, cx));
            let target = s.modal_accessibility(Some(&scroll)).unwrap();
            assert!(target.contains("FiveM resource ZIP selected"));
            assert!(target.contains("Full check pending"));
            s.run(Action::CloseModals).unwrap();
            s.versions = Some(vec![]);
            assert!(s.modal_accessibility(None).unwrap().contains("No drafts"));
            s.versions = None;
            s.p.items.push(pack::Item { model: "coat.ydd".into(), ..Default::default() });
            s.context_menu = Some((MenuTarget::Garment(0), Default::default()));
            s.modal_cursor = Some(0);
            assert_eq!(s.modal_accessibility(None).unwrap(), "coat.ydd menu. Mark for bulk edit");
            s.busy = true;
            assert!(s.modal_accessibility(None).is_none());
        });
    }

    #[cfg(all(feature = "ui-tests", debug_assertions))]
    #[gpui::test]
    fn settings_and_context_menu_keyboard_actions(cx: &mut gpui::TestAppContext) {
        use crate::{Studio, pack};
        use gpui::{px, size};
        let dir = tempfile::tempdir().unwrap();
        let (editor, view) = cx.add_window_view(|window, cx| {
            let mut s = Studio::blank(cx.focus_handle());
            s.focus.focus(window, cx);
            s.path = Some(dir.path().join("pack.vcloth"));
            s.p.items.push(pack::Item {
                model: "coat.ydd".into(),
                slot: "jbib".into(),
                gender: "female".into(),
                ..Default::default()
            });
            s.p.disable_draft_autosave = false;
            s.run(Action::SettingsSection(1)).unwrap();
            s
        });
        view.simulate_resize(size(px(960.), px(540.)));
        view.simulate_keystrokes("end space");
        editor.update(view, |s, _| {
            assert!(s.settings_modal && s.p.disable_draft_autosave);
            for addon in [false, true] {
                s.p.addon = addon;
                assert_eq!(s.commands("durty clothes dump").iter()
                    .any(|(_, action)| matches!(action, Action::ToggleClothesDump)), addon);
            }
        });
        view.simulate_keystrokes("left end space");
        editor.update(view, |s, _| {
            assert!(s.palette.is_some() && !s.settings_modal);
        });
        view.simulate_keystrokes("escape shift-f10 down tab");
        editor.update(view, |s, _| {
            assert_eq!(s.modal_cursor, Some(1));
            assert!(s.tools.selected.is_empty());
        });
        view.simulate_keystrokes("shift-tab enter");
        editor.update(view, |s, cx| {
            assert!(s.context_menu.is_none() && s.tools.selected.contains(&0));
            s.p.addon = true;
            s.tools.inspector = false;
            s.act(Action::OpenBuildWizard, cx);
        });
        view.simulate_keystrokes("shift-tab space");
        editor.update(view, |s, _| assert!(s.tools.inspector));
        view.simulate_keystrokes("down down shift-tab");
        editor.update(view, |s, _| {
            assert_eq!(s.selected_build_target(), 2);
            assert_eq!(
                s.modal_cursor,
                Some(0),
                "FiveM-only controls must be skipped"
            );
        });
    }

    #[cfg(feature = "ui-tests")]
    #[gpui::test]
    fn backup_tab_navigation_only_changes_focus(cx: &mut gpui::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("pack.vcloth");
        std::fs::write(crate::project::draft_path(&path), b"draft").unwrap();
        std::fs::write(dir.path().join("pack.vcloth.bak"), b"saved").unwrap();
        let (editor, view) = cx.add_window_view(|window, cx| {
            let mut s = crate::Studio::blank(cx.focus_handle());
            s.focus.focus(window, cx);
            s.path = Some(path);
            s.run(Action::BrowseVersions).unwrap();
            s
        });
        view.simulate_keystrokes("shift-tab");
        editor.update(view, |s, _| {
            assert_eq!(s.modal_cursor, Some(1));
            assert!(s.modal_accessibility(None).unwrap().contains("Previous save"));
        });
        view.simulate_keystrokes("tab");
        editor.update(view, |s, _| {
            assert_eq!(s.modal_cursor, Some(0));
            assert!(s.modal_accessibility(None).unwrap().contains("Autosaved draft"));
            assert!(!s.dirty);
        });
        view.simulate_keystrokes("escape");
        editor.update(view, |s, _| assert!(s.versions.is_none()));
    }

    #[cfg(feature = "ui-tests")]
    #[gpui::test]
    fn context_menu_cannot_trap_name_or_texture_edits(cx: &mut gpui::TestAppContext) {
        use crate::{MenuTarget, Studio, catalog, texture};
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("texture.ytd");
        texture::dictionary_fixture(&path, false, *b"DXT1", 4, 96).unwrap();
        let (editor, view) = cx.add_window_view(|_, cx| Studio::blank(cx.focus_handle()));
        editor.update(view, |s, cx| {
            s.tools.label = Some(catalog::LabelDraft::new(&Default::default()));
            s.open_context(MenuTarget::Garment(0), Default::default(), cx);
            assert!(s.context_menu.is_none());
            s.tools.label = None;
            s.tools.editor = Some(texture::TextureEditor::open(&path).unwrap());
            s.open_context(MenuTarget::Variation(0), Default::default(), cx);
            assert!(s.context_menu.is_none());
            s.tools.editor = None;
        });
    }
}
