//! Keep the live document available while scanning. Only a completed import
//! enters the existing native commit path (undo snapshot and selection load).
mod sizes;
use super::*;
use anyhow::Context as _;
pub(super) use sizes::SizeReview;

pub(super) struct Job {
    token: progress::Cancellation,
    status: progress::Progress,
    document: project::autosave::JobInfo,
    stamp: project::Stamp,
    count: usize,
}

impl Job {
    fn current(&self, studio: &Studio) -> bool {
        // A managed save can relocate the files without editing the revision.
        let same_files = match (&self.stamp, &studio.stamp) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        studio.autosave.current(&self.document)
            && same_files
            && studio.path.as_ref() == Some(&self.document.path)
            && studio.draft_revision == self.document.revision
            && studio.p.items.len() == self.count
    }

    // Keep the full picker (filters, history and reviewed digest) on its owning tab.
    // The worker has joined, so the request no longer shares the picker.
    fn restore_selection(
        self: &Arc<Self>,
        s: &mut Studio,
        picker: &mut Option<Arc<durty_picker::Picker>>,
        cx: &mut Context<Studio>,
    ) {
        let Some(selection) = picker.take() else {
            return;
        };
        let owner = Arc::downgrade(self);
        let tab = if s.import_job.ptr_eq(&owner) {
            s
        } else if let Some(tab) = s.tabs.iter_mut().find(|t| t.import_job.ptr_eq(&owner)) {
            tab
        } else {
            return;
        };
        if Self::editor_available(tab) && Self::overlay_clear(tab) {
            tab.durty_picker = Arc::into_inner(selection);
            return;
        }
        // A cancelled selection can be expensive to recreate. Restore it when
        // the dialog closes, unless the tab is replaced or starts another import.
        let document = tab.autosave.info(&self.document.path, tab.draft_revision);
        let mut selection = Some(selection);
        let subscription = std::rc::Rc::new(std::cell::Cell::new(None));
        let stop = subscription.clone();
        subscription.set(Some(cx.observe_self(move |s, cx| {
            if s.busy {
                return;
            }
            let tab = if s.autosave.current(&document) {
                Some(s)
            } else {
                s.tabs.iter_mut().find(|t| t.autosave.current(&document))
            };
            if let Some(tab) = tab
                && tab.durty_picker.is_none()
                && (tab.import_job.ptr_eq(&owner) || tab.import_job.strong_count() == 0)
            {
                if !Self::editor_available(tab) || !Self::overlay_clear(tab) {
                    return;
                }
                tab.durty_picker = selection.take().and_then(Arc::into_inner);
                cx.notify();
            }
            drop(stop.take());
        })));
    }

    pub(crate) fn editor_available(s: &Studio) -> bool {
        !s.busy
            && s.review.is_none()
            && s.details.is_none()
            && s.tools.editor.is_none()
            && s.tools.label.is_none()
            && s.pack_review.is_none()
            && s.batch_review.is_none()
            && s.versions.is_none()
            && s.shop_review.is_none()
            && s.changes.is_none()
            && s.port_review.is_none()
            && s.durty_picker.is_none()
            && s.quick.is_none()
            && !s.tools.tattoo_open
    }

    pub(crate) fn overlay_clear(s: &Studio) -> bool {
        !s.settings_modal
            && !s.build_wizard
            && s.palette.is_none()
            && s.file_menu.is_none()
            && s.context_menu.is_none()
            && s.history_panel.is_none()
            && s.local_copies.is_none()
            && s.recovery_index.is_none()
            && s.texture_sizes.is_none()
            && s.subfolder_draft.is_none()
    }

    fn can_publish(&self, s: &Studio) -> bool {
        self.current(s) && !self.token.is_cancelled() && Self::editor_available(s)
    }

    fn can_commit(&self, s: &Studio) -> bool {
        self.can_publish(s) && Self::overlay_clear(s)
    }
}

const TEXTURES: &[&str] = &["ytd", "png", "jpg", "jpeg", "dds"];

pub(super) fn texture_paths(paths: &[PathBuf]) -> bool {
    !paths.is_empty()
        && paths.iter().all(|path| {
            path.extension()
                .is_some_and(|ext| TEXTURES.iter().any(|kind| ext.eq_ignore_ascii_case(kind)))
        })
}

pub(super) fn choose_textures() -> Option<Vec<PathBuf>> {
    rfd::FileDialog::new()
        .set_title("Add texture variations")
        .add_filter("Textures", TEXTURES)
        .pick_files()
}

// Navigation doesn't change the project revision. Capture the row, template
// and dictionary entry before opening a picker or starting any conversion.
pub(super) struct VariationTarget {
    row: usize,
    texture: usize,
    selected_entry: usize,
    item: pack::Item,
    addon: bool,
    fill: bool,
}

pub(super) struct Variations {
    row: usize,
    texture: usize,
    selected_entry: usize,
    pub(super) item: pack::Item,
    generated: Option<tempfile::TempDir>,
    pub(super) first: usize,
    entry: Option<usize>,
    pub(super) filled: usize,
    count: usize,
}

impl VariationTarget {
    pub(super) fn capture(studio: &Studio) -> Result<Self> {
        Self::for_project(&studio.p, studio.index, studio.texture, studio.tools.entry)
    }

    pub(super) fn for_project(
        project: &Project,
        row: usize,
        texture: usize,
        selected_entry: usize,
    ) -> Result<Self> {
        Ok(Self {
            row,
            texture,
            selected_entry,
            item: project
                .items
                .get(row)
                .context("Select a garment")?
                .clone(),
            addon: project.addon,
            fill: project.addon && project.fill_reserved_ids,
        })
    }

    pub(super) fn import_files(
        self,
        paths: &[PathBuf],
        template: Option<&Path>,
        resize: bool,
    ) -> Result<Variations> {
        let Some(base) = self.base(paths, template) else {
            let name = preview::Preview::missing_clothing_diffuse(Path::new(&self.item.model))
                .context("Cannot infer a diffuse name. Supply a YTD template.")?
                .context("Supply a matching YTD template for image files.")?;
            return self.convert(paths, None, Some(&name));
        };
        let approval = if resize {
            sizes::Approval::inspect(&self, &base, paths)?
        } else {
            None
        };
        self.convert_checked(paths, Some(&base), None, approval.as_ref())
    }

    pub(super) fn prepare(self, paths: &[PathBuf]) -> Result<Option<Variations>> {
        match self.stage(paths.to_vec(), false)? {
            Some(Prepared::Variations(batch)) => Ok(Some(*batch)),
            None => Ok(None),
            _ => unreachable!(),
        }
    }

    fn stage(self, paths: Vec<PathBuf>, interactive: bool) -> Result<Option<Prepared>> {
        progress::checkpoint()?;
        let template = if self.item.textures.is_empty()
            && !paths
                .iter()
                .any(|p| p.extension().is_some_and(|s| s.eq_ignore_ascii_case("ytd")))
        {
            let model = Path::new(&self.item.model);
            if let Ok(Some(name)) = preview::Preview::missing_clothing_diffuse(model) {
                return self
                    .convert(&paths, None, Some(&name))
                    .map(|v| Some(Prepared::Variations(Box::new(v))));
            }
            let Some(path) = rfd::FileDialog::new()
                .set_title("Choose a matching YTD template")
                .add_filter("Texture dictionary", &["ytd"])
                .pick_file()
            else {
                return Ok(None);
            };
            Some(path)
        } else {
            None
        };
        let base = self.base(&paths, template.as_deref());
        if interactive
            && let Some(template) = &base
            && let Some(approval) = sizes::Approval::inspect(&self, template, &paths)?
        {
            return Ok(Some(Prepared::Sizes(Box::new(SizeReview::new(
                self,
                paths,
                template.clone(),
                approval,
            )))));
        }
        self.convert(&paths, base.as_deref(), None)
            .map(|v| Some(Prepared::Variations(Box::new(v))))
    }

    fn base(&self, paths: &[PathBuf], template: Option<&Path>) -> Option<PathBuf> {
        self.item
            .textures
            .get(self.texture)
            .map(PathBuf::from)
            .or_else(|| template.map(Path::to_path_buf))
            .or_else(|| {
                paths
                    .iter()
                    .find(|p| p.extension().is_some_and(|s| s.eq_ignore_ascii_case("ytd")))
                    .cloned()
            })
    }

    pub(super) fn convert(
        self,
        paths: &[PathBuf],
        template: Option<&Path>,
        diffuse: Option<&str>,
    ) -> Result<Variations> {
        self.convert_checked(paths, template, diffuse, None)
    }

