//! Project-local outfits retain the portable preset format.
use super::*;
use crate::project::store::unlinked;
use std::fs;
use std::sync::Mutex;

pub(crate) mod history;
pub(crate) mod rename;

static PRESET_UPDATE: Mutex<()> = Mutex::new(());

pub(crate) fn folder(project: &Path) -> Result<PathBuf> {
    ensure!(
        project
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("vcloth")),
        "Save the project first"
    );
    let mut name = project.as_os_str().to_owned();
    name.push(".outfits");
    let dir = PathBuf::from(name);
    ensure!(
        unlinked(&dir)?.is_none_or(|m| m.is_dir()),
        "Expected an outfit folder"
    );
    Ok(dir)
}

pub fn directory(project: &Path) -> Result<PathBuf> {
    let dir = folder(project)?;
    if !dir.exists() {
        fs::create_dir(&dir)?;
    }
    Ok(dir)
}

pub fn path(project: &Path, name: &str) -> Result<PathBuf> {
    ensure!(
        name.trim() == name && crate::package::safe_component(name) && name.len() <= 160,
        "Choose a short outfit name without path characters"
    );
    let file = folder(project)?.join(format!("{name}.voutfit"));
    ensure!(
        unlinked(&file)?.is_none_or(|m| m.is_file()),
        "Expected an outfit file"
    );
    Ok(file)
}

// Preserve incomplete looks too. Resolving against the new project would
// discard precisely the missing-slot information used by the repair dialog.
pub(crate) fn stage_copy(source: &Path, stage: &Path) -> Result<bool> {
    let dir = folder(source)?;
    if !dir.try_exists()? {
        return Ok(false);
    }
    let mut copied = false;
    for entry in fs::read_dir(dir)? {
        crate::progress::checkpoint()?;
        let file = entry?.path();
        if !file
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("voutfit"))
        {
            continue;
        }
        let name = file
            .file_stem()
            .and_then(|s| s.to_str())
            .context("Invalid outfit name")?;
        let filename = path(source, name)?;
        ensure!(
            unlinked(&file)?.is_some_and(|m| m.is_file()),
            "Expected an outfit file"
        );
        if !copied {
            fs::create_dir(stage)?;
            copied = true;
        }
        let mut input = File::open(&file)?;
        let mut output =
            File::create_new(stage.join(filename.file_name().context("Missing outfit name")?))?;
        let size = input.metadata()?.len();
        ensure!(
            io::copy(&mut input, &mut output)? == size,
            "Outfit changed during copy"
        );
    }
    Ok(copied)
}

pub fn names(project: &Path) -> Result<Vec<String>> {
    let dir = folder(project)?;
    let mut result = Vec::new();
    if !dir.try_exists()? {
        return Ok(result);
    }
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let file = entry.path();
        if !file
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("voutfit"))
        {
            continue;
        }
        ensure!(
            entry.file_type()?.is_file(),
            "Expected an outfit file at {}",
            file.display()
        );
        let name = file
            .file_stem()
            .and_then(|s| s.to_str())
            .context("Invalid outfit name")?;
        let canonical =
            path(project, name).with_context(|| format!("Cannot inspect {}", file.display()))?;
        ensure!(
            canonical.try_exists()?,
            "Cannot open saved outfit {}",
            file.display()
        );
        result.push(name.to_owned());
    }
    result.sort_by_cached_key(|name| name.to_lowercase());
    Ok(result)
}

/// Keep every resolved active or marked layer, including hidden layers. Read
/// manifests only, without extracting body meshes or changing the presets.
#[cfg(test)]
pub(crate) fn protected_rows(
    project_path: &Path,
    items: &[Item],
    stable: bool,
) -> Result<BTreeSet<usize>> {
    check_layers(project_path, items, stable, None, |_, _, _| {})
}

