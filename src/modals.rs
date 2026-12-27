use super::*;
use crate::Action;
use crate::ui::{self, BtnStyle, Tone};

pub(super) struct ExportOutput {
    pub(super) path: PathBuf,
    resource: bool,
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

impl Studio {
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

    pub(super) fn submit_build_dialog(&mut self, cx: &mut Context<Self>) {
        if self.health_counts().0 > 0 {
            self.build_wizard = false;
            self.act(crate::Action::Tool(tools::Tool::Page(2)), cx);
        } else {
            self.act(crate::Action::RunBuildWizard, cx);
        }
    }

    pub(super) fn build_wizard_modal(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        use crate::Action::*;
        let (errors, warnings) = self.health_counts();
        let target = self.selected_build_target();
        let targets: [(u8, &str, &str, bool); 5] = [
            (
                0,
                "FiveM resource",
                "Standard folder ready to drop into your FiveM server",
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
            target_list = target_list.child(
                div()
                    .id(("build-target", id as usize))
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
                                .child(format!("{errors} blocking error{} found", if errors == 1 { "" } else { "s" })),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(ui::TEXT_MUTED))
                                .child("Fix blocking issues before building so your pack loads cleanly in-game."),
                        ),
                )
                .child(
                    ui::styled_button("wizard-open-issues", "View issues", BtnStyle::Danger)
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.build_wizard = false;
                            s.act(Tool(tools::Tool::Page(2)), cx);
                        })),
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
                                        "Ready to build"
                                    },
                                    self.p.items.len(),
                                    warnings,
                                    if warnings == 1 { "" } else { "s" }
                                )),
                        )
                        .child(div().text_xs().text_color(rgb(ui::TEXT_MUTED)).child(
                            if self.tools.error_count.is_none() {
                                "Not fully checked. Run a full check before exporting."
                            } else {
                                "No blockers. Review recommendations before building."
                            },
                        )),
                )
                .child(
                    ui::styled_button("wizard-check", "Run full check", BtnStyle::Secondary)
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.build_wizard = false;
                            s.act(Tool(tools::Tool::Check), cx);
                        })),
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
                                .child(format!("Ready to build · {} garments", self.p.items.len())),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(ui::TEXT_MUTED))
                                .child("No blocking issues detected."),
                        ),
                )
                .child(
                    ui::styled_button("wizard-run-check", "Run full check", BtnStyle::Secondary)
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.build_wizard = false;
                            s.act(Tool(tools::Tool::Check), cx);
                        })),
                )
        };

        let options_card = ui::section_card("Build options")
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
                        ui::styled_button(
                            "wizard-mode",
                            if self.p.addon { "Add-on" } else { "Replacement" },
                            BtnStyle::Secondary,
                        )
                        .on_click(cx.listener(|s, _, _, cx| s.act(Mode, cx))),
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
                                .child(div().text_xs().text_color(rgb(ui::TEXT_DIM)).child(collection_display)),
                        )
                        .child(
                            ui::styled_button("wizard-collection", "Edit", BtnStyle::Secondary)
                                .on_click(cx.listener(|s, _, _, cx| {
                                    s.build_wizard = false;
                                    s.act(Tool(tools::Tool::Page(4)), cx);
                                    s.act(
                                        Tool(tools::Tool::CollectionName(
                                            tools::CollectionTarget::Shared,
                                        )),
                                        cx,
                                    );
                                })),
                        ),
                )
            })
            .child(ui::divider())
            .child(
                ui::toggle_row(
                    "wizard-dual",
                    "Include GTA V Enhanced edition",
                    "Export both Legacy and Enhanced assets (requires an Enhanced source folder)",
                    self.tools.dual,
                )
                .on_click(cx.listener(|s, _, _, cx| s.act(Tool(tools::Tool::Dual), cx))),
            )
            .when(self.tools.dual, |d| {
                d.child(
                    div().px_2().child(
                        ui::styled_button(
                            "wizard-enhanced-dir",
                            if self.tools.enhanced_source.is_some() {
                                "Change Enhanced source folder…"
                            } else {
                                "Choose Enhanced source folder…"
                            },
                            BtnStyle::Secondary,
                        )
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.act(Tool(tools::Tool::ChooseEnhanced), cx)
                        })),
                    ),
                )
            })
            .child(ui::divider())
            .child(
                ui::toggle_row(
                    "wizard-inspector",
                    "Include in-game Inspector script",
                    "Adds a FiveM helper command to preview & copy clothing slot IDs in-game",
                    self.tools.inspector,
                )
                .on_click(cx.listener(|s, _, _, cx| s.act(Tool(tools::Tool::Inspect), cx))),
            );

        let body = div()
            .flex()
            .flex_col()
            .gap_4()
            .child(health_card)
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(ui::TEXT_MUTED))
                    .child(format!(
                        "{} · Choose destination next · {} · {} garments with map limits",
                        if target <= 1 && self.tools.dual {
                            "Legacy + Enhanced"
                        } else {
                            if target <= 1 {
                                "Legacy"
                            } else {
                                "Single edition"
                            }
                        },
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
            )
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
            .child(options_card);

        let close_btn = ui::styled_button("close-build-wizard", "✕", BtnStyle::Ghost)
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
                    if errors > 0 {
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
                    BtnStyle::Secondary,
                )
                .on_click(cx.listener(|s, _, _, cx| s.submit_build_dialog(cx))),
            );

        ui::modal_shell(
            "build-wizard-modal",
            "Build clothing pack",
            "Up / Down selects the target. F8 checks the pack. Ctrl+Enter continues.",
            px(580.),
            close_btn,
            body,
            footer,
        )
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|s, _, _, cx| s.act(CloseModals, cx)),
        )
    }

    pub(super) fn local_copies_dialog(
        &self,
        entries: &[session::LocalCopy],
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
                    .gap_2()
                    .py_1()
                    .border_b_1()
                    .border_color(rgb(ui::BORDER_STRONG))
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
            "Newest first · 1–9 to recover · R to refresh",
            px(720.),
            close,
            body,
            footer,
        )
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|s, _, _, cx| s.act(CloseModals, cx)),
        )
    }

    pub(super) fn history_dialog(&self, stacks: &[Vec<String>; 2], cx: &Context<Self>) -> Stateful<Div> {
        use crate::Action::*;
        let columns = ["Undo", "Redo"].into_iter().zip(stacks).map(|(heading, entries)| {
            col().flex_1().min_w_0().gap_1()
                .child(div().text_sm().child(format!("{heading} · {}", entries.len())))
                .when(entries.is_empty(), |d| d.child(note("No steps")))
                .children(entries.iter().enumerate().map(|(index, label)| {
                    let detail = label.clone();
                    row().id((heading, index)).w_full().gap_2().px_2().py_1()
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
        ui::modal_shell("history", "Operation history", "Next step first · Ctrl+Z undo · Ctrl+Y redo", px(720.), close, body, footer)
            .on_mouse_down(MouseButton::Left, cx.listener(|s, _, _, cx| s.act(CloseModals, cx)))
    }

    pub(super) fn versions_dialog(
        &self,
        entries: &[project::backups::Entry],
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        use crate::Action::*;
        let body = col()
            .when(entries.is_empty(), |d| {
                d.child(note("No drafts or previous saves available."))
            })
            .children(entries.iter().enumerate().map(|(i, entry)| {
                row()
                    .gap_2()
                    .py_1()
                    .border_b_1()
                    .border_color(rgb(ui::BORDER_STRONG))
                    .child(div().w(px(18.)).child(note((i + 1).to_string())))
                    .child(div().w(px(132.)).text_sm().child(entry.label()))
                    .child(div().flex_1().child(note(entry.details())))
                    .child(
                        ui::styled_button(("compare-version", i), "Compare", BtnStyle::Secondary)
                            .on_click(cx.listener(move |s, _, _, cx| s.act(CompareVersion(i), cx))),
                    )
                    .child(
                        ui::styled_button(("restore-version", i), "Restore", BtnStyle::Secondary)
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
            "Number to compare · Shift + number to restore · R to refresh",
            px(670.),
            close,
            body,
            footer,
        )
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|s, _, _, cx| s.act(CloseModals, cx)),
        )
    }

    pub(super) fn settings_dialog(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        use crate::Action::*;
        let cap_label = self.p.resource_size_cap_bytes.map_or_else(
            || "Off".into(),
            |bytes| format!("{} MB", details::cap_mb(bytes)),
        );

        let pack_card = ui::section_card("Current project & export")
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
                            .child(div().text_sm().text_color(rgb(ui::TEXT_PRIMARY)).child("Project details"))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(ui::TEXT_DIM))
                                    .child("Title, author, version, and notes stored in this project"),
                            ),
                    )
                    .child(
                        ui::styled_button("settings-details", "Edit details", BtnStyle::Secondary)
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.settings_modal = false;
                                s.act(ProjectDetails, cx);
                            })),
                    ),
            )
            .child(ui::divider())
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
                            .child(div().text_sm().text_color(rgb(ui::TEXT_PRIMARY)).child("FiveM resource size cap"))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(ui::TEXT_DIM))
                                    .child(format!("Automatically split large exports · Currently: {cap_label}")),
                            ),
                    )
                    .child(
                        ui::styled_button("settings-cap", "Set cap", BtnStyle::Secondary)
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.settings_modal = false;
                                s.act(ResourceSizeCap, cx);
                            })),
                    ),
            )
            .child(ui::divider())
            .child(
                ui::toggle_row(
                    "set-auto-dxt",
                    "Auto-compress textures on import (DXT)",
                    "",
                    self.p.auto_compress_imports,
                )
                .on_click(cx.listener(|s, _, _, cx| s.act(ToggleAutoCompressImports, cx))),
            )
            .child(
                ui::toggle_row(
                    "set-review-dups",
                    "Review duplicate models on import",
                    "Ask before importing clothing models that already exist in this project",
                    self.p.review_duplicates,
                )
                .on_click(cx.listener(|s, _, _, cx| s.act(ToggleReviewDuplicates, cx))),
            )
            .child(
                ui::toggle_row(
                    "set-keep-ids",
                    "Keep slot IDs stable when deleting",
                    "Leaves an empty placeholder ID so existing player outfits don't shift",
                    self.p.keep_ids_on_remove,
                )
                .on_click(cx.listener(|s, _, _, cx| s.act(ToggleKeepIds, cx))),
            )
            .when(self.p.addon, |d| {
                d.child(
                    ui::toggle_row(
                        "set-fill-ids",
                        "Reuse empty slot IDs on import",
                        "Fills reserved placeholder slots when new clothing is imported",
                        self.p.fill_reserved_ids,
                    )
                    .on_click(cx.listener(|s, _, _, cx| s.act(ToggleFillIds, cx))),
                )
            })
            .child(
                ui::toggle_row(
                    "set-group-folders",
                    "Organise output by group folders",
                    "Groups exported stream files into subfolders by garment group",
                    self.p.group_folders,
                )
                .on_click(cx.listener(|s, _, _, cx| s.act(ToggleGroupFolders, cx))),
            )
            .when(!self.p.group_folders, |d| {
                d.child(
                    ui::toggle_row(
                        "set-cat-folders",
                        "Organise output by category folders",
                        "",
                        self.p.category_folders,
                    )
                    .on_click(cx.listener(|s, _, _, cx| s.act(ToggleCategoryFolders, cx))),
                )
            })
            .child(
                ui::toggle_row(
                    "set-linked-assets",
                    "Link local files instead of copying",
                    "References files where they sit on disk (smaller project folder, don't move originals)",
                    self.p.link_assets,
                )
                .on_click(cx.listener(|s, _, _, cx| s.act(ToggleLinkedAssets, cx))),
            )
            .child(
                ui::toggle_row(
                    "set-clothes-dump",
                    "Export Durty-compatible clothes dump",
                    "Generates a clothes dump file for external wardrobe scripts",
                    self.p.clothes_dump,
                )
                .on_click(cx.listener(|s, _, _, cx| s.act(ToggleClothesDump, cx))),
            )
            .child(
                ui::toggle_row(
                    "set-autosave",
                    "Draft autosave",
                    "Periodically saves crash-recovery drafts in the background",
                    !self.p.disable_draft_autosave,
                )
                .on_click(cx.listener(|s, _, _, cx| s.act(ToggleDraftAutosave, cx))),
            );

        let dev_card = ui::section_card("Developer and automation (MCP)").child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .child(div().text_xs().text_color(rgb(ui::TEXT_MUTED)).child(
                    if self.server.is_some() {
                        "Local MCP automation server is running."
                    } else {
                        "Optional local MCP server for AI/scripted batch workflows."
                    },
                ))
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(
                            ui::styled_button(
                                "settings-mcp",
                                if self.server.is_some() {
                                    "Stop MCP"
                                } else {
                                    "Start MCP"
                                },
                                BtnStyle::Secondary,
                            )
                            .on_click(cx.listener(|s, _, _, cx| s.act(Mcp, cx))),
                        )
                        .when(self.server.is_some(), |d| {
                            d.child(
                                ui::styled_button(
                                    "settings-mcp-copy",
                                    "Copy config",
                                    BtnStyle::Secondary,
                                )
                                .on_click(cx.listener(|s, _, _, cx| s.act(CopyConnection, cx))),
                            )
                        }),
                ),
        );

        let viewer_card =
            ui::section_card("3D VIEWER & GRAPHICS")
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
                                .child(
                                    div()
                                        .text_sm()
                                        .text_color(rgb(ui::TEXT_PRIMARY))
                                        .child("Texture quality"),
                                )
                                .child(div().text_xs().text_color(rgb(ui::TEXT_DIM)).child(
                                    "Original keeps full texture sharpness in the 3D viewer",
                                )),
                        )
                        .child(
                            ui::styled_button(
                                "settings-tex-quality",
                                self.renderer.quality.label(),
                                BtnStyle::Secondary,
                            )
                            .on_click(cx.listener(|s, _, _, cx| s.act(TextureQuality, cx))),
                        ),
                )
                .child(ui::divider())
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
                                .flex_1()
                                .min_w_0()
                                .flex_col()
                                .child(
                                    div()
                                        .text_sm()
                                        .text_color(rgb(ui::TEXT_PRIMARY))
                                        .child("Anti-aliasing and VRAM budget"),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(rgb(ui::TEXT_DIM))
                                        .child("MSAA smooths edges. VRAM stores textures."),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .gap_1()
                                .child(
                                    ui::styled_button(
                                        "settings-msaa",
                                        match self.renderer.samples {
                                            2 => "MSAA 2x",
                                            4 => "MSAA 4x",
                                            _ => "MSAA off",
                                        },
                                        BtnStyle::Secondary,
                                    )
                                    .on_click(cx.listener(|s, _, _, cx| s.act(Antialiasing, cx))),
                                )
                                .child(
                                    ui::styled_button(
                                        "settings-vram",
                                        match self.renderer.budget_mib {
                                            128 => "128 MiB",
                                            256 => "256 MiB",
                                            512 => "512 MiB",
                                            _ => "1024 MiB",
                                        },
                                        BtnStyle::Secondary,
                                    )
                                    .on_click(cx.listener(|s, _, _, cx| s.act(GpuBudget, cx))),
                                ),
                        ),
                )
                .child(ui::divider())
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
                                .child(
                                    div()
                                        .text_sm()
                                        .text_color(rgb(ui::TEXT_PRIMARY))
                                        .child("3D Renderer"),
                                )
                                .child(div().text_xs().text_color(rgb(ui::TEXT_DIM)).child(
                                    if self.renderer.accelerated {
                                        "Using Direct3D 11 GPU acceleration"
                                    } else {
                                        "Using CPU software renderer"
                                    },
                                )),
                        )
                        .child(
                            ui::styled_button(
                                "settings-renderer",
                                if self.renderer.accelerated {
                                    "Switch to CPU"
                                } else {
                                    "Switch to GPU"
                                },
                                BtnStyle::Secondary,
                            )
                            .on_click(cx.listener(|s, _, _, cx| s.act(Renderer, cx))),
                        ),
                );

        let sections = ["Graphics", "Project", "Automation"];
        let section = self.settings_section;
        let navigation = div().flex().gap_2().children(
            sections
                .into_iter()
                .enumerate()
                .filter(|(i, _)| self.path.is_some() || matches!(i, 0 | 2))
                .map(|(i, label)| {
                    ui::styled_button(("settings-section", i), label, BtnStyle::Chip(i == section))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.settings_section = i;
                            cx.notify();
                        }))
                }),
        );
        let body = div().flex().flex_col().child(match section {
            1 => pack_card,
            2 => dev_card,
            _ => viewer_card,
        });

        let close_btn = ui::styled_button("close-settings", "✕", BtnStyle::Ghost)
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
            "Tab to switch sections · Enter to close",
            px(720.),
            close_btn,
            body,
            footer,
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
        if !self.busy {
            self.context_menu = Some((target, pos));
            cx.notify();
        }
    }

    fn contextual_actions(&self, target: MenuTarget) -> Vec<(&'static str, &'static str, Action)> {
        use crate::Action::*;
        use tools::Tool as T;
        match target {
            MenuTarget::Garment(_) => Vec::new(),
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

    fn action_menu(
        &self,
        target: MenuTarget,
        pos: Point<Pixels>,
        viewport: Size<Pixels>,
        cx: &mut Context<Self>,
    ) -> Div {
        let actions = self.contextual_actions(target);
        let x = f32::from(pos.x)
            .min(f32::from(viewport.width) - 214.)
            .max(0.);
        let y = f32::from(pos.y)
            .min(f32::from(viewport.height) - 26. * actions.len() as f32 - 14.)
            .max(0.);
        let mut menu = div()
            .absolute()
            .top(px(y))
            .left(px(x))
            .w(px(210.))
            .p(px(4.))
            .bg(rgb(ui::BG_PANEL))
            .border_1()
            .border_color(rgb(ui::BORDER_STRONG))
            .shadow_lg()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        for (row, (icon, label, action)) in actions.into_iter().enumerate() {
            menu = menu.child(
                div()
                    .id(("context-action", row))
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_2()
                    .h(px(26.))
                    .text_sm()
                    .text_color(rgb(ui::TEXT_PRIMARY))
                    .cursor_pointer()
                    .hover(|d| d.bg(rgb(ui::BG_CONTROL_HOVER)))
                    .child(ui::icon(icon))
                    .child(label)
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.context_menu = None;
                        cx.notify();
                        if s.busy {
                            return;
                        }
                        match target {
                            MenuTarget::Project(tab) if s.active != tab => {
                                s.act(Action::Tab(tab), cx);
                                if s.active != tab || matches!(action, Action::Tab(_)) {
                                    return;
                                }
                            }
                            MenuTarget::Variation(n)
                                if s.texture != n
                                    && !matches!(
                                        action,
                                        Action::PickTexture(_) | Action::RevealAsset(..)
                                    ) =>
                            {
                                s.act(Action::PickTexture(n), cx);
                                if s.texture != n {
                                    return;
                                }
                            }
                            _ => {}
                        }
                        if !s.busy {
                            s.act(action, cx);
                        }
                    })),
            );
        }
        div()
            .absolute()
            .inset_0()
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

    pub(super) fn context_menu_overlay(
        &self,
        target: MenuTarget,
        pos: Point<Pixels>,
        viewport: Size<Pixels>,
        cx: &mut Context<Self>,
    ) -> Div {
        use crate::Action::*;
        let MenuTarget::Garment(idx) = target else {
            return self.action_menu(target, pos, viewport, cx);
        };
        let Some(item) = self.p.items.get(idx) else {
            return div();
        };
        let is_checked = self.tools.selected.contains(&idx);
        let title = garment_title(item);
        let menu_item = |id: &'static str, label: &'static str, danger: bool| {
            div()
                .id(id)
                .px_3()
                .py(px(6.))
                .rounded_md()
                .cursor_pointer()
                .text_sm()
                .text_color(rgb(if danger {
                    ui::DANGER_TEXT
                } else {
                    ui::TEXT_PRIMARY
                }))
                .hover(move |d| {
                    d.bg(rgb(if danger {
                        ui::DANGER_HOVER
                    } else {
                        ui::BG_CONTROL_HOVER
                    }))
                })
                .flex()
                .items_center()
                .gap_2()
                .child(ui::icon(match id {
                    "ctx-del" => "\u{e74d}",
                    "ctx-rename" => "\u{e70f}",
                    "ctx-dup" => "\u{e8c8}",
                    "ctx-flip" => "\u{e8ab}",
                    "ctx-subfolder" | "ctx-folder" => "\u{e8b7}",
                    "ctx-cat" => "\u{e71c}",
                    "ctx-opt" => "\u{e945}",
                    _ => "\u{e73e}",
                }))
                .child(label)
        };
        let menu_w = 216.0_f32;
        let menu_h = if self.p.keep_ids_on_remove {
            316.0_f32
        } else {
            356.0_f32
        };
        let max_x = (f32::from(viewport.width) - menu_w - 12.).max(12.);
        let max_y = (f32::from(viewport.height) - menu_h - 12.).max(48.);
        let x = f32::from(pos.x).clamp(12., max_x);
        let y = f32::from(pos.y).clamp(48., max_y);
        div().absolute().inset_0().child(
            div()
                .id("context-menu-backdrop")
                .size_full()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|s, _, _, cx| s.act(CloseContextMenu, cx)),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(|s, _, _, cx| s.act(CloseContextMenu, cx)),
                )
                .child(
                    div()
                        // Let item clicks reach mouse-up before the backdrop dismisses the menu.
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
                        .absolute()
                        .left(px(x))
                        .top(px(y))
                        .w(px(210.))
                        .p(px(6.))
                        .rounded_lg()
                        .bg(rgb(ui::BG_PANEL))
                        .border_1()
                        .border_color(rgb(ui::BORDER_STRONG))
                        .shadow_lg()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(
                            div()
                                .px_3()
                                .py_1()
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(ui::TEXT_DIM))
                                .truncate()
                                .child(title),
                        )
                        .child(ui::divider())
                        .child(
                            menu_item(
                                "ctx-check",
                                if is_checked {
                                    "Unmark garment"
                                } else {
                                    "Mark for bulk edit"
                                },
                                false,
                            )
                            .on_click(cx.listener(
                                move |s, _, _, cx| {
                                    s.context_menu = None;
                                    s.act(ToggleRowCheck(idx), cx);
                                },
                            )),
                        )
                        .child(
                            menu_item("ctx-folder", "Open containing folder", false).on_click(
                                cx.listener(move |s, _, _, cx| {
                                    s.context_menu = None;
                                    s.act(RevealAsset(idx, None), cx);
                                }),
                            ),
                        )
                        .child(menu_item("ctx-rename", "Rename garment", false).on_click(
                            cx.listener(move |s, _, _, cx| {
                                s.context_menu = None;
                                s.act(Select(idx), cx);
                                s.act(Tool(tools::Tool::Page(0)), cx);
                                s.act(Tool(tools::Tool::EditName), cx);
                            }),
                        ))
                        .child(
                            menu_item("ctx-flip", "Flip gender", false).on_click(cx.listener(
                                move |s, _, _, cx| {
                                    s.context_menu = None;
                                    s.act(Select(idx), cx);
                                    s.act(Flip, cx);
                                },
                            )),
                        )
                        .child(menu_item("ctx-cat", "Change category…", false).on_click(
                            cx.listener(move |s, _, _, cx| {
                                s.context_menu = None;
                                s.act(Select(idx), cx);
                                s.act(Tool(tools::Tool::Page(0)), cx);
                                s.act(Tool(tools::Tool::Categories), cx);
                            }),
                        ))
                        .child(
                            menu_item("ctx-subfolder", "Set subfolder…", false).on_click(
                                cx.listener(move |s, _, _, cx| {
                                    s.context_menu = None;
                                    s.act(Select(idx), cx);
                                    s.act(Tool(tools::Tool::Page(5)), cx);
                                    s.act(Tool(tools::Tool::SetGroupOne(idx)), cx);
                                }),
                            ),
                        )
                        .child(menu_item("ctx-dup", "Duplicate garment", false).on_click(
                            cx.listener(move |s, _, _, cx| {
                                s.context_menu = None;
                                s.act(Select(idx), cx);
                                s.act(Duplicate, cx);
                            }),
                        ))
                        .child(menu_item("ctx-opt", "Optimise textures", false).on_click(
                            cx.listener(move |s, _, _, cx| {
                                s.context_menu = None;
                                s.act(Select(idx), cx);
                                s.act(Tool(tools::Tool::OptimizeOne(idx)), cx);
                            }),
                        ))
                        .when(!self.p.keep_ids_on_remove, |d| {
                            d.child(ui::divider()).child(
                                menu_item("ctx-del", "Delete garment", true).on_click(cx.listener(
                                    move |s, _, _, cx| {
                                        s.context_menu = None;
                                        s.act(Select(idx), cx);
                                        s.act(Remove, cx);
                                    },
                                )),
                            )
                        }),
                ),
        )
    }

    pub(super) fn busy_overlay(&self, cx: &mut Context<Self>) -> Div {
        div()
            .absolute()
            .inset_0()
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
                    .child(
                        div()
                            .w_full()
                            .h(px(4.))
                            .rounded_full()
                            .bg(rgb(ui::BG_INPUT))
                            .border_1()
                            .border_color(rgb(ui::BORDER_SUBTLE))
                            .overflow_hidden()
                            .child(
                                div()
                                    .h_full()
                                    .w(relative(0.38))
                                    .rounded_full()
                                    .bg(rgb(ui::BORDER_STRONG)),
                            ),
                    )
                    .child(div().text_xs().text_color(rgb(ui::TEXT_MUTED)).child(
                        if self.diagnostic.is_empty() {
                            "Waiting for the current step to finish…".to_owned()
                        } else {
                            self.diagnostic.clone()
                        },
                    ))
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
