use super::{Action, FitAction, Studio, outfit::library};
use anyhow::{Context, Result, ensure};
use rfd::{FileDialog, MessageButtons, MessageDialog, MessageDialogResult};
use std::path::{Path, PathBuf};

fn review_fit_file(
    item: usize,
    part: usize,
    path: &Path,
    report: &crate::fit::pipeline::FitReport,
) -> bool {
    let kind = if part == 0 {
        "model".to_owned()
    } else {
        format!("alternate {part}")
    };
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    MessageDialog::new()
        .set_title("Review fit warnings")
        .set_description(format!(
            "Item {} · {kind} · {name}\n\n{}\n\nAllow this fitted file to be exported?",
            item + 1,
            report.warnings.join("\n")
        ))
        .set_buttons(MessageButtons::YesNo)
        .show()
        == MessageDialogResult::Yes
}

impl Studio {
    fn pick_project_copy(&self, title: &str, name: &str) -> Result<Option<PathBuf>> {
        let Some(dest) = FileDialog::new()
            .set_title(title)
            .set_file_name(name)
            .add_filter("Project", &["vcloth"])
            .save_file()
        else {
            return Ok(None);
        };
        ensure!(
            dest.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("vcloth"))
                && !dest.try_exists()?
                && !crate::project::open_paths::occupied(
                    &dest,
                    self.documents().filter_map(|tab| tab.path.as_deref()),
                ),
            "Choose a new .vcloth file."
        );
        Ok(Some(dest))
    }

    pub(super) fn sync_fit_selection(&mut self) {
        let garment = self
            .p
            .items
            .get(self.index)
            .map(|item| Path::new(&item.model));
        self.fit
            .sync_selection(self.path.as_deref(), self.index, garment);
    }

    pub(super) fn refresh_fit_preview(&mut self) {
        self.sync_fit_selection();
        let Some(item) = self.p.items.get(self.index) else {
            return;
        };
        let texture = item.textures.get(self.texture).map(std::path::Path::new);
        let path = if self.fit.open && self.fit.show_after {
            self.fit
                .scratch_ydd
                .as_deref()
                .unwrap_or_else(|| std::path::Path::new(&item.model))
        } else {
            std::path::Path::new(&item.model)
        };
        if let Ok(view) = crate::preview::Preview::load_at(path, texture, self.tools.lod, 0) {
            self.install_preview(false, Some(view));
        }
        if let Some(err) = &self.fit.last_error {
            self.message = format!("Fit to Body: {err}");
        } else if let Some(rep) = &self.fit.last_report {
            self.message = format!(
                "Fit complete ({:?}, {} ms, {}).",
                rep.verdict, rep.elapsed_ms, rep.correspondence_mode
            );
        }
    }

    pub(super) fn fit_action(&mut self, action: FitAction) -> Result<()> {
        self.sync_fit_selection();
        let showing_fit = self.fit.show_after && self.fit.scratch_ydd.is_some();
        match action {
            FitAction::TogglePanel => {
                self.fit.open = !self.fit.open;
                if self.fit.open {
                    // Disable display clipping reduction while Fit to Body is open (§7).
                    if self.fit.saved_reduce_clipping.is_none() {
                        self.fit.saved_reduce_clipping = Some(self.tools.reduce_clipping);
                        self.tools.reduce_clipping = false;
                    }
                } else {
                    self.fit.cancel_job();
                    if let Some(prev) = self.fit.saved_reduce_clipping.take() {
                        self.tools.reduce_clipping = prev;
                    }
                    self.refresh_fit_preview();
                }
            }
            FitAction::PickSourceBody => {
                if let Some(path) = FileDialog::new()
                    .set_title("Choose Source body YDD")
                    .add_filter("Legacy YDD", &["ydd"])
                    .pick_file()
                {
                    self.fit.source_body = Some(path);
                    self.fit.invalidate_export();
                }
            }
            FitAction::PickTargetBody => {
                if let Some(path) = FileDialog::new()
                    .set_title("Choose Target body YDD")
                    .add_filter("Legacy YDD", &["ydd"])
                    .pick_file()
                {
                    self.fit.target_body = Some(path);
                    self.fit.invalidate_export();
                }
            }
            FitAction::UseVisibleSource | FitAction::UseVisibleTarget => {
                let visible = self
                    .tools
                    .base
                    .iter()
                    .enumerate()
                    .find(|(idx, _)| !self.tools.hidden_bodies.contains(idx))
                    .map(|(_, p)| p.clone())
                    .context("No visible base body mesh in the viewport")?;
                if matches!(action, FitAction::UseVisibleSource) {
                    self.fit.source_body = Some(visible);
                } else {
                    self.fit.target_body = Some(visible);
                }
                self.fit.invalidate_export();
            }
            FitAction::RunFit => {
                self.fit.start_fit()?;
                self.message = "Fitting garment in background…".into();
            }
            FitAction::CancelFit => {
                self.fit.cancel_job();
                self.message = "Fit cancelled.".into();
            }
            FitAction::ToggleBeforeAfter => {
                self.fit.show_after = !self.fit.show_after;
                self.refresh_fit_preview();
            }
            FitAction::StrengthDelta(delta) => {
                let next = (self.fit.settings.strength + f64::from(delta) * 0.1).clamp(0.0, 1.0);
                self.fit.set_strength(next);
            }
            FitAction::ClearanceDelta(delta) => {
                let next = (self.fit.settings.clearance_mm + f64::from(delta)).clamp(0.0, 10.0);
                self.fit.set_clearance_mm(next);
            }
            FitAction::Undo => {
                if self.fit.undo()
                    && self.fit.source_body.is_some()
                    && self.fit.target_body.is_some()
                {
                    self.fit.start_fit()?;
                }
            }
            FitAction::Redo => {
                if self.fit.redo()
                    && self.fit.source_body.is_some()
                    && self.fit.target_body.is_some()
                {
                    self.fit.start_fit()?;
                }
            }
            FitAction::Reset => {
                self.fit.reset();
                self.refresh_fit_preview();
                self.message = "Fit reset to original garment.".into();
            }
            FitAction::ToggleAdvanced => {
                self.fit.advanced = !self.fit.advanced;
            }
            FitAction::ToggleEnhancedContact => {
                self.fit.push_history();
                self.fit.settings.enhanced_contact = !self.fit.settings.enhanced_contact;
            }
            FitAction::ToggleRegion(r) => {
                self.fit.toggle_region(r);
            }
            FitAction::PickMap => {
                if let Some(path) = FileDialog::new()
                    .set_title("Load validated PairMap JSON")
                    .add_filter("PairMap JSON", &["json"])
                    .pick_file()
                {
                    self.fit.map_path = Some(path);
                    self.fit.invalidate_export();
                }
            }
            FitAction::AcknowledgeWarnings => {
                if let (Some(path), Some(rep)) = (&self.fit.garment_path, &self.fit.last_report)
                    && rep.verdict == crate::fit::quality::Verdict::Review
                    && review_fit_file(self.index, 0, path, rep)
                {
                    self.fit.acknowledge_warnings()?;
                }
            }
            FitAction::ExportYdd => {
                ensure!(
                    self.fit.can_export_now(),
                    "Run Fit and review warnings for the selected garment first"
                );
                let Some(dest) = FileDialog::new()
                    .set_title("Export fitted Legacy YDD")
                    .set_file_name("fitted.ydd")
                    .add_filter("Legacy YDD", &["ydd"])
                    .save_file()
                else {
                    return Ok(());
                };
                self.fit.export_standalone(&dest)?;
                self.message = format!("Exported fitted YDD to {}.", dest.display());
            }
            FitAction::ExportProjectCopy => {
                let source = self.path.as_deref().context("Open a saved project first")?;
                let item = self
                    .p
                    .items
                    .get(self.index)
                    .context("Select a garment first")?
                    .clone();
                ensure!(
                    !crate::project::enhanced_folder(source).try_exists()?,
                    "Fit project copy requires a Legacy-only project."
                );
                let Some(dest) =
                    self.pick_project_copy("Save fitted Legacy project copy", "fitted.vcloth")?
                else {
                    return Ok(());
                };
                let scratch = tempfile::tempdir()?;
                let mut snapshot = self.p.clone();
                snapshot.link_assets = false;
                snapshot.items[self.index] = self.fit.fit_item_for_project_copy(
                    &item,
                    &scratch.path().join("fit"),
                    |part, path, report| review_fit_file(self.index, part, path, report),
                )?;
                crate::project::save_copy(&dest, source, snapshot)?;
                self.set_project(dest, false)?;
                self.message = "Saved fitted project copy. Original left unchanged.".into();
            }
            FitAction::BatchFitSelected => {
                let source = self.path.as_deref().context("Open a saved project first")?;
                ensure!(
                    !crate::project::enhanced_folder(source).try_exists()?,
                    "Batch Fit requires a Legacy-only project."
                );
                let Some(dest) = self.pick_project_copy(
                    "Save batch-fitted Legacy project copy",
                    "batch_fitted.vcloth",
                )?
                else {
                    return Ok(());
                };
                let indices: Vec<usize> = if self.tools.selected.is_empty() {
                    vec![self.index]
                } else {
                    self.tools.selected.iter().copied().collect()
                };
                let batch_items: Vec<(usize, &crate::pack::Item)> = indices
                    .iter()
                    .map(|&idx| {
                        self.p
                            .items
                            .get(idx)
                            .map(|it| (idx, it))
                            .context("A selected garment is no longer available")
                    })
                    .collect::<Result<_>>()?;
                let scratch = tempfile::tempdir()?;
                let (report, published) = self.fit.fit_batch_for_project_copy(
                    &batch_items,
                    &scratch.path().join("batch"),
                    review_fit_file,
                )?;
                let fitted = published.len();
                let mut snapshot = self.p.clone();
                snapshot.link_assets = false;
                for (idx, model_out, alt_outs) in published {
                    let it = snapshot
                        .items
                        .get_mut(idx)
                        .context("Missing fitted garment")?;
                    it.model = model_out
                        .to_str()
                        .context("Expected UTF-8 staged path")?
                        .to_owned();
                    it.alternates = alt_outs
                        .iter()
                        .map(|p| {
                            p.to_str()
                                .map(str::to_owned)
                                .context("Expected UTF-8 staged path")
                        })
                        .collect::<Result<_>>()?;
                }
                crate::project::save_copy(&dest, source, snapshot)?;
                self.set_project(dest, false)?;
                self.message = format!(
                    "Batch fitted {fitted} item(s) into new project copy. {} skipped ({} ms).",
                    report.skipped, report.elapsed_ms
                );
            }
        }
        if showing_fit
            && self.fit.open
            && self.fit.scratch_ydd.is_none()
            && action != FitAction::Reset
        {
            self.refresh_fit_preview();
        }
        Ok(())
    }

    pub(super) fn repack_uv_copy(&mut self, optimize: bool) -> Result<()> {
        let source = self.path.as_deref().context("Open a saved project first")?;
        let item = self
            .p
            .items
            .get(self.index)
            .context("Select a garment first")?;
        ensure!(
            !crate::project::enhanced_folder(source).try_exists()?,
            "Repack a Legacy-only project to avoid mismatched Enhanced textures."
        );
        let limit = self.p.texture_limit.unwrap_or(1024);
        let title = if optimize {
            format!("Repack UVs in a new Legacy project · Auto DXT · Max {limit} px")
        } else {
            "Repack UVs in a new Legacy project".to_owned()
        };
        let Some(dest) = self.pick_project_copy(&title, "repacked.vcloth")? else {
            return Ok(());
        };
        let scratch = tempfile::tempdir()?;
        let mut snapshot = self.p.clone();
        snapshot.link_assets = false;
        let output = scratch.path().join("uv");
        snapshot.items[self.index] = if optimize {
            crate::uv_repack::repack_optimized(
                item,
                &output,
                limit,
                crate::pack::Compression::AutoAlpha,
            )?
        } else {
            crate::uv_repack::repack(item, &output)?
        };
        crate::project::save_copy(&dest, source, snapshot)?;
        self.set_project(dest, false)?;
        self.message = "UVs repacked in a new project. Original left unchanged.".into();
        Ok(())
    }

    pub(super) fn project_look(&mut self, action: Action) -> Result<()> {
        let project_path = self.path.clone().context("Open a project first")?;
        let project = project_path.as_path();
        let saving = matches!(action, Action::SaveLook);
        if !saving && library::names(project)?.is_empty() {
            anyhow::bail!("No outfits saved here yet. Choose Save look first.");
        }
        let dir = library::directory(project)?;
        let dialog = FileDialog::new()
            .set_directory(&dir)
            .add_filter("Project outfits", &["voutfit"]);
        let picked = if saving {
            dialog
                .set_title("Name this project outfit")
                .set_file_name("Look.voutfit")
                .save_file()
        } else {
            dialog
                .set_title(if matches!(action, Action::DeleteLook) {
                    "Choose a look to delete"
                } else if matches!(action, Action::RenameLook) {
                    "Choose a look to rename"
                } else {
                    "Open a project outfit"
                })
                .pick_file()
        };
        let Some(file) = picked else {
            return Ok(());
        };
        fn look_name<'a>(file: &'a std::path::Path, dir: &std::path::Path) -> Result<&'a str> {
            ensure!(
                file.parent()
                    .context("Missing outfit folder")?
                    .canonicalize()?
                    == dir.canonicalize()?
                    && file
                        .extension()
                        .is_some_and(|e| e.eq_ignore_ascii_case("voutfit")),
                "Choose a .voutfit in {}. Use Load outfit for external files.",
                dir.display()
            );
            file.file_stem()
                .and_then(|s| s.to_str())
                .context("Choose a valid outfit name")
        }
        let name = look_name(&file, &dir)?;
        if matches!(action, Action::RenameLook) {
            let expected = crate::outfit::digest(&library::path(project, name)?)?;
            let Some(target) = FileDialog::new()
                .set_title("Rename saved look")
                .set_directory(&dir)
                .add_filter("Project outfits", &["voutfit"])
                .set_file_name(format!("{name}.voutfit"))
                .save_file()
            else {
                return Ok(());
            };
            let new = look_name(&target, &dir)?;
            if new == name {
                return Ok(());
            }
            let edit = library::rename::rename(project, name, new, &expected)?;
            self.record_edit(super::HistoryEntry::Rename(edit));
            self.message = format!("Renamed {name} to {new}.");
            return Ok(());
        }
        if saving {
            let scene = self.outfit_scene();
            ensure!(
                !scene.appearance.bulk_only || self.tools.selected.is_empty(),
                "Enable marked layers before saving an outfit."
            );
            if library::path(project, name)?.try_exists()? {
                let replaced =
                    library::update_existing(project, name, &self.p.items, &scene, || {
                        MessageDialog::new()
                            .set_title("Replace saved look?")
                            .set_description(format!(
                                "Replace {name} with the current outfit and camera?"
                            ))
                            .set_buttons(MessageButtons::YesNo)
                            .show()
                            == MessageDialogResult::Yes
                    })?;
                let Some(change) = replaced else {
                    return Ok(());
                };
                self.record_look(change);
            } else {
                let change = library::save(project, name, &self.p.items, &scene)?;
                self.record_look(change);
            }
            self.message = format!("Saved project outfit {name}.");
            return Ok(());
        }
        if matches!(action, Action::DeleteLook) {
            let change = library::delete(project, name, || {
                MessageDialog::new()
                    .set_title("Delete saved look?")
                    .set_description(format!("Delete the saved look {name}? Garments and project files will remain intact."))
                    .set_buttons(MessageButtons::YesNo)
                    .show() == MessageDialogResult::Yes
            })?;
            if let Some(change) = change {
                self.record_look(change);
                self.message = format!("Deleted project outfit {name}.");
            }
            return Ok(());
        }
        let (total, gaps) = library::summary(project, name, &self.p.items)?;
        if matches!(action, Action::RemoveLookGap) {
            ensure!(!gaps.is_empty(), "No missing garments in {name}.");
            ensure!(
                total > 1,
                "Keep at least one garment. Replace the missing garment instead."
            );
            for gap in &gaps {
                match MessageDialog::new()
                    .set_title(format!("{name} · {} of {total} missing",gaps.len()))
                    .set_description(format!("Remove {} from this saved look?\n\nNo skips this slot. Project files and garments stay intact.",gap.label))
                    .set_buttons(MessageButtons::YesNoCancel).show() {
                    MessageDialogResult::Yes => {
                        let change = library::remove_gap(project,name,&self.p.items,gap)?;
                        self.record_look(change);
                        self.message = format!("Updated {name} · {} missing",gaps.len()-1);
                        return Ok(());
                    }
                    MessageDialogResult::No => continue,
                    _ => return Ok(()),
                }
            }
            return Ok(());
        }
        if !gaps.is_empty() && gaps.len() < total {
            let result = MessageDialog::new()
                .set_title(format!("{name} · {} of {total} missing",gaps.len()))
                .set_description("Wear the available garments?\n\nYes leaves the saved look unchanged. No opens repair options.")
                .set_buttons(MessageButtons::YesNoCancel).show();
            match result {
                MessageDialogResult::Yes => {
                    let path = library::path(project, name)?;
                    let missing = self.open_available_outfit(&path)?;
                    self.message = format!("Opened {name} · Missing {}", missing.join(", "));
                    return Ok(());
                }
                MessageDialogResult::No => (),
                _ => return Ok(()),
            }
        }
        if !gaps.is_empty() {
            let model = self
                .p
                .items
                .get(self.index)
                .context("Select a replacement garment first")?
                .model
                .clone();
            for gap in &gaps {
                let result = MessageDialog::new()
                    .set_title(format!("{name} · {} missing",gaps.len()))
                    .set_description(format!("Missing {}\n\nReplace with {} · variation {}?\n\nYes updates the saved outfit. No skips this slot.",gap.label,super::filename(&model),self.texture+1))
                    .set_buttons(MessageButtons::YesNoCancel).show();
                match result {
                    MessageDialogResult::Yes => {
                        let change = library::replace(
                            project,
                            name,
                            &self.p.items,
                            gap,
                            self.index,
                            self.texture,
                        )?;
                        self.record_look(change);
                        let remaining = library::gaps(project, name, &self.p.items)?.len();
                        if remaining != 0 {
                            self.message = format!(
                                "{name} · {remaining} missing. Select another replacement and reopen the look."
                            );
                            return Ok(());
                        }
                        break;
                    }
                    MessageDialogResult::No => continue,
                    _ => return Ok(()),
                }
            }
            if !library::gaps(project, name, &self.p.items)?.is_empty() {
                self.message =
                    format!("{name} · select a replacement garment and reopen the look.");
                return Ok(());
            }
        }
        let path = library::path(project, name)?;
        self.open_outfit(&path)?;
        self.message = format!("Opened {name}.");
        Ok(())
    }
}