/// Removed project rows must be sorted. A blank reservation keeps its row.
pub(crate) fn check_layers(
    project_path: &Path,
    items: &[Item],
    stable: bool,
    merge: Option<(&[Item], &[usize])>,
    mut visit: impl FnMut(&str, &str, Option<(usize, usize)>),
) -> Result<BTreeSet<usize>> {
    let mut protected = BTreeSet::new();
    let mut digests = AssetDigests::new();
    let mut merged_digests = AssetDigests::new();
    let mut rows = OutfitRows::new(items);
    let mut merged_rows = OutfitRows::new(merge.map_or(&[], |(after, _)| after));
    for name in names(project_path)? {
        crate::progress::checkpoint()?;
        let file = path(project_path, &name)?;
        let mut archive = ZipArchive::new(File::open(&file)?)
            .with_context(|| format!("Could not open saved outfit {name}"))?;
        let (manifest, _) = read_manifest(&mut archive)
            .with_context(|| format!("Could not read saved outfit {name}"))?;
        for piece in std::iter::once(&manifest.active).chain(&manifest.marked) {
            crate::progress::checkpoint()?;
            // Existing gaps must not prevent the other layers from being protected.
            let resolved = piece.resolve_cached(&mut rows, &mut digests, |index| {
                // A blank at the saved ID blocks resolution even if a different
                // row is the better filename match. Compact cleanup adds no blanks.
                if stable {
                    protected.insert(index);
                }
            });
            if let Some((after, removed)) = merge {
                if let Ok((row, _)) = &resolved {
                    ensure!(
                        removed.binary_search(row).is_err()
                            && !(stable
                                && after.get(*row).is_some_and(|item| item.reserved_drawable)),
                        "Saved outfit ‘{name}’ uses garment #{}. Keep this garment or leave it out of the merge.",
                        row + 1
                    );
                }
                let expected = resolved
                    .as_ref()
                    .ok()
                    .map(|&(row, texture)| (row - removed.partition_point(|&i| i < row), texture));
                let actual = piece
                    .resolve_cached(&mut merged_rows, &mut merged_digests, |_| {})
                    .ok();
                ensure!(
                    actual == expected,
                    "Merge would change saved outfit {name} ({}) — keep the models separate.",
                    piece.model.name
                );
            }
            visit(&name, &piece.model.name, resolved.as_ref().ok().copied());
            if let Ok((row, _)) = resolved {
                protected.insert(row);
            }
        }
    }
    Ok(protected)
}

pub fn save(project: &Path, name: &str, items: &[Item], scene: &Scene) -> Result<history::Change> {
    let target = path(project, name)?;
    directory(project)?;
    ensure!(!target.try_exists()?, "Choose a new outfit name");
    let staged = validated_preset(&target, items, scene)?;
    history::publish(project, name, staged, None)
}

fn validated_preset(target: &Path, items: &[Item], scene: &Scene) -> Result<NamedTempFile> {
    let staged = stage_preset(target, items, scene)?;
    let loaded = load(staged.path(), items)?;
    loaded.validate_inactive_bodies()?;
    crate::tools::State::compose_outfit(items, loaded)?;
    Ok(staged)
}

pub fn update_existing(
    project: &Path,
    name: &str,
    items: &[Item],
    scene: &Scene,
    confirm: impl FnOnce() -> bool,
) -> Result<Option<history::Change>> {
    let target = path(project, name)?;
    let before = digest(&target)?;
    if !confirm() {
        return Ok(None);
    }
    let staged = validated_preset(&target, items, scene)?;
    // Another editor can save while the dialog is open or body maps are copied.
    ensure!(
        digest(&path(project, name)?)? == before,
        "This look changed. Open it again or save under another name."
    );
    history::publish(project, name, staged, Some(&before)).map(Some)
}