    fn convert_checked(
        self,
        paths: &[PathBuf],
        template: Option<&Path>,
        diffuse: Option<&str>,
        approval: Option<&sizes::Approval>,
    ) -> Result<Variations> {
        let base = self.base(paths, template);
        use anyhow::ensure;
        ensure!(!paths.is_empty(), "Choose textures first.");
        let Self {
            row,
            texture,
            selected_entry,
            mut item,
            addon,
            fill,
        } = self;
        let start = item.textures.len();
        let mut first = start;
        let mut filled = 0;
        ensure!(
            addon || start + paths.len() <= 26,
            "Replacement garments support at most 26 textures."
        );
        let mut generated = None;
        let entry = if start == 0 { 0 } else { selected_entry };
        for (i, path) in paths.iter().enumerate() {
            progress::checkpoint()?;
            progress::report(format_args!("Adding texture {} of {}", i + 1, paths.len()));
            let asset = if path
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("ytd"))
            {
                path.clone()
            } else {
                if generated.is_none() {
                    generated = Some(tempfile::tempdir()?);
                }
                let output = generated
                    .as_ref()
                    .unwrap()
                    .path()
                    .join(format!("variation_{:03}.ytd", start + i));
                if let Some(name) = diffuse {
                    texture::write_clothing_ytd(path, name, &output)
                } else if let Some(approval) = approval {
                    texture::TextureEditor::import_reviewed(
                        base.as_deref().context("Missing texture template")?,
                        entry,
                        path,
                        &output,
                        approval.expected(path)?,
                    )
                } else {
                    texture::TextureEditor::import_variation(
                        base.as_deref()
                            .context("Choose a YTD template for image files.")?,
                        entry,
                        path,
                        &output,
                    )
                }
                .with_context(|| format!("Converting {}", path.display()))?;
                output
            };
            let index = item
                .attach_variation(&asset, fill, addon)
                .with_context(|| {
                    format!(
                        "Adding texture {} of {} ({})",
                        i + 1,
                        paths.len(),
                        path.display()
                    )
                })?;
            if i == 0 {
                first = index;
            }
            if index < start {
                filled += 1;
            }
        }
        progress::checkpoint()?;
        let from_image = !paths[0]
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("ytd"));
        Ok(Variations {
            row,
            texture,
            selected_entry,
            item,
            generated,
            first,
            entry: from_image.then_some(entry),
            filled,
            count: paths.len(),
        })
    }
}

impl Variations {
    pub(super) fn commit(self, studio: &mut Studio) -> Result<()> {
        let Self {
            row,
            texture,
            selected_entry,
            item,
            generated,
            first,
            entry,
            filled,
            count,
        } = self;
        anyhow::ensure!(row < studio.p.items.len(), "Original garment unavailable");
        progress::begin_commit()?;
        studio.edit();
        studio.generated_variations.extend(generated);
        studio.p.items[row] = item;
        if (studio.index, studio.texture, studio.tools.entry) == (row, texture, selected_entry) {
            studio.texture = first;
            if let Some(entry) = entry {
                studio.tools.sync_asset(&studio.p.items[row], first);
                studio.tools.entry = entry;
            }
            studio.load();
        }
        studio.message = if studio.p.items[row].textures.len() > 26 {
            "Added variations. Use Batch → Split above 26 textures before export.".into()
        } else if filled > 0 {
            format!(
                "Filled {filled} reserved slots. Appended {}.",
                count - filled
            )
        } else {
            format!(
                "Added {count} variations to garment #{}. Ctrl+Z to undo.",
                row + 1
            )
        };
        Ok(())
    }
}

pub(super) enum Prepared {
    Sizes(Box<SizeReview>),
    Variations(Box<Variations>),
    DroppedPaths(Vec<PathBuf>),
    Saved(PathBuf),
    Existing(PathBuf),
    DroppedFolder(PathBuf),
    Picker(Box<durty_picker::Picker>),
    Managed(Managed),
    Merged(Managed, usize, bool, bool, Vec<String>),
    Linked(project::LinkedImport),
    Resource(PathBuf),
    Project(StagedProject),
    Direct(Vec<pack::Item>, Vec<String>, usize, import_review::Artwork),
    Review(Box<import_review::Review>, bool),
}

/// Include files outside the manifest, such as the Enhanced edition. Compare
/// file metadata without reading gigabytes of texture payloads a second time.
#[derive(PartialEq)]
struct StageInventory {
    manifest: String,
    files: std::collections::HashMap<PathBuf, (u64, std::time::SystemTime)>,
}

impl StageInventory {
    fn capture(folder: &Path, manifest: &Path) -> Result<Self> {
        let mut files = std::collections::HashMap::new();
        for entry in walkdir::WalkDir::new(folder).follow_root_links(false) {
            progress::checkpoint()?;
            let entry = entry?;
            let meta = entry.metadata()?;
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                anyhow::ensure!(meta.file_attributes() & 0x400 == 0, "Linked import entry");
            }
            if meta.is_dir() {
                continue;
            }
            anyhow::ensure!(meta.is_file(), "Unexpected import entry");
            files.insert(entry.into_path(), (meta.len(), meta.modified()?));
        }
        anyhow::ensure!(files.contains_key(manifest), "Missing staged project");
        Ok(Self {
            manifest: outfit::digest(manifest)?,
            files,
        })
    }

    fn verify(&self, folder: &Path, manifest: &Path) -> Result<()> {
        progress::report(format_args!("Verifying imported project…"));
        anyhow::ensure!(
            *self == Self::capture(folder, manifest)?,
            "The staged project changed. Please retry the import."
        );
        // Validate the actual saved references before the final directory rename.
        project::open(manifest).context("Cannot open staged project")?;
        Ok(())
    }
}

/// Keep every generated file private until the original editor accepts the job.
/// The real folder name is significant for managed project and asset paths.
pub(super) struct StagedProject {
    _scratch: project::ImportStage,
    folder: PathBuf,
    destination: PathBuf,
    manifest: PathBuf,
    inventory: StageInventory,
    warnings: Vec<String>,
    archive: bool,
}

impl StagedProject {
    fn prepare(source: &Path, dest: &Path, archive: bool, female: bool) -> Result<Self> {
        progress::checkpoint()?;
        let destination = std::path::absolute(dest)?;
        anyhow::ensure!(
            destination
                .symlink_metadata()
                .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound),
            "Choose a new project directory"
        );
        if !archive {
            project::ensure_import_destination(source, &destination)?;
        }
        let name = destination.file_name().context("Missing project name")?;
        let scratch = project::ImportStage::new(&destination)?;
        let folder = scratch.path().join(name);
        let (path, warnings) = progress::private_stage(&destination, || {
            if archive {
                progress::report(format_args!("Importing ZIP…"));
                package::import_archive_as(source, &folder, if female { "female" } else { "male" })
            } else {
                progress::report(format_args!("Importing FiveM resource…"));
                project::from_resource(source, &folder)
            }
        })?;
        let manifest = destination.join(path.strip_prefix(&folder)?);
        let inventory = StageInventory::capture(&folder, &path)?;
        Ok(Self {
            _scratch: scratch,
            folder,
            destination,
            manifest,
            inventory,
            warnings,
            archive,
        })
    }

    fn publish(self, studio: &mut Studio) -> Result<()> {
        let staged = self
            .folder
            .join(self.manifest.strip_prefix(&self.destination)?);
        self.inventory.verify(&self.folder, &staged)?;
        progress::begin_commit()?;
        project::publish_directory(&self.folder, &self.destination)?;
        self._scratch.reclaim(&self.destination);
        studio.open_imported_copy(
            self.manifest,
            self.warnings,
            &self.destination,
            self.archive,
        )
    }
}

fn is_zip(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("zip"))
}

// Matching needs the model path and assignment, not a deep copy of every YTD,
// material, tag, label and export override on every existing garment.
fn assignment(item: &pack::Item) -> pack::Item {
    pack::Item {
        model: item.model.clone(),
        gender: item.gender.clone(),
        slot: item.slot.clone(),
        suffix: item.suffix.clone(),
        ..Default::default()
    }
}

pub(super) struct Managed {
    stage: project::ImportStage,
    dest: PathBuf,
    manifest: PathBuf,
    inventory: StageInventory,
}

impl Managed {
    fn stage(
        imported: project::Project,
        dest: &Path,
        report: Option<&mut dct::Report>,
        assets: Option<&project::MergeAssets>,
    ) -> Result<Self> {
        let dest = std::path::absolute(dest)?;
        let (_, name) = project::validate_import_folder(&dest)?;
        let manifest = dest.join(format!("{name}.vcloth"));
        let stage = project::ImportStage::new(&dest)?;
        project::stage_import(stage.path(), name, imported, report)?;
        if let Some(assets) = assets {
            assets.copy_into(stage.path())?;
        }
        let staged = stage.path().join(format!("{name}.vcloth"));
        let inventory = StageInventory::capture(stage.path(), &staged)?;
        progress::checkpoint()?;
        Ok(Self {
            stage,
            dest,
            manifest,
            inventory,
        })
    }

    pub(super) fn merge(
        merged: project::Project,
        dest: &Path,
        assets: project::MergeAssets,
        count: usize,
        warnings: Vec<String>,
    ) -> Result<Prepared> {
        let copy = Self::stage(merged, dest, None, Some(&assets))?;
        progress::checkpoint()?;
        Ok(Prepared::Merged(
            copy,
            count,
            assets.complete(),
            assets.available(),
            warnings,
        ))
    }

