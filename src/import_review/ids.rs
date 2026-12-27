use crate::{pack::impact::ExportIds, progress, project::Project};
use anyhow::{Context, Result};

/// A folder merge updates existing rows in place and appends the rest. Compare
/// every old drawable, since pagination can move rows outside the import.
pub(super) fn changes(
    before: &Project,
    after: &Project,
    resource: &str,
) -> Result<Vec<[String; 4]>> {
    let (old, sources) = before.fivem_build_plan()?;
    let (new, targets) = after.fivem_build_plan()?;
    let old_ids = ExportIds::default();
    let new_ids = ExportIds::default();
    let mut rows = Vec::new();
    for (i, item) in old.items.iter().enumerate() {
        progress::checkpoint()?;
        let source = sources.as_ref().map_or(i, |s| s[i]);
        let Some(j) = targets
            .as_ref()
            .map_or(Some(source), |s| s.binary_search(&source).ok())
        else {
            continue;
        };
        let next = new.items.get(j).context("Missing row after folder merge")?;
        let old_base = old.layout().collection(resource, &item.gender, 0);
        let new_base = new.layout().collection(resource, &next.gender, 0);
        let colours = if old.addon {
            item.textures.len().max(1)
        } else {
            1
        };
        for offset in (0..colours).step_by(26) {
            let location = |build: &Project, ids: &ExportIds, index: usize, base: &str| {
                if !build.addon {
                    // A replacement drawable keeps its explicit ID even with a gap at A.
                    return Ok(("Replacement".to_owned(), build.items[index].index as usize));
                }
                ids.lookup(&build.items, index, offset, true, base)
                    .map(|(name, id, _)| (name, id))
                    .context("Missing drawable in folder merge preview")
            };
            let (from, id) = location(&old, &old_ids, i, &old_base)?;
            let (to, dest) = location(&new, &new_ids, j, &new_base)?;
            if from == to && id == dest {
                continue;
            }
            let gender = match item.gender.as_str() {
                "female" => "F",
                "male" => "M",
                other => other,
            };
            let collection = if from == to {
                from
            } else {
                format!("{from} → {to}")
            };
            let reserved = if item.reserved_drawable {
                " · Reserved"
            } else {
                ""
            };
            rows.push([
                before.items[source].model.clone(),
                format!("{gender} · {}", item.slot),
                collection,
                format!("{id} → {dest}{reserved}"),
            ]);
        }
    }
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pack::Item;

    fn garment(name: &str, colours: usize) -> Item {
        Item {
            model: format!("outfits/{name}.ydd"),
            gender: "female".into(),
            slot: "jbib".into(),
            textures: vec!["fabric.ytd".into(); colours],
            ..Default::default()
        }
    }

    #[test]
    fn extra_colour_moves_reserved_slot_and_unedited_garment_after_filtering() -> Result<()> {
        let mut before = Project {
            addon: true,
            female_collection_name: "women".into(),
            remove_from_build_tags: vec!["omit".into()],
            keep_empty_slot_tags: vec!["hold".into()],
            items: vec![garment("coat", 26); 9],
            ..Default::default()
        };
        let mut omitted = garment("omitted", 20);
        omitted.tags.push("omit".into());
        let mut reserved = garment("reserved", 26);
        reserved.tags.push("hold".into());
        before
            .items
            .extend([omitted, garment("merge", 20), reserved, garment("last", 3)]);
        let mut after = before.clone();
        // The first page held 234 + 20 colours and one reserved slot.
        after.items[10].textures.push("extra.ytd".into());
        let rows = changes(&before, &after, "pack")?;
        assert_eq!(rows.len(), 2);
        assert_eq!(
            rows[0],
            [
                "outfits/reserved.ydd",
                "F · jbib",
                "women → women_02",
                "10 → 0 · Reserved"
            ]
        );
        assert_eq!(
            rows[1],
            ["outfits/last.ydd", "F · jbib", "women_02", "0 → 1"]
        );
        Ok(())
    }

    #[test]
    fn appended_drawable_moves_existing_overflow_but_not_a_filled_reservation() -> Result<()> {
        let mut blank = garment("blank", 0);
        blank.reserved_drawable = true;
        let before = Project {
            addon: true,
            items: vec![blank, garment("split", 27)],
            ..Default::default()
        };
        let mut after = before.clone();
        after.import_with_reservations(vec![garment("first", 1), garment("second", 1)]);
        let rows = changes(&before, &after, "pack")?;
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0], ["outfits/split.ydd", "F · jbib", "pack", "2 → 3"]);
        Ok(())
    }

    #[test]
    fn replacement_ids_do_not_follow_colour_counts_or_gaps() -> Result<()> {
        let mut before = Project {
            addon: false,
            items: vec![garment("coat", 2)],
            ..Default::default()
        };
        before.items[0].index = 41;
        before.items[0].texture_gaps.insert(0);
        let mut after = before.clone();
        after.items[0].textures.push("extra.ytd".into());
        assert!(changes(&before, &after, "pack")?.is_empty());
        after.items[0].index = 42;
        let rows = changes(&before, &after, "pack")?;
        assert_eq!(
            rows[0],
            ["outfits/coat.ydd", "F · jbib", "Replacement", "41 → 42"]
        );
        Ok(())
    }
}