pub(crate) fn delete(
    project: &Path,
    name: &str,
    confirm: impl FnOnce() -> bool,
) -> Result<Option<history::Change>> {
    let before = digest(&path(project, name)?)?;
    if !confirm() {
        return Ok(None);
    }
    history::delete(project, name, &before).map(Some)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gap {
    pub label: String,
    row: usize,
    revision: [u8; 32],
}

fn inspect(file: &Path, items: &[Item]) -> Result<(Manifest, Vec<Gap>)> {
    let mut archive = ZipArchive::new(File::open(file)?)?;
    let (manifest, bytes) = read_manifest(&mut archive)?;
    let revision = Sha256::digest(&bytes).into();
    let mut missing = Vec::new();
    let mut rows = OutfitRows::new(items);
    let mut digests = AssetDigests::new();
    for (row, piece) in std::iter::once(&manifest.active)
        .chain(&manifest.marked)
        .enumerate()
    {
        if row != 0 && piece == &manifest.active {
            continue;
        }
        let resolved = piece
            .resolve_cached(&mut rows, &mut digests, |_| {})
            .and_then(|(index, _)| {
                if row == 0
                    && let Some(alt) = &manifest.alternate
                {
                    alt.resolve_alternate(&items[index])?;
                }
                Ok(())
            });
        if resolved.is_err() {
            missing.push(Gap {
                row,
                revision,
                label: piece.gap_label(),
            });
        }
    }
    Ok((manifest, missing))
}

pub fn gaps(project: &Path, name: &str, items: &[Item]) -> Result<Vec<Gap>> {
    Ok(inspect(&path(project, name)?, items)?.1)
}

pub fn summary(project: &Path, name: &str, items: &[Item]) -> Result<(usize, Vec<Gap>)> {
    let (manifest, missing) = inspect(&path(project, name)?, items)?;
    let total = 1 + manifest
        .marked
        .iter()
        .filter(|piece| *piece != &manifest.active)
        .count();
    Ok((total, missing))
}

pub fn remove_gap(
    project: &Path,
    name: &str,
    items: &[Item],
    gap: &Gap,
) -> Result<history::Change> {
    let file = path(project, name)?;
    let before = digest(&file)?;
    let (manifest, missing) = inspect(&file, items)?;
    ensure!(
        missing.contains(gap),
        "Outfit changed. Review its missing slots again."
    );

    let mut archive = ZipArchive::new(File::open(&file)?)?;
    let (_, bytes) = read_manifest(&mut archive)?;
    let revision: [u8; 32] = Sha256::digest(&bytes).into();
    ensure!(revision == gap.revision, "Outfit changed while repairing");
    let mut document: serde_json::Value = serde_json::from_slice(&bytes)?;
    let marked = document["marked"]
        .as_array_mut()
        .context("Invalid marked garments")?;
    if gap.row == 0 {
        let (index, piece) = manifest
            .marked
            .iter()
            .enumerate()
            .filter(|(_, piece)| *piece != &manifest.active)
            .min_by_key(|(index, piece)| {
                (missing.iter().any(|gap| gap.row == index + 1), piece.hidden)
            })
            .context("An outfit must keep at least one garment")?;
        if piece.hidden {
            marked[index]["hidden"] = false.into();
        }
        let active = marked[index].clone();
        let mut pieces = manifest.marked.iter();
        marked.retain(|_| pieces.next().is_some_and(|piece| piece != &manifest.active));
        document["active"] = active;
        document["alternate"] = serde_json::Value::Null;
        document["entry"] = 0.into();
        document["lod"] = serde_json::Value::Null;
    } else {
        marked.remove(gap.row - 1);
    }

    let bytes = serde_json::to_vec_pretty(&document)?;
    ensure!(
        bytes.len() as u64 <= MAX_MANIFEST,
        "Outfit manifest too large"
    );
    let mut staged = NamedTempFile::new_in(folder(project)?)?;
    let mut output = ZipWriter::new(staged.as_file_mut());
    output.set_raw_comment(archive.comment().into());
    for index in 0..archive.len() {
        crate::progress::checkpoint()?;
        let entry = archive.by_index_raw(index)?;
        if entry.name() == "outfit.json" {
            output.start_file("outfit.json", SimpleFileOptions::default())?;
            io::Write::write_all(&mut output, &bytes)?;
        } else {
            output.raw_copy_file(entry)?;
        }
    }
    output.finish()?;
    drop(archive);
    staged.as_file().sync_all()?;
    if missing.len() == 1 {
        let loaded = load(staged.path(), items)?;
        loaded.validate_inactive_bodies()?;
        crate::tools::State::compose_outfit(items, loaded)?;
    }
    ensure!(
        digest(&path(project, name)?)? == before && gaps(project, name, items)?.contains(gap),
        "Outfit changed while repairing"
    );
    history::publish(project, name, staged, Some(&before))
}

pub fn replace(
    project: &Path,
    name: &str,
    items: &[Item],
    gap: &Gap,
    index: usize,
    texture: usize,
) -> Result<history::Change> {
    let file = path(project, name)?;
    let before = digest(&file)?;
    let (mut manifest, missing) = inspect(&file, items)?;
    ensure!(
        missing.contains(gap),
        "Outfit changed. Review its missing slots again."
    );
    let old = if gap.row == 0 {
        &manifest.active
    } else {
        &manifest.marked[gap.row - 1]
    };
    let mut replacement = Piece::capture(items, index, texture)?;
    ensure!(
        old.gender == replacement.gender && old.slot == replacement.slot,
        "Choose the same gender and clothing slot"
    );
    ensure!(
        replacement.resolve(items)?.0 == index,
        "Ambiguous replacement"
    );
    let mut rows = OutfitRows::new(items);
    let mut digests = AssetDigests::new();
    for piece in std::iter::once(&manifest.active).chain(&manifest.marked) {
        ensure!(
            piece == old
                || !piece
                    .resolve_cached(&mut rows, &mut digests, |_| {})
                    .is_ok_and(|(i, _)| i == index),
            "That garment is already worn"
        );
    }
    replacement.hidden = old.hidden;
    if gap.row == 0 {
        for piece in &mut manifest.marked {
            if *piece == manifest.active {
                *piece = replacement.clone();
            }
        }
        manifest.active = replacement;
        manifest.alternate = None;
        manifest.entry = 0;
        manifest.lod = None;
    } else {
        manifest.marked[gap.row - 1] = replacement;
    }
    let bytes = serde_json::to_vec_pretty(&manifest)?;
    ensure!(
        bytes.len() as u64 <= MAX_MANIFEST,
        "Outfit manifest too large"
    );
    let mut staged = NamedTempFile::new_in(folder(project)?)?;
    let mut archive = ZipArchive::new(File::open(&file)?)?;
    let mut output = ZipWriter::new(staged.as_file_mut());
    output.start_file("outfit.json", SimpleFileOptions::default())?;
    io::Write::write_all(&mut output, &bytes)?;
    let mut remaining = MAX_BODY_TOTAL;
    for entry in manifest
        .bodies
        .iter()
        .chain(manifest.body_textures.values().flatten())
    {
        crate::progress::checkpoint()?;
        let source = archive.by_name(entry)?;
        ensure!(source.enclosed_name().is_some(), "Invalid body asset path");
        output.start_file(entry, SimpleFileOptions::default())?;
        let limit = remaining.min(MAX_BODY);
        let size = io::copy(&mut source.take(limit + 1), &mut output)?;
        ensure!(size <= limit, "Outfit body assets too large");
        remaining -= size;
    }
    output.finish()?;
    drop(archive);
    staged.as_file().sync_all()?;
    if missing.len() == 1 {
        let loaded = load(staged.path(), items)?;
        loaded.validate_inactive_bodies()?;
        crate::tools::State::compose_outfit(items, loaded)?;
    }
    ensure!(
        digest(&path(project, name)?)? == before && gaps(project, name, items)?.contains(gap),
        "Outfit changed while repairing"
    );
    history::publish(project, name, staged, Some(&before))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stable_cleanup_protects_the_saved_slot_even_when_names_differ() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let project = dir.path().join("demo.vcloth");
        directory(&project)?;
        let mut items = Vec::new();
        for name in ["a.ydd", "b.ydd", "c.ydd", "d.ydd"] {
            let model = dir.path().join(name);
            fs::write(&model, "same model")?;
            items.push(Item {
                model: model.display().to_string(),
                gender: "female".into(),
                slot: "jbib".into(),
                index: 42,
                ..Default::default()
            });
        }
        items[2].collection = "other".into();
        items[3].index = 43;
        let scene = Scene {
            camera: [0., 0., 1.],
            ..Default::default()
        };
        let preset = path(&project, "Weekend")?;
        save_new(&preset, &items, &scene)?;
        assert_eq!(load(&preset, &items)?.scene.index, 0);
        assert_eq!(protected_rows(&project, &items, false)?, [0].into());
        assert_eq!(protected_rows(&project, &items, true)?, [0, 1].into());
        items[1].reserved_drawable = true;
        assert!(load(&preset, &items).is_err());
        Ok(())
    }

    #[test]
    fn saved_looks_protect_exact_copies_even_with_hidden_layers_and_gaps() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let project = dir.path().join("demo.vcloth");
        let texture = dir.path().join("shared.ytd");
        fs::write(&texture, "texture")?;
        let mut items = Vec::new();
        for index in 0..5 {
            let model = dir.path().join(format!("shirt_{index}.ydd"));
            fs::write(&model, "identical model")?;
            items.push(Item {
                index,
                gender: "female".into(),
                slot: "jbib".into(),
                model: model.display().to_string(),
                textures: vec![texture.display().to_string()],
                ..Default::default()
            });
        }
        assert!(protected_rows(&project, &items, false)?.is_empty());
        let mut scene = Scene {
            index: 1,
            selected: [2, 4].into(),
            hidden_layers: [2].into(),
            camera: [0., 0., 1.],
            ..Default::default()
        };
        directory(&project)?;
        save_new(&path(&project, "Day")?, &items, &scene)?;
        scene.index = 3;
        save_new(&path(&project, "Night")?, &items, &scene)?;
        assert_eq!(
            protected_rows(&project, &items, false)?,
            [1, 2, 3, 4].into()
        );
        let mut merged = items[1..].to_vec();
        let check = |candidate: &[Item]| {
            check_layers(
                &project,
                &items,
                false,
                Some((candidate, &[0])),
                |_, _, _| {},
            )
        };
        assert!(check(&merged).is_ok());
        merged[1].textures.clear();
        assert!(check(&merged).is_err(), "A hidden layer lost its texture");
        #[cfg(windows)]
        {
            fs::rename(
                path(&project, "Day")?,
                folder(&project)?.join("Day.VOUTFIT"),
            )?;
            assert_eq!(names(&project)?, ["Day", "Night"]);
        }
        items.pop();
        assert_eq!(protected_rows(&project, &items, false)?, [1, 2, 3].into());
        let mut copies = crate::audit::exact_duplicates(&items)?;
        assert_eq!(copies.len(), 3);
        let protected = protected_rows(&project, &items, false)?;
        copies.retain(|row, _| !protected.contains(row));
        assert!(copies.is_empty());

        // Failure to read a preset must not be mistaken for an empty library.
        fs::write(path(&project, "Broken")?, "not a preset")?;
        assert!(protected_rows(&project, &items, false).is_err());
        Ok(())
    }

    #[test]
    fn replacing_a_named_look_requires_confirmation_and_an_unchanged_target() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let project = dir.path().join("demo.vcloth");
        let model = dir.path().join("shirt.obj");
        fs::write(&model, "v 0 0 0\nv 1 0 0\nv 0 0 1\nf 1 2 3\n")?;
        let items = [Item {
            model: model.display().to_string(),
            gender: "female".into(),
            slot: "jbib".into(),
            ..Default::default()
        }];
        let mut scene = Scene {
            camera: [0., 0., 1.],
            ..Default::default()
        };
        save(&project, "Work", &items, &scene)?;
        let file = path(&project, "Work")?;
        let original = fs::read(&file)?;
        scene.wire = true;
        let update = |scene: &Scene, yes| update_existing(&project, "Work", &items, scene, || yes);
        assert!(update(&scene, false)?.is_none());
        assert_eq!(fs::read(&file)?, original);
        scene.index = 1;
        assert!(update(&scene, true).is_err());
        assert_eq!(fs::read(&file)?, original);
        scene.index = 0;
        let result = update_existing(&project, "Work", &items, &scene, || {
            fs::write(&file, b"another editor").unwrap();
            true
        });
        assert!(result.is_err());
        assert_eq!(fs::read(&file)?, b"another editor");
        fs::write(&file, &original)?;
        let mut change = update(&scene, true)?.expect("confirmed replacement");
        let updated = fs::read(&file)?;
        assert_ne!(updated, original);
        change.exchange(&project)?;
        assert_eq!(fs::read(&file)?, original);
        change.exchange(&project)?;
        assert_eq!(fs::read(&file)?, updated);
        assert!(load(&file, &items)?.scene.wire);
        Ok(())
    }

    #[test]
    fn reserved_texture_is_a_gap_even_when_the_bytes_are_unchanged() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let project = dir.path().join("demo.vcloth");
        let model = dir.path().join("shirt.obj");
        fs::write(&model, "v 0 0 0\nv 1 0 0\nv 0 0 1\nf 1 2 3\n")?;
        let mut item = Item {
            model: model.display().to_string(),
            gender: "female".into(),
            slot: "jbib".into(),
            ..Default::default()
        };
        for color in [12, 220] {
            let file = dir.path().join(format!("{color}.png"));
            image::RgbaImage::from_pixel(4, 4, image::Rgba([color, 0, 0, 255])).save(&file)?;
            item.textures.push(file.display().to_string());
        }
        let mut items = [item];
        let scene = Scene {
            camera: [0., 0., 1.],
            ..Default::default()
        };
        save(&project, "Work", &items, &scene)?;
        items[0].reserved_textures.insert(0);
        let file = path(&project, "Work")?;
        assert!(load(&file, &items).is_err());
        let missing = gaps(&project, "Work", &items)?;
        assert_eq!(missing.len(), 1);
        assert!(missing[0].label.contains("12.png"));
        let original = fs::read(&file)?;
        assert!(remove_gap(&project, "Work", &items, &missing[0]).is_err());
        assert_eq!(fs::read(&file)?, original);
        replace(&project, "Work", &items, &missing[0], 0, 1)?;
        assert_eq!(load(&file, &items)?.scene.texture, 1);

        // After repair, moving the chosen variation and duplicating it
        // must lead back to repair, not silently switch collections.
        let mut other = items[0].clone();
        other.collection = "other".into();
        items[0].reserved_textures.clear();
        let paths = &mut items[0].textures;
        paths.swap(0, 1);
        paths.push(paths[0].clone());
        let rows = [other, items[0].clone()];
        let repaired = fs::read(&file)?;
        assert!(load(&file, &rows).is_err());
        let missing = gaps(&project, "Work", &rows)?;
        assert_eq!(missing.len(), 1);
        assert_eq!(fs::read(&file)?, repaired);
        replace(&project, "Work", &rows, &missing[0], 1, 2)?;
        let scene = load(&file, &rows)?.scene;
        assert_eq!((scene.index, scene.texture), (1, 2));
        Ok(())
    }

    #[test]
    fn named_outfit_repair_preserves_layers_and_rejects_stale_choices() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let project = dir.path().join("demo.vcloth");
        fs::write(&project, "{}")?;
        let mut items = Vec::new();
        for (index, slot) in ["jbib", "lowr", "jbib"].into_iter().enumerate() {
            let model = dir.path().join(format!("shirt{index}.obj"));
            fs::write(
                &model,
                format!("v 0 0 0\nv 1 0 0\nv 0 0 {}\nf 1 2 3\n", index + 1),
            )?;
            items.push(Item {
                model: model.display().to_string(),
                gender: "female".into(),
                slot: slot.into(),
                index: index as u32,
                ..Default::default()
            });
        }
        let scene = Scene {
            selected: BTreeSet::from([0, 1]),
            camera: [0., 0., 1.],
            ..Default::default()
        };
        assert!(path(&project, "../escape").is_err());
        save(&project, "Uniform", &items, &scene)?;
        save(&project, "Evening", &items, &scene)?;
        assert!(save(&project, "Uniform", &items, &scene).is_err());
        assert_eq!(names(&project)?, ["Evening", "Uniform"]);
        let file = path(&project, "Uniform")?;
        let original = fs::read(&file)?;
        let other = fs::read(path(&project, "Evening")?)?;
        items[0].reserved_drawable = true;
        assert!(load(&file, &items).is_err());
        let missing = gaps(&project, "Uniform", &items)?;
        assert_eq!(missing.len(), 1);
        let gap = &missing[0];
        assert!(gap.label.contains("jbib"));
        assert!(replace(&project, "Uniform", &items, gap, 1, 0).is_err());
        assert_eq!(fs::read(&file)?, original);
        let mut repair = replace(&project, "Uniform", &items, gap, 2, 0)?;
        let repaired = fs::read(&file)?;
        repair.exchange(&project)?;
        assert_eq!(fs::read(&file)?, original);
        repair.exchange(&project)?;
        assert_eq!(fs::read(&file)?, repaired);
        assert!(replace(&project, "Uniform", &items, gap, 2, 0).is_err());
        assert_eq!(fs::read(path(&project, "Evening")?)?, other);
        let loaded = load(&file, &items)?;
        assert_eq!(loaded.scene.index, 2);
        assert_eq!(loaded.scene.selected, BTreeSet::from([1, 2]));

        let (total, missing) = summary(&project, "Evening", &items)?;
        assert_eq!(total, 2);
        assert_eq!(missing.len(), 1);
        let mut removal = remove_gap(&project, "Evening", &items, &missing[0])?;
        assert_eq!(summary(&project, "Evening", &items)?, (1, vec![]));
        let evening = path(&project, "Evening")?;
        let promoted = load(&evening, &items)?.scene;
        assert_eq!(promoted.index, 1);
        assert_eq!(promoted.selected, BTreeSet::from([1]));
        assert_eq!(promoted.camera, scene.camera);
        let repaired = fs::read(&evening)?;
        removal.exchange(&project)?;
        assert_eq!(fs::read(&evening)?, other);
        removal.exchange(&project)?;
        assert_eq!(fs::read(&evening)?, repaired);
        assert!(remove_gap(&project, "Evening", &items, &missing[0]).is_err());
        assert_eq!(fs::read(&evening)?, repaired);

        items[1].reserved_drawable = true;
        let (total, missing) = summary(&project, "Uniform", &items)?;
        assert_eq!(total, 2);
        assert_eq!(missing.len(), 1);
        remove_gap(&project, "Uniform", &items, &missing[0])?;
        let remaining = load(&file, &items)?.scene;
        assert_eq!(remaining.index, 2);
        assert_eq!(remaining.selected, BTreeSet::from([2]));
        Ok(())
    }
}