    fn publish(self, studio: &mut Studio) -> Result<()> {
        let staged = self
            .stage
            .path()
            .join(self.manifest.strip_prefix(&self.dest)?);
        self.inventory.verify(self.stage.path(), &staged)?;
        progress::begin_commit()?;
        self.stage.publish(&self.dest)?;
        studio.durty_picker = None;
        studio.set_project(self.manifest, false)
    }

    pub(super) fn prepare(
        imported: project::Project,
        dest: &Path,
        mut report: Option<dct::Report>,
        accept: impl FnOnce(usize) -> bool,
    ) -> Result<Option<Prepared>> {
        let copy = Self::stage(imported, dest, report.as_mut(), None)?;
        if let Some(report) = report
            && report.changed_assets > 0
            && !accept(report.changed_assets)
        {
            return Ok(None);
        }
        Ok(Some(Prepared::Managed(copy)))
    }
}

impl Studio {
    pub(super) fn choose_cloth_import(action: Action) -> Result<Option<Prepared>> {
        let dialog = rfd::FileDialog::new();
        let chosen = match action {
            Action::FromDurtyFolder => dialog
                .set_title("Choose a Durty project folder")
                .pick_folder(),
            Action::FromGrzyFolder => dialog
                .set_title("Choose a grzy project folder")
                .pick_folder(),
            Action::PickDurty => dialog
                .set_title("Select Durty or grzy garments")
                .add_filter(
                    "Durty or grzy project",
                    &["dctproj", "dctpackage", "dctexport", "zip", "json"],
                )
                .pick_file(),
            _ => dialog
                .set_title("Choose a grzy or Durty project")
                .add_filter(
                    "Clothing project",
                    &["json", "dctproj", "dctexport", "dctpackage", "zip"],
                )
                .pick_file(),
        };
        let Some(path) = chosen else { return Ok(None) };
        progress::checkpoint()?;
        progress::report(format_args!("Reading clothing project…"));
        match action {
            Action::FromDurtyFolder => Ok(Some(Prepared::Picker(Box::new(
                durty_picker::Picker::folder(path)?,
            )))),
            Action::PickDurty => Ok(Some(Prepared::Picker(Box::new(
                durty_picker::Picker::open(path)?,
            )))),
            _ => {
                if matches!(action, Action::FromGrzyFolder) {
                    anyhow::ensure!(
                        grzy::folder_save(&path)?.is_some(),
                        "Choose a folder containing autosave.json or autosave.external.json"
                    );
                }
                Self::prepare_cloth_import(&path, None)
            }
        }
    }

    pub(super) fn route_drop_to_scan(&self) -> bool {
        self.recovery_index.is_none() && !self.dropped.is_empty()
    }

    fn prepare_project(&self, source: &Path, archive: bool) -> Result<Option<Prepared>> {
        progress::checkpoint()?;
        let dest = if archive {
            Self::archive_destination()
        } else {
            Self::resource_destination(source)?
        };
        dest.map(|dest| {
            StagedProject::prepare(source, &dest, archive, self.p.female).map(Prepared::Project)
        })
        .transpose()
    }

    fn prepare_selection(&self, prepared: Prepared) -> Result<Option<Prepared>> {
        match prepared {
            Prepared::Resource(root) => self.prepare_project(&root, false),
            Prepared::DroppedFolder(path)
                if matches!(
                    project::folder_projects(&path)?,
                    project::FolderProjects::None
                ) =>
            {
                if dct::folder_save(&path)?.is_some() {
                    Ok(Some(Prepared::Picker(Box::new(
                        durty_picker::Picker::folder(path)?,
                    ))))
                } else {
                    Self::prepare_cloth_import(&path, None)
                }
            }
            ready => Ok(Some(ready)),
        }
    }

    fn scan_dropped(&mut self, paths: &[PathBuf]) -> Result<Prepared> {
        progress::checkpoint()?;
        // Preserve open_paths priority: project saves before paired resources,
        // then ordinary loose clothing. Only the last case needs a full scan.
        if let [path] = paths
            && path.is_dir()
            && (!matches!(
                project::folder_projects(path)?,
                project::FolderProjects::None
            ) || dct::folder_save(path)?.is_some()
                || grzy::folder_save(path)?.is_some())
        {
            return Ok(Prepared::DroppedFolder(path.clone()));
        }
        self.scan_selected(paths, false)
    }

    fn scan_selected(&mut self, paths: &[PathBuf], review: bool) -> Result<Prepared> {
        progress::checkpoint()?;
        if let [dir] = paths
            && dir.is_dir()
            && project::paired_roots(dir)?.is_some()
        {
            return Ok(Prepared::Resource(dir.clone()));
        }
        if review || self.p.review_duplicates {
            self.review_import(paths, true)?;
            let selection = self
                .review
                .take()
                .ok_or_else(|| anyhow::anyhow!("No import review available"))?;
            let show = review || selection.has_matches();
            Ok(Prepared::Review(Box::new(selection), show))
        } else {
            let (items, warnings, skipped, artwork) = Self::scan_import(&self.p, paths)?;
            Ok(Prepared::Direct(items, warnings, skipped, artwork))
        }
    }

    pub(super) fn accept_import(&mut self, prepared: Prepared) -> Result<()> {
        progress::checkpoint()?;
        match prepared {
            Prepared::Sizes(_) => anyhow::bail!("Review texture sizes first."),
            Prepared::Variations(batch) => return batch.commit(self),
            Prepared::DroppedPaths(paths) => return self.open_paths(paths),
            Prepared::Saved(path) => return self.set_project(path, false),
            Prepared::Existing(path) => {
                let index = self
                    .documents()
                    .position(|t| t.path.as_ref() == Some(&path));
                if let Some(index) = index {
                    self.switch_tab(index);
                }
            }
            Prepared::Picker(picker) => self.durty_picker = Some(*picker),
            Prepared::Merged(copy, count, dual, enhanced, warnings) => {
                copy.publish(self)?;
                self.tools.dual = dual;
                self.message = format!(
                    "Added {count} garments to a new project. Both originals are unchanged."
                );
                if enhanced {
                    self.message.push_str(" Enhanced assets copied.");
                }
                if !warnings.is_empty() {
                    self.report_import_warnings(warnings);
                }
            }
            Prepared::Managed(copy) => {
                copy.publish(self)?;
                self.message = format!(
                    "Imported {} into a separate project.",
                    self.imported_contents()
                );
            }
            Prepared::Linked(linked) => {
                let path = linked.publish()?;
                self.durty_picker = None;
                self.set_project(path, false)?;
                self.message = "Imported grzy project with linked assets.".into();
            }
            Prepared::DroppedFolder(path) => return self.open_paths(vec![path]),
            Prepared::Resource(root) => return self.resource_setup(root),
            Prepared::Project(project) => return project.publish(self),
            Prepared::Review(mut selection, show) => {
                // The worker only holds the scanned inputs. The owning document
                // has just passed the import job's revision and path checks.
                selection.revision = self.draft_revision;
                self.review = Some(*selection);
                if !show {
                    return self.commit_review(false);
                }
                self.message = "Review the selection before importing.".into();
            }
            Prepared::Direct(items, warnings, skipped, artwork) => {
                progress::begin_commit()?;
                self.finish_import(items, warnings, skipped, Default::default(), artwork);
            }
        }
        Ok(())
    }

    pub(super) fn cancel_import_scan(&mut self, cx: &mut Context<Self>) {
        if let Some(job) = self.import_job.upgrade() {
            job.token.cancel();
            cx.notify();
        }
    }

    pub(super) fn import_progress(&self, job: &Job, cx: &Context<Self>) -> Div {
        let label = job
            .status
            .lock()
            .unwrap_or_else(|err| err.into_inner())
            .clone();
        row()
            .absolute()
            .bottom(px(54.))
            .left_2()
            .bg(rgb(PANEL))
            .p_1()
            .child(div().px_2().text_xs().child(label))
            .child(
                ui::styled_button(
                    "cancel-scan",
                    job.token.status().unwrap_or("Cancel import"),
                    ui::BtnStyle::Chip(false),
                )
                .on_click(cx.listener(|s, _, _, cx| s.cancel_import_scan(cx))),
            )
    }

    // The original editor stays live while a newly published copy opens and
    // renders. If the user has moved on, append the tab without taking focus.
    fn attach_import_tab(&mut self, mut next: Studio, job: &Arc<Job>, cx: &mut Context<Self>) {
        let Some(path) = next.path.as_ref() else {
            return;
        };
        let activate = job.can_commit(self);
        self.recents.retain(|p| p != path);
        self.recents.insert(0, path.clone());
        self.recents.truncate(5);
        self.recent = Some(path.clone());
        next.recents.clear();
        next.recent = None;
        self.tabs.push(next);
        self.tab_layout_changed = true;
        if activate {
            self.switch_tab(self.tabs.len());
            if !self.p.items.is_empty() {
                self.start_check(cx, false);
            }
        } else {
            self.record_tabs();
        }
    }

    fn import_tab_paths(&self) -> Vec<PathBuf> {
        self.documents()
            .filter_map(|tab| tab.path.clone())
            .collect()
    }

