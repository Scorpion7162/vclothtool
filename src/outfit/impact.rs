//! Folder import changes project rows but never rewrites saved looks.
use super::*;
use crate::project::Project;

#[derive(Clone, Copy, PartialEq)]
struct Link<'a> {
    row: usize,
    texture: usize,
    alternate: Option<usize>,
    // The same index may point at a replacement model or optimised texture.
    paths: [&'a str; 3],
}

fn resolve<'a>(
    piece: &Piece,
    alternate: Option<&Asset>,
    rows: &mut OutfitRows<'a>,
    digests: &mut AssetDigests<'a>,
) -> Option<Link<'a>> {
    let (row, texture) = piece.resolve_cached(rows, digests, |_| {}).ok()?;
    let item = &rows.items[row];
    let alternate = match alternate {
        Some(asset) => Some(
            asset
                .find_asset(&item.alternates, None, |_| true, item, digests)
                .ok()??,
        ),
        None => None,
    };
    Some(Link {
        row,
        texture,
        alternate,
        paths: [
            &item.model,
            item.textures.get(texture).map_or("", String::as_str),
            alternate.map_or("", |n| item.alternates[n].as_str()),
        ],
    })
}

fn describe(link: Option<Link<'_>>, piece: &Piece) -> String {
    let Some(link) = link else {
        return format!("Missing or ambiguous · {}", piece.model.name);
    };
    let mut label = format!("#{} · {}", link.row + 1, piece.slot);
    if piece.texture.is_some() {
        label.push_str(&format!(" · T{}", link.texture));
    }
    if let Some(n) = link.alternate {
        label.push_str(&format!(" · Alt {}", n + 1));
    }
    label
}

fn manifest(path: &Path, name: &str) -> Result<Manifest> {
    let mut archive = ZipArchive::new(File::open(library::path(path, name)?)?)?;
    let (look, _) = read_manifest(&mut archive)?;
    validate_camera(look.camera, look.pan)?;
    ensure!(!look.active.hidden, "Hidden active garment");
    Ok(look)
}

/// Columns: outfit name, link status, previous layer, proposed layer.
/// Read each manifest once. Cache by path across both snapshots and all looks
/// for this review only. Embedded body meshes need no extraction for this check.
pub(crate) fn saved_outfits(
    path: Option<&Path>,
    before: &Project,
    after: &Project,
    affected: &BTreeSet<usize>,
) -> Result<Vec<[String; 4]>> {
    let Some(path) = path else {
        return Ok(Vec::new());
    };
    let unverified = |name: String| [name, "Unverified".into(), "Unreadable".into(), "—".into()];
    let Ok(names) = library::names(path) else {
        return Ok(vec![unverified("Saved outfits".into())]);
    };
    let mut rows = Vec::new();
    let mut digests = AssetDigests::new();
    let mut before_rows = OutfitRows::new(&before.items);
    let mut after_rows = OutfitRows::new(&after.items);
    for name in names {
        crate::progress::checkpoint()?;
        let Ok(look) = manifest(path, &name) else {
            rows.push(unverified(name));
            continue;
        };
        let mut selected = BTreeSet::new();
        for (i, piece) in std::iter::once(&look.active)
            .chain(&look.marked)
            .enumerate()
        {
            crate::progress::checkpoint()?;
            // The active layer may also be marked. As in library::gaps, show
            // it only once and resolve its alternate with the active model.
            if i != 0 && piece == &look.active {
                continue;
            }
            let alt = if i == 0 {
                look.alternate.as_ref()
            } else {
                None
            };
            let old = resolve(piece, alt, &mut before_rows, &mut digests);
            let new = resolve(piece, alt, &mut after_rows, &mut digests);
            let status = match (old, new) {
                (_, Some(link)) if !selected.insert(link.row) => "Conflict",
                (Some(_), None) => "Lost link",
                (None, Some(_)) => "Restored",
                (None, None) => "Existing gap",
                (Some(a), Some(b)) if a != b => "Changed link",
                (Some(a), Some(_)) if affected.contains(&a.row) => "Unchanged",
                _ => continue,
            };
            rows.push([
                name.clone(),
                status.to_owned(),
                describe(old, piece),
                describe(new, piece),
            ]);
        }
    }
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn import_tracks_saved_layers_and_survives_unreadable_look() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let project = tmp.path().join("pack.vcloth");
        library::directory(&project)?;
        let model = tmp.path().join("coat.ydd");
        let alternate = tmp.path().join("alternate.ydd");
        std::fs::write(&model, b"model")?;
        std::fs::write(&alternate, b"alternate")?;
        let mut before = Project::default();
        before.items.push(Item {
            gender: "female".into(),
            slot: "jbib".into(),
            model: model.display().to_string(),
            alternates: vec![alternate.display().to_string()],
            ..Default::default()
        });
        let look = library::path(&project, "Morning")?;
        save_new(
            &look,
            &before.items,
            &Scene {
                selected: [0].into(),
                camera: [0., 0., 1.],
                alt: 1,
                ..Default::default()
            },
        )?;
        let original = std::fs::read(&look)?;
        let compare =
            |a: &Project, b: &Project| saved_outfits(Some(&project), a, b, &BTreeSet::new());
        assert!(compare(&before, &before)?.is_empty());
        let affected = saved_outfits(Some(&project), &before, &before, &[0].into())?;
        assert_eq!(affected.len(), 1);
        assert_eq!(affected[0][1], "Unchanged");
        let mut after = before.clone();
        after.items[0].alternates.clear();
        assert_eq!(compare(&before, &after)?[0][1], "Lost link");
        assert_eq!(compare(&after, &before)?[0][1], "Restored");
        assert_eq!(compare(&after, &after)?[0][1], "Existing gap");
        after.items.insert(0, before.items[0].clone());
        assert_eq!(compare(&before, &after)?[0][1], "Lost link");
        after.items[1].gender = "male".into();
        after.items.swap(0, 1);
        std::fs::write(library::path(&project, "Broken")?, b"not an archive")?;
        let rows = compare(&before, &after)?;
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0][1], "Unverified");
        assert_eq!(rows[1][1], "Changed link");
        assert!(rows[1][2].starts_with("#1 "));
        assert!(rows[1][3].starts_with("#2 "));
        assert_eq!(std::fs::read(look)?, original);
        Ok(())
    }

    #[test]
    fn import_reports_hidden_layer_colliding_with_active_garment() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let project = tmp.path().join("pack.vcloth");
        library::directory(&project)?;
        let model = tmp.path().join("coat.ydd");
        std::fs::write(&model, b"model")?;
        let mut before = Project::default();
        for index in 0..2 {
            let texture = tmp.path().join(format!("{index}.ytd"));
            std::fs::write(&texture, index.to_string())?;
            before.items.push(Item {
                gender: "female".into(),
                slot: "jbib".into(),
                index,
                model: model.display().to_string(),
                textures: vec![texture.display().to_string()],
                ..Default::default()
            });
        }
        save_new(
            &library::path(&project, "Layers")?,
            &before.items,
            &Scene {
                selected: [0, 1].into(),
                hidden_layers: [1].into(),
                camera: [0., 0., 1.],
                ..Default::default()
            },
        )?;
        let mut after = before.clone();
        let second = after.items.pop().unwrap();
        after.items[0].textures.extend(second.textures);
        let rows = saved_outfits(Some(&project), &before, &after, &[0].into())?;
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0][1], "Unchanged");
        assert_eq!(rows[1][1], "Conflict");
        Ok(())
    }
}
