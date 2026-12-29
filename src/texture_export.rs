//! Bulk export uses numeric paths so duplicate and untrusted names stay metadata.
use crate::{pack::Item, progress, project, texture};
use anyhow::{Context, Result, ensure};
use std::{
    collections::BTreeSet,
    fs::File,
    io::{BufWriter, Write},
    path::Path,
};

#[derive(Clone, Copy, PartialEq)]
pub enum Format {
    Png,
    Dds,
    Ydd,
    Ytd,
    All,
}

impl Format {
    pub fn index_name(self) -> &'static str {
        match self {
            Self::All => "assets.jsonl",
            Self::Ydd => "models.jsonl",
            _ => "textures.jsonl",
        }
    }
}

pub(crate) fn check_selection(
    items: &[Item],
    selected: &BTreeSet<usize>,
    format: Format,
) -> Result<()> {
    ensure!(!selected.is_empty(), "Select at least one garment");
    ensure!(
        selected.last().is_some_and(|&i| i < items.len()),
        "Missing selected garment"
    );
    ensure!(
        format != Format::Ytd || selected.iter().any(|&i| !items[i].textures.is_empty()),
        "No YTD files attached. Choose PNG or DDS to extract textures embedded in YDD models."
    );
    Ok(())
}

pub fn export(
    items: &[Item],
    selected: &BTreeSet<usize>,
    dest: &Path,
    format: Format,
) -> Result<usize> {
    check_selection(items, selected, format)?;
    ensure!(
        !dest.try_exists()? && !dest.is_symlink(),
        "Choose an unused export folder"
    );
    let stage = tempfile::tempdir_in(dest.parent().context("Choose an export folder")?)?;
    let dds = format == Format::Dds;
    let mut index = BufWriter::new(File::create_new(stage.path().join(format.index_name()))?);
    let mut count = 0;
    let extension = if dds { "dds" } else { "png" };
    for (ordinal, &number) in selected.iter().enumerate() {
        let item = &items[number];
        let mask = item
            .first_person_mask
            .as_ref()
            .and_then(|m| m.custom.as_ref());
        let sources = std::iter::once(("model", 0, &item.model, "ydd"))
            .chain(
                item.alternates
                    .iter()
                    .enumerate()
                    .map(|(i, p)| ("alternate", i + 1, p, "ydd")),
            )
            .chain(
                item.textures
                    .iter()
                    .enumerate()
                    .map(|(i, p)| ("variation", i, p, "ytd")),
            )
            .chain(item.physics.iter().map(|p| ("physics", 0, p, "yld")))
            .chain(mask.map(|m| ("mask_drawable", 0, &m.drawable, "ydr")))
            .chain(mask.map(|m| ("mask_archetypes", 0, &m.archetypes, "ytyp")))
            .chain(
                mask.and_then(|m| m.texture.as_ref())
                    .map(|p| ("mask_texture", 0, p, "ytd")),
            );
        for (kind, position, source, ext) in sources {
            progress::checkpoint()?;
            if format != Format::All && !matches!(kind, "model" | "alternate" | "variation") {
                break;
            }
            if format == Format::Ydd && kind == "variation" {
                break;
            }
            if format == Format::Ytd && kind != "variation" {
                continue;
            }
            let name = crate::filename(source);
            let failed_source = || format!("Garment {} · {name}", number + 1);
            progress::report(format_args!(
                "Exporting garment {} of {} · {name}",
                ordinal + 1,
                selected.len()
            ));
            let relative = format!("item_{:06}/{kind}_{position:03}", number + 1);
            let mut record = serde_json::json!({
                "item":number, "slot":item.slot, "gender":item.gender,
                "source":name, "kind":kind, "position":position,
                "drawable_id":item.index, "collection":item.collection,
                "reserved_drawable":item.reserved_drawable,
            });
            if kind == "variation" {
                record["reserved"] = item.reserved_textures.contains(&position).into();
                if let Some(label) = item.texture_label(position) {
                    record["texture_label"] = label.into();
                }
            }
            if matches!(format, Format::Ydd | Format::Ytd | Format::All) {
                let file = format!("{relative}.{ext}");
                let path = stage.path().join(&file);
                ensure!(
                    Path::new(source)
                        .extension()
                        .is_some_and(|e| e.eq_ignore_ascii_case(ext)),
                    "{} · Expected a .{ext} file",
                    failed_source()
                );
                std::fs::create_dir_all(path.parent().unwrap())?;
                let mut input = File::open(source).with_context(failed_source)?;
                let metadata = input.metadata().with_context(failed_source)?;
                ensure!(
                    metadata.is_file() && metadata.len() > 0,
                    "{} · Expected a nonempty .{ext} file",
                    failed_source()
                );
                let mut output = File::create_new(path)?;
                let bytes = progress::copy(&mut input, &mut output).with_context(failed_source)?;
                ensure!(
                    bytes == metadata.len(),
                    "{} · File size changed while copying. Finish saving the source, then retry.",
                    failed_source()
                );
                record["file"] = file.into();
                record["bytes"] = bytes.into();
                serde_json::to_writer(&mut index, &record)?;
                index.write_all(b"\n")?;
                count += 1;
                continue;
            }
            let names = texture::export_dictionary(
                Path::new(source),
                &stage.path().join(&relative),
                dds,
            )
            .with_context(failed_source)?;
            for (entry, name) in names.into_iter().enumerate() {
                record["entry"] = entry.into();
                record["name"] = name.into();
                record["file"] = format!("{relative}/{entry:03}.{extension}").into();
                serde_json::to_writer(&mut index, &record)?;
                index.write_all(b"\n")?;
                count += 1;
            }
        }
    }
    ensure!(count > 0, "No textures found on the selected garments");
    index.flush()?;
    drop(index);
    progress::begin_commit()?;
    project::publish_directory(stage.path(), dest)?;
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn failed_export_identifies_the_source_and_does_not_publish() -> Result<()> {
        let root = tempfile::tempdir()?;
        let dest = root.path().join("export");
        let bad = root.path().join("damaged.ydd");
        texture::dictionary_fixture(&bad, true, *b"BAD!", 4, 96)?;
        let items = [
            Item::default(),
            Item {
                model: bad.display().to_string(),
                ..Default::default()
            },
        ];
        let selected = BTreeSet::from([1]);
        let error = check_selection(&items, &selected, Format::Ytd).unwrap_err();
        assert!(error.to_string().contains("PNG or DDS"));
        for format in [Format::Png, Format::Dds] {
            let error = export(&items, &selected, &dest, format).unwrap_err();
            let message = format!("{error:#}");
            assert!(message.contains("Garment 2 · damaged.ydd"), "{message}");
            assert!(message.contains("Texture entry 1"), "{message}");
            assert!(!dest.exists());
        }
        std::fs::write(&bad, [])?;
        let error = export(&items, &selected, &dest, Format::Ydd).unwrap_err();
        assert!(error.to_string().contains("Garment 2 · damaged.ydd"));
        assert!(!dest.exists());
        Ok(())
    }

    #[test]
    fn full_source_export_preserves_physics_and_custom_mask() -> Result<()> {
        let root = tempfile::tempdir()?;
        let file = |name: &str| -> Result<String> {
            let path = root.path().join(name);
            std::fs::write(&path, name)?;
            Ok(path.display().to_string())
        };
        let item = Item {
            model: file("base.ydd")?,
            alternates: vec![file("other.ydd")?],
            textures: vec![file("variation.ytd")?],
            physics: Some(file("cloth.yld")?),
            first_person_mask: Some(crate::pack::FirstPersonMask {
                model: "visor".into(),
                offset: [0.; 3],
                custom: Some(crate::pack::FirstPersonMaskAssets {
                    drawable: file("visor.ydr")?,
                    archetypes: file("visor.ytyp")?,
                    texture: Some(file("visor.ytd")?),
                }),
            }),
            ..Default::default()
        };
        let dest = root.path().join("all");
        let selected = BTreeSet::from([0]);
        let items = [item];
        assert_eq!(export(&items, &selected, &dest, Format::All)?, 7);
        let index = std::fs::read_to_string(dest.join("assets.jsonl"))?;
        assert_eq!(index.lines().count(), 7);
        for line in index.lines() {
            let row: serde_json::Value = serde_json::from_str(line)?;
            assert_eq!(
                std::fs::read_to_string(dest.join(row["file"].as_str().unwrap()))?,
                row["source"].as_str().unwrap()
            );
        }
        std::fs::remove_file(root.path().join("visor.ytyp"))?;
        let failed = root.path().join("missing");
        assert!(export(&items, &selected, &failed, Format::All).is_err());
        assert!(!failed.exists());
        assert_eq!(
            export(&items, &selected, &root.path().join("models"), Format::Ydd)?,
            2
        );
        assert_eq!(
            export(
                &items,
                &selected,
                &root.path().join("textures"),
                Format::Ytd
            )?,
            1
        );
        Ok(())
    }

    #[test]
    fn original_dictionaries_preserve_slots_and_rollback_on_missing_source() -> Result<()> {
        let root = tempfile::tempdir()?;
        let dest = root.path().join("dictionaries");
        let first = root.path().join("first.YTD");
        let last = root.path().join("last.ytd");
        std::fs::write(&first, b"original")?;
        let mut item = Item {
            textures: vec![
                first.display().to_string(),
                first.display().to_string(),
                last.display().to_string(),
            ],
            ..Default::default()
        };
        item.reserved_textures.insert(1);
        item.index = 37;
        item.collection = "winter".into();
        item.set_texture_label(0, "Bleu foncé")?;
        let selection = BTreeSet::from([0]);
        let items = [item];
        assert!(export(&items, &selection, &dest, Format::Ytd).is_err());
        assert!(!dest.exists());
        std::fs::write(&last, b"last dictionary")?;
        assert_eq!(export(&items, &selection, &dest, Format::Ytd)?, 3);
        let rows = std::fs::read_to_string(dest.join("textures.jsonl"))?;
        for (position, line) in rows.lines().enumerate() {
            let row: serde_json::Value = serde_json::from_str(line)?;
            assert_eq!(row["position"], position);
            assert_eq!(row["reserved"], position == 1);
            assert_eq!(row["drawable_id"], 37);
            assert_eq!(row["collection"], "winter");
            assert_eq!(
                row["texture_label"].as_str(),
                (position == 0).then_some("Bleu foncé")
            );
            assert_eq!(
                std::fs::read(dest.join(row["file"].as_str().unwrap()))?,
                std::fs::read(&items[0].textures[position])?
            );
        }
        assert_eq!(rows.lines().count(), 3);
        Ok(())
    }

    #[test]
    fn failed_export_leaves_no_partial_directory_or_changed_files() -> Result<()> {
        let root = tempfile::tempdir()?;
        let dest = root.path().join("textures");
        let items = [Item::default()];
        for selection in [BTreeSet::new(), BTreeSet::from([1]), BTreeSet::from([0])] {
            assert!(export(&items, &selection, &dest, Format::Png).is_err());
            assert_eq!(std::fs::read_dir(root.path())?.count(), 0);
        }
        let model = root.path().join("valid.ydd");
        texture::dictionary_fixture(&model, true, *b"DXT1", 4, 96)?;
        let items = [Item {
            model: model.display().to_string(),
            ..Default::default()
        }];
        let selection = BTreeSet::from([0]);
        assert_eq!(export(&items, &selection, &dest, Format::Dds)?, 2);
        let first = dest.join("item_000001/model_000/000.dds");
        let original = std::fs::read(&first)?;
        std::fs::write(dest.join("textures.jsonl"), "keep")?;
        let error = export(&items, &selection, &dest, Format::Dds).unwrap_err();
        assert_eq!(error.to_string(), "Choose an unused export folder");
        assert_eq!(std::fs::read(first)?, original);
        assert_eq!(
            std::fs::read_to_string(dest.join("textures.jsonl"))?,
            "keep"
        );
        Ok(())
    }
}