    fn open_import_tab(
        &mut self,
        prepared: Prepared,
        job: Arc<Job>,
        mut picker: Option<Arc<durty_picker::Picker>>,
        cx: &mut Context<Self>,
    ) {
        // Accept this exact revision before yielding. From here cancellation
        // must not claim an already published project has been discarded.
        let saved = matches!(prepared, Prepared::Saved(_));
        if !saved
            && progress::with_cancellation(Some(job.token.clone()), progress::begin_commit).is_err()
        {
            job.restore_selection(self, &mut picker, cx);
            self.import_job = Default::default();
            self.message = "Import cancelled.".into();
            cx.background_spawn(async move { drop(prepared) }).detach();
            return;
        }
        let focus = self.focus.clone();
        let render_size = self.panel_render_size;
        let mut checked = self.import_tab_paths();
        let initial_paths = checked.clone();
        let status = job.status.clone();
        let token = job.token.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    std::thread::Builder::new()
                        .name("open-import".into())
                        .stack_size(16 * 1024 * 1024)
                        .spawn(move || -> Result<_> {
                            progress::attach(status);
                            token.attach();
                            progress::report(format_args!("Opening project…"));
                            // A moved project may still have unsaved edits in an open tab.
                            // Resolve filesystem aliases on this worker, never in the UI loop.
                            let path = match &prepared {
                                Prepared::Managed(copy) | Prepared::Merged(copy, ..) => {
                                    &copy.manifest
                                }
                                Prepared::Project(copy) => &copy.manifest,
                                Prepared::Linked(copy) => copy.destination(),
                                Prepared::Saved(path) => path,
                                _ => anyhow::bail!("Expected an imported project"),
                            };
                            anyhow::ensure!(
                                !project::open_paths::occupied(
                                    path,
                                    initial_paths.iter().map(PathBuf::as_path)
                                ),
                                "This project is already open. Choose a different destination."
                            );
                            let mut tab = Self::blank(focus);
                            tab.panel_render_size = render_size;
                            tab.accept_import(prepared)?;
                            Ok(Box::new(tab))
                        })?
                        .join()
                        .unwrap_or_else(|_| {
                            Err(anyhow::anyhow!("Could not open the imported project."))
                        })
                })
                .await;
            let mut pending = Some(result);
            let mut occupied = false;
            loop {
                let mut recheck = None;
                let ready = this.update(cx, |s, cx| {
                    // A native operation temporarily owns all tabs. Its
                    // placeholder must never receive an imported document.
                    if s.busy {
                        return false;
                    }
                    if let Some(Ok(tab)) = &pending
                        && !s
                            .documents()
                            .filter_map(|t| t.path.as_ref())
                            .eq(checked.iter())
                    {
                        checked = s.import_tab_paths();
                        recheck = tab.path.clone();
                        return false;
                    }
                    let owner = Arc::downgrade(&job);
                    let active = s.import_job.ptr_eq(&owner);
                    match pending.take().unwrap() {
                        Ok(tab) => {
                            if !occupied
                                && (active || s.tabs.iter().any(|t| t.import_job.ptr_eq(&owner)))
                            {
                                s.attach_import_tab(*tab, &job, cx);
                            } else {
                                cx.background_spawn(async move { drop(tab) }).detach();
                            }
                            let finished = picker.take();
                            cx.background_spawn(async move { drop(finished) }).detach();
                        }
                        Err(err) => {
                            job.restore_selection(s, &mut picker, cx);
                            let message = if job.token.is_cancelled() {
                                "Opening cancelled.".to_string()
                            } else if saved {
                                format!("Could not open project. {err:#}")
                            } else {
                                format!("Import failed. {err:#}")
                            };
                            if active {
                                s.message = message;
                            } else if let Some(tab) =
                                s.tabs.iter_mut().find(|t| t.import_job.ptr_eq(&owner))
                            {
                                tab.message = message;
                            }
                        }
                    }
                    if s.import_job.ptr_eq(&owner) {
                        s.import_job = Default::default();
                    } else if let Some(tab) =
                        s.tabs.iter_mut().find(|t| t.import_job.ptr_eq(&owner))
                    {
                        tab.import_job = Default::default();
                    }
                    cx.notify();
                    true
                });
                if !matches!(ready, Ok(false)) {
                    break;
                }
                if let Some(path) = recheck {
                    let paths = checked.clone();
                    occupied = cx
                        .background_spawn(async move {
                            project::open_paths::occupied(&path, paths.iter().map(PathBuf::as_path))
                        })
                        .await;
                    continue;
                }
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(50))
                    .await;
            }
        })
        .detach();
    }

    fn prepare_saved(path: PathBuf, open: &[PathBuf]) -> Result<Prepared> {
        progress::checkpoint()?;
        let path = std::path::absolute(path)?;
        if let Some(existing) =
            project::open_paths::matching(&path, open.iter().map(PathBuf::as_path))
        {
            return Ok(Prepared::Existing(existing.to_owned()));
        }
        Ok(Prepared::Saved(path))
    }

    pub(super) fn start_import_scan(&mut self, action: Action, cx: &mut Context<Self>) {
        self.scan_import_job(action, None, cx);
    }

    fn scan_import_job(
        &mut self,
        action: Action,
        reviewed: Option<Box<SizeReview>>,
        cx: &mut Context<Self>,
    ) {
        let Some(path) = self.path.as_ref() else {
            return;
        };
        let dropped =
            matches!(action, Action::DropFiles).then(|| std::mem::take(&mut self.dropped));
        if self.import_job.upgrade().is_some() {
            self.message = "An import is already scanning this project.".into();
            cx.notify();
            return;
        }
        let attaching = matches!(action, Action::ChangeAsset(pack::Asset::AddTexture))
            || (self.index < self.p.items.len() && dropped.as_deref().is_some_and(texture_paths));
        let target = (attaching && reviewed.is_none()).then(|| VariationTarget::capture(self));
        let opening = matches!(action, Action::Open | Action::Resume | Action::Recent(_));
        let recent = match action {
            Action::Resume => self.recent.clone(),
            Action::Recent(i) => self.recents.get(i).cloned(),
            _ => None,
        };
        let open = self.import_tab_paths();
        let job = Arc::new(Job {
            token: Default::default(),
            status: Arc::new(std::sync::Mutex::new(
                if opening {
                    "Opening project…"
                } else {
                    "Preparing import…"
                }
                .to_string(),
            )),
            document: self.autosave.info(path, self.draft_revision),
            stamp: self.stamp.clone(),
            count: self.p.items.len(),
        });
        self.import_job = Arc::downgrade(&job);
        let mut worker = Self::blank(self.focus.clone());
        let merge = matches!(action, Action::DurtyMerge | Action::MergeProject);
        let selected = matches!(action, Action::DurtyImport | Action::DurtyMerge);
        let mut picker = if selected {
            let Some(picker) = self.durty_picker.take() else {
                return;
            };
            Some(Arc::new(picker))
        } else {
            None
        };
        if merge {
            worker.path = self.path.clone();
            let items = std::mem::take(&mut self.p.items);
            worker.p = self.p.clone();
            self.p.items = items;
        } else {
            worker.p.addon = self.p.addon;
            worker.p.female = self.p.female;
            worker.p.review_duplicates = self.p.review_duplicates;
            if !opening && !attaching {
                worker.p.tattoos.clone_from(&self.p.tattoos);
                worker.p.makeup.clone_from(&self.p.makeup);
            }
        }
        let observer = self.import_job.clone();
        cx.spawn(async move |this, cx| {
            let mut previous = String::new();
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(200))
                    .await;
                let Some(job) = observer.upgrade() else { break };
                let label = job
                    .status
                    .lock()
                    .unwrap_or_else(|err| err.into_inner())
                    .clone();
                if label != previous {
                    if this.update(cx, |_, cx| cx.notify()).is_err() {
                        break;
                    }
                    previous = label;
                }
            }
        })
        .detach();
        cx.spawn(async move |this, cx| {
            let cloth = matches!(
                action,
                Action::FromGrzyFolder
                    | Action::FromDurtyFolder
                    | Action::FromClothProject
                    | Action::PickDurty
            );
            while !opening
                && !attaching
                && !cloth
                && (!selected || merge)
                && !matches!(action, Action::FromFiveM)
                && worker.p.items.len() < job.count
            {
                let start = worker.p.items.len();
                if start == 0 {
                    // The job freezes the row count. Avoid reallocating the growing
                    // snapshot (and temporarily keeping both buffers) on the UI thread.
                    worker.p.items.reserve_exact(job.count);
                }
                // A merge copies every texture path and override, so yield more often.
                let end = (start + if merge { 256 } else { 2048 }).min(job.count);
                let copied = this.update(cx, |s, cx| {
                    if !job.current(s) || job.token.is_cancelled() {
                        job.restore_selection(s, &mut picker, cx);
                        if s.import_job.ptr_eq(&Arc::downgrade(&job)) {
                            s.import_job = Default::default();
                            s.message = "Import cancelled. Project unchanged by import.".into();
                            cx.notify();
                        }
                        return false;
                    }
                    if merge {
                        worker.p.items.extend_from_slice(&s.p.items[start..end]);
                    } else {
                        worker
                            .p
                            .items
                            .extend(s.p.items[start..end].iter().map(assignment));
                    }
                    true
                });
                if !matches!(copied, Ok(true)) {
                    cx.background_spawn(async move { drop(worker) }).detach();
                    return;
                }
                if end < job.count {
                    cx.background_executor()
                        .timer(std::time::Duration::from_millis(1))
                        .await;
                }
            }
            let request = picker.clone();
            let token = job.token.clone();
            let status = job.status.clone();
            let result = cx
                .background_spawn(async move {
                    std::thread::Builder::new()
                        .name("clothing-import".into())
                        .stack_size(16 * 1024 * 1024)
                        .spawn(move || -> Result<_> {
                            progress::attach(status);
                            token.attach();
                            progress::checkpoint()?;
                            if let Some(review) = reviewed {
                                return review
                                    .convert()
                                    .map(|v| Some(Prepared::Variations(Box::new(v))));
                            }
                            if let Some(target) = target {
                                let target = target?;
                                let paths = if let Some(paths) = dropped {
                                    // A folder may also have a texture extension.
                                    if !paths.iter().all(|path| path.is_file()) {
                                        return Ok(Some(Prepared::DroppedPaths(paths)));
                                    }
                                    paths
                                } else {
                                    let Some(paths) = choose_textures() else {
                                        return Ok(None);
                                    };
                                    paths
                                };
                                return target.stage(paths, true);
                            }
                            if opening {
                                #[cfg(windows)]
                                let _warmup = if matches!(action, Action::Open)
                                    && worker.renderer.gpu_ready(std::time::Instant::now())
                                {
                                    preview::worker::warm_for_picker()
                                } else {
                                    None
                                };
                                let path = if matches!(action, Action::Open) {
                                    let Some(path) = Self::choose_open_file() else {
                                        return Ok(None);
                                    };
                                    path
                                } else {
                                    recent.context("Recent project unavailable")?
                                };
                                if is_zip(&path) {
                                    return worker.prepare_project(&path, true);
                                }
                                if dct::archived(&path)
                                    || path.extension().is_some_and(|e| {
                                        e.eq_ignore_ascii_case("dctproj")
                                            || e.eq_ignore_ascii_case("json")
                                    })
                                {
                                    return Self::prepare_cloth_import(&path, None);
                                }
                                return Self::prepare_saved(path, &open).map(Some);
                            }
                            if let Some(request) = request {
                                return request.prepare_selected(&worker, merge);
                            }
                            if merge {
                                return worker.choose_merge();
                            }
                            if cloth {
                                return Self::choose_cloth_import(action);
                            }
                            if matches!(action, Action::ImportArchive) {
                                let Some(paths) = Self::choose_archive() else {
                                    return Ok(None);
                                };
                                if let [path] = paths.as_slice()
                                    && is_zip(path)
                                {
                                    return worker.prepare_project(path, true);
                                }
                                return worker.scan_selected(&paths, false).map(Some);
                            }
                            if matches!(action, Action::FromFiveM) {
                                let Some(source) = Self::choose_resource() else {
                                    return Ok(None);
                                };
                                return worker.prepare_project(&source, false);
                            }
                            if let Some(paths) = dropped {
                                progress::report(format_args!("Scanning dropped clothing…"));
                                if let [path] = paths.as_slice()
                                    && path
                                        .extension()
                                        .is_some_and(|e| e.eq_ignore_ascii_case("vcloth"))
                                    && !path.is_dir()
                                {
                                    return Self::prepare_saved(path.clone(), &open).map(Some);
                                }
                                if let [path] = paths.as_slice()
                                    && is_zip(path)
                                    && !path.is_dir()
                                {
                                    return worker.prepare_project(path, true);
                                }
                                if let [path] = paths.as_slice()
                                    && !path.is_dir()
                                    && (dct::archived(path)
                                        || path.extension().is_some_and(|ext| {
                                            ext.eq_ignore_ascii_case("json")
                                                || ext.eq_ignore_ascii_case("dctproj")
                                        }))
                                {
                                    return Self::prepare_cloth_import(path, None);
                                }
                                let prepared = worker.scan_dropped(&paths)?;
                                return worker.prepare_selection(prepared);
                            }
                            progress::report(format_args!("Choose clothing to import"));
                            let review = matches!(action, Action::ReviewImport);
                            let picker = rfd::FileDialog::new();
                            let paths = if matches!(action, Action::Tool(tools::Tool::Files)) {
                                picker
                                    .add_filter("Clothing", &["ydd", "ytd", "yld", "zip", "rpf"])
                                    .pick_files()
                            } else {
                                picker
                                    .set_title(if review {
                                        "Review a clothing folder"
                                    } else {
                                        "Import a clothing folder"
                                    })
                                    .pick_folder()
                                    .map(|dir| vec![dir])
                            };
                            progress::report(format_args!("Scanning clothing…"));
                            let Some(paths) = paths else { return Ok(None) };
                            let prepared = worker.scan_selected(&paths, review)?;
                            worker.prepare_selection(prepared)
                        })?
                        .join()
                        .unwrap_or_else(|_| {
                            Err(anyhow::anyhow!("Import scan stopped unexpectedly."))
                        })
                })
                .await;
            let _ = this.update(cx, |s, cx| {
                if job.can_publish(s)
                    && s.import_job.ptr_eq(&Arc::downgrade(&job))
                    && matches!(
                        &result,
                        Ok(Some(
                            Prepared::Project(_)
                                | Prepared::Saved(_)
                                | Prepared::Managed(_)
                                | Prepared::Linked(_)
                                | Prepared::Merged(..)
                        ))
                    )
                {
                    if let Ok(Some(prepared)) = result {
                        s.open_import_tab(prepared, job, picker, cx);
                        cx.notify();
                    }
                    return;
                }
                // Failures and picker cancellations only update the status line.
                let allowed =
                    job.can_commit(s) || (!matches!(result, Ok(Some(_))) && job.can_publish(s));
                job.restore_selection(s, &mut picker, cx);
                if !s.import_job.ptr_eq(&Arc::downgrade(&job)) {
                    cx.background_spawn(async move { drop(result) }).detach();
                    return;
                }
                s.import_job = Default::default();
                if !allowed {
                    s.message = if job.token.is_cancelled() {
                        "Import cancelled."
                    } else if !Job::overlay_clear(s) {
                        "Import stopped. Close the active menu or dialog and try again."
                    } else {
                        "Project or editor changed. Start the import again."
                    }
                    .into();
                    cx.background_spawn(async move { drop(result) }).detach();
                } else {
                    match result {
                        Ok(Some(Prepared::Sizes(review))) => {
                            s.texture_sizes = Some((job, review));
                        }
                        Ok(Some(existing @ Prepared::Existing(_))) => {
                            if let Err(err) = s.accept_import(existing) {
                                s.message = err.to_string();
                            }
                        }
                        Ok(None) if opening => s.message = "Opening cancelled.".into(),
                        Err(err) if opening => {
                            s.message = format!("Could not open project. {err:#}")
                        }
                        Ok(Some(prepared)) => {
                            s.scanned_import = Some(Box::new(prepared));
                            s.spawn_native(Action::Import, cx);
                        }
                        Ok(None) => s.message = "Import cancelled.".into(),
                        Err(e) => s.message = format!("Import failed. {e:#}"),
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

#[cfg(test)]
mod variation_tests {
    use super::{VariationTarget, pack, progress};
    use anyhow::Result;
    use std::path::Path;

    fn request() -> VariationTarget {
        VariationTarget {
            row: 8,
            texture: 0,
            selected_entry: 0,
            item: pack::Item::default(),
            addon: true,
            fill: false,
        }
    }

    #[test]
    fn staged_variations_are_private_until_committed() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let png = dir.path().join("new.png");
        image::RgbaImage::from_pixel(16, 16, image::Rgba([100, 100, 100, 255])).save(&png)?;
        let paths = [png.clone(), png.clone()];
        let batch = request().convert(&paths, None, Some("diffuse"))?;
        assert_eq!(batch.row, 8);
        assert_eq!(batch.item.textures.len(), 2);
        let staged = batch.generated.as_ref().unwrap().path().to_owned();
        assert!(
            batch
                .item
                .textures
                .iter()
                .all(|file| Path::new(file).is_file())
        );
        drop(batch);
        assert!(!staged.exists());
        assert!(png.is_file());
        let bad = dir.path().join("broken.png");
        std::fs::write(&bad, b"invalid")?;
        assert!(
            request()
                .convert(&[png, bad], None, Some("diffuse"))
                .is_err()
        );
        Ok(())
    }

    #[test]
    fn malformed_dictionary_identifies_failed_texture_in_batch() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let good = dir.path().join("first.ytd");
        let bad = dir.path().join("broken.ytd");
        let png = dir.path().join("first.png");
        image::RgbaImage::from_pixel(16, 16, image::Rgba([100, 100, 100, 255])).save(&png)?;
        crate::texture::write_clothing_ytd(&png, "diffuse", &good)?;
        std::fs::write(&bad, b"broken")?;
        let err = request().convert(&[good, bad], None, None).err().unwrap();
        assert!(err.to_string().contains("2 of 2"));
        assert!(err.to_string().contains("broken.ytd"));
        Ok(())
    }

    #[test]
    fn cancellation_stops_texture_work_before_template_selection() {
        std::thread::spawn(|| {
            let token = progress::Cancellation::default();
            token.cancel();
            token.attach();
            let result = request().prepare(&["missing.png".into()]);
            assert!(result.is_err_and(|e| e.to_string().contains("Cancelled")));
        })
        .join()
        .unwrap();
    }
}

#[cfg(all(test, feature = "ui-tests"))]
mod tests {
    use super::{
        Action, Arc, Job, Prepared, StagedProject, Studio, VariationTarget, pack, texture_paths,
    };
    use std::fs;

    #[gpui::test]
    fn managed_clothing_waits_for_acceptance_and_preserves_open_edits(
        cx: &mut gpui::TestAppContext,
    ) {
        cx.update(|cx| {
            let tmp = tempfile::tempdir().unwrap();
            let model = tmp.path().join("shirt.ydd");
            fs::write(&model, b"shirt").unwrap();
            let mut project = crate::project::Project::default();
            project.items.push(pack::Item {
                model: model.display().to_string(),
                gender: "male".into(),
                slot: "jbib".into(),
                suffix: "u".into(),
                ..Default::default()
            });
            let prepare = |dest: &std::path::Path| {
                super::Managed::prepare(project.clone(), dest, None, |_| panic!())
                    .unwrap()
                    .unwrap()
            };
            let mut s = Studio::blank(cx.focus_handle());
            let original = tmp.path().join("open.vcloth");
            s.path = Some(original.clone());
            s.dirty = true;
            s.p.details.title = "Work in progress".into();
            let dest = tmp.path().join("copy");
            let Prepared::Managed(cancelled) = prepare(&dest) else {
                panic!()
            };
            let folder = cancelled.stage.path().to_owned();
            assert!(folder.is_dir() && !dest.exists());
            drop(cancelled);
            assert!(!folder.exists() && !dest.exists());
            let race = tmp.path().join("race");
            let staged = prepare(&race);
            fs::create_dir(&race).unwrap();
            fs::write(race.join("mine"), b"safe").unwrap();
            assert!(s.accept_import(staged).is_err());
            assert_eq!(fs::read(race.join("mine")).unwrap(), b"safe");
            assert!(s.dirty && s.path.as_ref() == Some(&original));
            for damage in ["manifest", "missing", "truncated"] {
                let Prepared::Managed(copy) = prepare(&dest) else {
                    panic!()
                };
                let stage = copy.stage.path().to_owned();
                let manifest = stage.join("copy.vcloth");
                let snapshot = crate::project::open(&manifest).unwrap();
                let model = &snapshot.items[0].model;
                match damage {
                    "manifest" => fs::write(manifest, b"{}").unwrap(),
                    "missing" => fs::remove_file(model).unwrap(),
                    _ => fs::write(model, b"").unwrap(),
                }
                assert!(s.accept_import(Prepared::Managed(copy)).is_err());
                assert!(!dest.exists() && !stage.exists());
                assert!(s.dirty && s.path.as_ref() == Some(&original));
            }
            let ready = prepare(&dest);
            fs::remove_file(&model).unwrap();
            s.accept_import(ready).unwrap();
            assert_eq!(s.path.as_ref().unwrap(), &dest.join("copy.vcloth"));
            assert_eq!(fs::read(&s.p.items[0].model).unwrap(), b"shirt");
            s.switch_tab(0);
            assert!(s.dirty && s.path == Some(original));
            assert_eq!(s.p.details.title, "Work in progress");
        });
    }

    #[gpui::test]
    fn staged_resource_only_publishes_on_acceptance_and_keeps_unsaved_tab(
        cx: &mut gpui::TestAppContext,
    ) {
        cx.update(|cx| {
            let tmp = tempfile::tempdir().unwrap();
            let source = tmp.path().join("paired");
            for edition in ["Legacy", "Enhanced"] {
                let resource = source.join(edition).join("demo");
                fs::create_dir_all(resource.join("stream")).unwrap();
                fs::write(
                    resource.join("fxmanifest.lua"),
                    "fx_version 'cerulean'\ngame 'gta5'",
                )
                .unwrap();
                fs::write(resource.join("stream/jbib_000_u.ydd"), edition).unwrap();
            }
            let dest = tmp.path().join("editable");
            let mut s = Studio::blank(cx.focus_handle());
            let original = tmp.path().join("current.vcloth");
            s.path = Some(original.clone());
            s.p.details.title = "Unsaved".into();
            s.dirty = true;
            assert!(
                StagedProject::prepare(&source, &source.join("invalid"), false, false).is_err()
            );
            let token = crate::progress::Cancellation::default();
            let scratch = crate::progress::with_cancellation(Some(token.clone()), || {
                let cancelled = StagedProject::prepare(&source, &dest, false, false).unwrap();
                let scratch = cancelled.folder.clone();
                assert!(scratch.is_dir() && !dest.exists());
                token.cancel();
                assert!(token.is_cancelled());
                assert!(s.accept_import(Prepared::Project(cancelled)).is_err());
                scratch
            });
            assert!(!scratch.exists() && !dest.exists());
            let damaged = StagedProject::prepare(&source, &dest, false, false).unwrap();
            fs::remove_dir_all(damaged.folder.join("Enhanced")).unwrap();
            assert!(s.accept_import(Prepared::Project(damaged)).is_err());
            assert!(!dest.exists() && s.dirty && s.path.as_ref() == Some(&original));
            let project = StagedProject::prepare(&source, &dest, false, false).unwrap();
            fs::rename(&source, tmp.path().join("moved")).unwrap();
            s.accept_import(Prepared::Project(project)).unwrap();
            assert_eq!(s.path.as_ref().unwrap(), &dest.join("editable.vcloth"));
            assert_eq!(fs::read(&s.p.items[0].model).unwrap(), b"Legacy");
            assert!(s.tools.dual && dest.join("Enhanced").is_dir());
            assert_eq!(s.tabs.len(), 1);
            s.switch_tab(0);
            assert!(s.dirty && s.path == Some(original));
            assert_eq!(s.p.details.title, "Unsaved");
        });
    }

    #[gpui::test]
    fn staged_zip_respects_destination_races_and_portable_paths(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            let tmp = tempfile::tempdir().unwrap();
            let model = tmp.path().join("shirt.ydd");
            fs::write(&model, b"shirt").unwrap();
            let zip = tmp.path().join("source.zip");
            let mut project = crate::project::Project::default();
            project.items.push(pack::Item {
                model: model.display().to_string(),
                gender: "male".into(),
                slot: "jbib".into(),
                suffix: "u".into(),
                ..Default::default()
            });
            crate::package::export_resource(&zip, "test_pack", &project, false).unwrap();
            let mut s = Studio::blank(cx.focus_handle());
            let dest = tmp.path().join("existing");
            let staged = StagedProject::prepare(&zip, &dest, true, false).unwrap();
            assert!(!dest.exists());
            fs::create_dir(&dest).unwrap();
            fs::write(dest.join("marker"), b"keep").unwrap();
            assert!(s.accept_import(Prepared::Project(staged)).is_err());
            assert_eq!(fs::read(dest.join("marker")).unwrap(), b"keep");
            assert!(s.path.is_none());
            let dest = tmp.path().join("other");
            let damaged = StagedProject::prepare(&zip, &dest, true, false).unwrap();
            let manifest = damaged
                .folder
                .join(damaged.manifest.strip_prefix(&damaged.destination).unwrap());
            fs::write(manifest, b"malformed").unwrap();
            assert!(s.accept_import(Prepared::Project(damaged)).is_err());
            assert!(!dest.exists() && s.path.is_none());
            let staged = StagedProject::prepare(&zip, &dest, true, false).unwrap();
            fs::remove_file(model).unwrap();
            fs::remove_file(zip).unwrap();
            s.accept_import(Prepared::Project(staged)).unwrap();
            assert!(s.path.as_ref().unwrap().starts_with(dest));
            assert_eq!(fs::read(&s.p.items[0].model).unwrap(), b"shirt");
            assert!(s.message.contains("from ZIP"));
        });
    }

    #[gpui::test]
    fn saved_project_opens_in_background_and_reuses_unsaved_tab(cx: &mut gpui::TestAppContext) {
        let (editor, view) = cx.add_window_view(|_, cx| Studio::blank(cx.focus_handle()));
        let tmp = tempfile::tempdir().unwrap();
        let first = tmp.path().join("first.vcloth");
        let second = tmp.path().join("second.vcloth");
        crate::project::create_new(&second, &Default::default()).unwrap();
        editor.update(view, |s, cx| {
            s.set_project(first.clone(), true).unwrap();
            s.edit();
            s.p.details.title = "Unsaved".into();
            s.recents = vec![second.clone()];
            s.act(Action::Recent(0), cx);
            assert!(!s.busy && s.import_job.strong_count() > 0);
        });
        view.run_until_parked();
        editor.update(view, |s, cx| {
            assert_eq!(s.path.as_ref(), Some(&second), "{}", s.message);
            assert_eq!(s.tabs.len(), 1);
            s.dropped = vec![first.clone()];
            s.act(Action::DropFiles, cx);
            assert!(!s.busy);
        });
        view.run_until_parked();
        editor.update(view, |s, _| {
            assert_eq!(s.path.as_ref(), Some(&first));
            assert!(s.dirty && s.p.details.title == "Unsaved");
            assert_eq!(s.tabs.len(), 1);
        });
    }

    #[gpui::test]
    fn opening_an_import_keeps_the_editor_live_and_respects_later_edits(
        cx: &mut gpui::TestAppContext,
    ) {
        let (editor, view) = cx.add_window_view(|_, cx| Studio::blank(cx.focus_handle()));
        let tmp = tempfile::tempdir().unwrap();
        let original = tmp.path().join("original.vcloth");
        let first = tmp.path().join("background/background.vcloth");
        for name in ["background", "switched", "settings", "foreground"] {
            let dest = tmp.path().join(name);
            let manifest = dest.join(format!("{name}.vcloth"));
            let prepared = super::Managed::prepare(Default::default(), &dest, None, |_| panic!())
                .unwrap()
                .unwrap();
            editor.update(view, |s, cx| {
                if s.path.is_none() {
                    s.set_project(original.clone(), true).unwrap();
                }
                let job = Arc::new(Job {
                    token: Default::default(),
                    stamp: s.stamp.clone(),
                    status: Default::default(),
                    document: s.autosave.info(&original, s.draft_revision),
                    count: 0,
                });
                s.import_job = Arc::downgrade(&job);
                s.open_import_tab(prepared, job, None, cx);
                assert!(!s.busy);
                assert_eq!(s.path.as_ref(), Some(&original));
                if name == "switched" {
                    s.switch_tab(1);
                } else if name == "settings" {
                    s.settings_modal = true;
                } else if name == "background" {
                    s.edit();
                    s.p.details.title = "Edited during activation".into();
                }
            });
            view.run_until_parked();
            editor.update(view, |s, _| {
                assert!(manifest.is_file(), "{}", s.message);
                assert_eq!(
                    s.documents()
                        .filter(|t| t.path.as_ref() == Some(&manifest))
                        .count(),
                    1
                );
                assert_eq!(
                    s.path.as_ref(),
                    Some(match name {
                        "background" | "settings" => &original,
                        "switched" => &first,
                        _ => &manifest,
                    })
                );
                let original_tab = s
                    .documents()
                    .find(|t| t.path.as_ref() == Some(&original))
                    .unwrap();
                assert!(original_tab.dirty);
                assert_eq!(original_tab.p.details.title, "Edited during activation");
                assert_eq!(original_tab.import_job.strong_count(), 0);
                if name == "switched" {
                    s.switch_tab(0);
                } else if name == "settings" {
                    assert!(s.settings_modal);
                    s.settings_modal = false;
                }
            });
        }
    }

    #[gpui::test]
    fn cancelled_picker_returns_only_to_its_own_tab(cx: &mut gpui::TestAppContext) {
        let (editor, view) = cx.add_window_view(|_, cx| Studio::blank(cx.focus_handle()));
        editor.update(view, |s, cx| {
            let tmp = tempfile::tempdir().unwrap();
            fs::write(tmp.path().join("main.dctproj"), b"truncated").unwrap();
            fs::create_dir(tmp.path().join("data")).unwrap();
            fs::write(tmp.path().join("lastautobackup.dctproj"), b"truncated").unwrap();
            let mut picker = Some(Arc::new(
                crate::durty_picker::Picker::folder(tmp.path().to_owned()).unwrap(),
            ));
            let path = tmp.path().join("open.vcloth");
            s.path = Some(path.clone());
            let job = Arc::new(Job {
                token: Default::default(),
                stamp: None,
                status: Default::default(),
                document: s.autosave.info(&path, s.draft_revision),
                count: 0,
            });
            s.import_job = Arc::downgrade(&job);
            let mut other = Studio::blank(cx.focus_handle());
            other.path = Some(tmp.path().join("other.vcloth"));
            s.tabs.push(other);
            s.switch_tab(1);
            assert!(!job.can_commit(s));
            job.token.cancel();
            job.restore_selection(s, &mut picker, cx);
            assert!(s.durty_picker.is_none());
            s.switch_tab(0);
            assert!(s.durty_picker.is_some());
            assert!(!job.can_commit(s));
            let mut picker = s.durty_picker.take().map(Arc::new);
            s.settings_modal = true;
            job.restore_selection(s, &mut picker, cx);
            assert!(s.durty_picker.is_none());
            cx.notify();
        });
        view.run_until_parked();
        editor.update(view, |s, cx| {
            assert!(s.settings_modal && s.durty_picker.is_none());
            s.act(Action::CloseModals, cx);
        });
        view.run_until_parked();
        editor.update(view, |s, _| {
            assert!(!s.settings_modal && s.durty_picker.is_some());
        });
    }

    #[gpui::test]
    fn concurrent_drops_leave_scan_and_pack_review_intact(cx: &mut gpui::TestAppContext) {
        use gpui::AppContext;
        cx.update(|cx| {
            let folder = tempfile::tempdir().unwrap();
            let editor = cx.new(|cx| Studio::blank(cx.focus_handle()));
            editor.update(cx, |s, cx| {
                let project = folder.path().join("open.vcloth");
                s.path = Some(project.clone());
                let active = Arc::new(Job {
                    token: Default::default(),
                    stamp: None,
                    status: Default::default(),
                    document: s.autosave.info(&project, s.draft_revision),
                    count: 0,
                });
                s.import_job = Arc::downgrade(&active);
                for name in ["another folder", "shirt.ydd", "texture.ytd", "other.vcloth"] {
                    s.dropped = vec![folder.path().join(name)];
                    assert!(s.route_drop_to_scan());
                    s.start_import_scan(Action::DropFiles, cx);
                    assert!(s.dropped.is_empty());
                    assert!(s.message.contains("already scanning"));
                    assert!(s.import_job.ptr_eq(&Arc::downgrade(&active)));
                    assert!(active.can_commit(s));
                }
                s.pack_review = Some(crate::pack_optimise::pack_review_fixture(s));
                assert!(!active.can_commit(s));
                s.pack_review = None;
                s.cancel_import_scan(cx);
                assert!(!active.can_commit(s));
                assert!(s.p.items.is_empty() && !s.dirty);
            });
        });
    }

    #[gpui::test]
    fn import_review_never_opens_behind_a_new_dialog(cx: &mut gpui::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let (editor, view) = cx.add_window_view(|window, cx| {
            let s = Studio::blank(cx.focus_handle());
            s.focus.focus(window, cx);
            s
        });
        let models = ["jbib_001_u.ydd", "jbib_002_u.ydd"].map(|name| dir.path().join(name));
        for path in &models {
            fs::write(path, b"matching models").unwrap();
        }
        for action in [Action::Commands, Action::OpenSettings] {
            editor.update(view, |s, cx| {
                if s.path.is_none() {
                    s.set_project(dir.path().join("open.vcloth"), true).unwrap();
                    s.p.review_duplicates = true;
                }
                s.dropped = models.to_vec();
                s.act(Action::DropFiles, cx);
                assert!(s.import_job.strong_count() > 0);
                s.act(action, cx);
            });
            view.run_until_parked();
            editor.update(view, |s, _| {
                assert!(s.message.contains("Import stopped"), "{}", s.message);
                assert!(s.settings_modal || s.palette.is_some());
                assert!(s.review.is_none() && s.p.items.is_empty() && !s.dirty);
            });
            view.simulate_keystrokes("escape");
            editor.update(view, |s, _| {
                assert!(!s.settings_modal && s.palette.is_none())
            });
        }
    }

    #[gpui::test]
    fn scan_survives_navigation_but_rejects_edits_and_reopened_documents(
        cx: &mut gpui::TestAppContext,
    ) {
        cx.update(|cx| {
            let mut studio = Studio::blank(cx.focus_handle());
            studio.p.items = vec![pack::Item::default(); 2];
            studio.path = Some("project.vcloth".into());
            let job = Job {
                token: Default::default(),
                stamp: None,
                status: Default::default(),
                document: studio
                    .autosave
                    .info(studio.path.as_ref().unwrap(), studio.draft_revision),
                count: studio.p.items.len(),
            };
            studio.index = 1;
            studio.texture = 4;
            assert!(job.can_commit(&studio));
            studio.versions = Some(Vec::new());
            assert!(!job.can_commit(&studio));
            studio.versions = None;
            studio.palette = Some(Default::default());
            assert!(!job.can_commit(&studio));
            assert!(job.can_publish(&studio));
            studio.palette = None;
            studio.settings_modal = true;
            assert!(!job.can_commit(&studio));
            assert!(job.can_publish(&studio));
            studio.settings_modal = false;
            studio.file_menu = Some(false);
            assert!(!job.can_commit(&studio));
            studio.file_menu = None;
            studio.build_wizard = true;
            assert!(!job.can_commit(&studio));
            studio.build_wizard = false;
            studio.history_panel = Some(Default::default());
            assert!(!job.can_commit(&studio));
            studio.history_panel = None;
            studio.local_copies = Some(Vec::new());
            assert!(!job.can_commit(&studio));
            studio.local_copies = None;
            studio.context_menu = Some((crate::MenuTarget::Project(0), Default::default()));
            assert!(!job.can_commit(&studio));
            studio.context_menu = None;
            assert!(job.can_commit(&studio));
            studio.stamp = Some(Arc::new(vec![1]));
            assert!(!job.current(&studio));
            studio.stamp = None;
            studio.edit();
            assert!(!job.current(&studio));
            studio.draft_revision = job.document.revision;
            studio.autosave = Default::default();
            assert!(!job.current(&studio));
        });
    }

    #[gpui::test]
    fn attaching_textures_does_not_follow_a_later_selection(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            let dir = tempfile::tempdir().unwrap();
            let png = dir.path().join("blue.png");
            image::RgbaImage::from_pixel(16, 16, image::Rgba([30, 50, 180, 255]))
                .save(&png)
                .unwrap();
            let mut studio = Studio::blank(cx.focus_handle());
            studio.p.items = vec![pack::Item::default(); 2];
            studio.p.addon = true;
            studio.index = 1;
            let target = VariationTarget::capture(&studio).unwrap();
            studio.index = 0;
            studio.tools.entry = 3;
            let batch = target.convert(&[png], None, Some("diffuse")).unwrap();
            assert!(studio.p.items[1].textures.is_empty() && !studio.dirty);
            studio
                .accept_import(Prepared::Variations(Box::new(batch)))
                .unwrap();
            assert!(studio.p.items[0].textures.is_empty());
            assert_eq!(studio.p.items[1].textures.len(), 1);
            assert!(std::path::Path::new(&studio.p.items[1].textures[0]).is_file());
            assert_eq!(
                (studio.index, studio.texture, studio.tools.entry),
                (0, 0, 3)
            );
            assert_eq!(studio.undo.len(), 1);
        });
    }

    #[gpui::test]
    fn model_and_texture_drops_scan_in_background_except_during_recovery(
        cx: &mut gpui::TestAppContext,
    ) {
        cx.update(|cx| {
            let folder = tempfile::tempdir().unwrap();
            let model = folder.path().join("jbib_001_u.ydd");
            let texture = folder.path().join("jbib_diff_001_a_uni.ytd");
            std::fs::write(&model, b"model").unwrap();
            std::fs::write(&texture, b"texture").unwrap();
            let mut studio = Studio::blank(cx.focus_handle());
            studio.path = Some(folder.path().join("test.vcloth"));
            studio.p.review_duplicates = false;
            for name in ["shirt.ytd", "a.png"] {
                studio.dropped = vec![name.into()];
                assert!(studio.route_drop_to_scan());
                assert!(texture_paths(&studio.dropped));
            }
            for name in [
                "project.vcloth",
                "clothing.dctpackage",
                "clothing.dctproj",
                "autosave.json",
            ] {
                studio.dropped = vec![name.into()];
                assert!(studio.route_drop_to_scan());
            }
            studio.dropped = vec!["archive.ZIP".into()];
            assert!(studio.route_drop_to_scan());
            studio.dropped = vec!["top.YDD".into()];
            assert!(studio.route_drop_to_scan());
            studio.recovery_index = Some(0);
            assert!(!studio.route_drop_to_scan());
            studio.recovery_index = None;
            studio.dropped = vec![texture, model];
            assert!(studio.route_drop_to_scan());
            let paths = std::mem::take(&mut studio.dropped);
            let prepared = studio.scan_dropped(&paths).unwrap();
            assert!(matches!(prepared, Prepared::Direct(items, _, 0, _)
                if items.len() == 1 && items[0].textures.len() == 1));
            assert!(studio.p.items.is_empty() && !studio.dirty);

            let project = folder.path().join("project.ydd");
            std::fs::create_dir(&project).unwrap();
            std::fs::write(project.join("sample.vcloth"), "{}").unwrap();
            assert!(matches!(
                studio.scan_dropped(std::slice::from_ref(&project)).unwrap(),
                Prepared::DroppedFolder(path) if path == project
            ));
        });
    }

    #[gpui::test]
    fn dropped_archives_survive_review_and_linked_save(cx: &mut gpui::TestAppContext) {
        use std::io::Write;
        cx.update(|cx| {
            let dir = tempfile::tempdir().unwrap();
            let mut studio = Studio::blank(cx.focus_handle());
            let dest = dir.path().join("open.vcloth");
            studio.path = Some(dest.clone());
            studio.p.review_duplicates = true;
            studio.p.link_assets = true;
            let mut paths = Vec::new();
            for gender in ["male", "female"] {
                let path = dir.path().join(format!("{gender}.zip"));
                crate::package::write_zip(&path, |zip| {
                    zip.start_file(
                        format!("{gender}/stream/jbib_000_u.ydd"),
                        zip::write::SimpleFileOptions::default(),
                    )?;
                    zip.write_all(gender.as_bytes())?;
                    Ok(())
                })
                .unwrap();
                paths.push(path);
            }
            let prepared = studio.scan_dropped(&paths).unwrap();
            assert!(matches!(prepared, Prepared::Review(_, false)));
            assert!(studio.p.items.is_empty());
            for path in paths {
                fs::remove_file(path).unwrap();
            }
            studio.accept_import(prepared).unwrap();
            assert_eq!(studio.p.items.len(), 2);
            studio
                .autosave
                .save_with_generated(&dest, &studio.p, &None, &studio.generated_variations)
                .unwrap();
            drop(studio);
            let saved = crate::project::open(&dest).unwrap();
            assert_eq!(saved.items.len(), 2);
            for item in saved.items {
                assert_eq!(fs::read(&item.model).unwrap(), item.gender.as_bytes());
            }
        });
    }

    #[gpui::test]
    fn dropped_folders_scan_loose_clothing_and_preserve_special_routes(
        cx: &mut gpui::TestAppContext,
    ) {
        cx.update(|cx| {
            let folder = tempfile::tempdir().unwrap();
            let mut studio = Studio::blank(cx.focus_handle());
            studio.path = Some(folder.path().join("open.vcloth"));
            studio.p.review_duplicates = false;
            let mut paths = Vec::new();
            for (index, name) in ["loose", "clothes.v2"].into_iter().enumerate() {
                let path = folder.path().join(name);
                std::fs::create_dir(&path).unwrap();
                std::fs::write(path.join(format!("jbib_{index:03}_u.ydd")), b"model").unwrap();
                paths.push(path);
                studio.dropped.clone_from(&paths);
                assert!(studio.route_drop_to_scan());
                let prepared = studio.scan_dropped(&paths).unwrap();
                assert!(matches!(prepared, Prepared::Direct(items, _, 0, _) if items.len() == paths.len()));
            }
            let root = &paths[0];
            let single = std::slice::from_ref(root);
            for edition in ["Legacy", "Enhanced"] {
                let resource = root.join(edition).join("apparel");
                std::fs::create_dir_all(resource.join("stream")).unwrap();
                std::fs::write(resource.join("fxmanifest.lua"), "").unwrap();
            }
            assert!(matches!(studio.scan_dropped(single).unwrap(), Prepared::Resource(path) if &path == root));
            for save in ["autosave.json", "pack.dctproj", "pack.vcloth", "second.vcloth"] {
                std::fs::write(root.join(save), "{}").unwrap();
                assert!(matches!(studio.scan_dropped(single).unwrap(), Prepared::DroppedFolder(path) if &path == root));
            }
            assert!(studio.p.items.is_empty() && !studio.dirty);
        });
    }

    #[gpui::test]
    fn background_folder_scan_keeps_duplicates_for_review_and_cancel(
        cx: &mut gpui::TestAppContext,
    ) {
        cx.update(|cx| {
            let folder = tempfile::tempdir().unwrap();
            let first = folder.path().join("jbib_001_u.ydd");
            std::fs::write(&first, b"test model").unwrap();
            let second = folder.path().join("jbib_002_u.ydd");
            std::fs::copy(&first, &second).unwrap();
            let mut studio = Studio::blank(cx.focus_handle());
            studio.path = Some(folder.path().join("test.vcloth"));
            studio.p.review_duplicates = true;
            let prepared = studio
                .scan_selected(&[folder.path().into()], false)
                .unwrap();
            assert!(studio.review.is_none() && studio.p.items.is_empty());
            assert!(matches!(&prepared, Prepared::Review(_, true)));
            studio.accept_import(prepared).unwrap();
            assert!(studio.review.as_ref().unwrap().has_matches());
            studio.run(Action::CancelReview).unwrap();
            assert!(studio.review.is_none() && !studio.dirty && studio.p.items.is_empty());
            studio.p.review_duplicates = false;
            let direct = studio.scan_selected(&[first, second], false).unwrap();
            assert!(matches!(direct,Prepared::Direct(items,_,0,_) if items.len()==2));
        });
    }
}
