//! Local duplicate review. Similarity is never sufficient authority to merge.
use crate::{Studio, audit, pack::Item, progress, tools::Tool};
use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    path::Path,
};

mod artwork;
pub(crate) mod merge;
mod rendered;
mod similar;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Kind {
    Exact,
    Geometry,
    Similar,
    Entries,
    Visual,
    Rendered,
}

type Hash = [u8; 32];
pub(crate) struct Detail {
    pub label: String,
    // In the same order as the marked rows. Empty for non-rendered scans.
    pub variations: Vec<usize>,
    pub examples: Vec<artwork::Example>,
}

impl From<String> for Detail {
    fn from(label: String) -> Self {
        Self {
            label,
            variations: Vec::new(),
            examples: Vec::new(),
        }
    }
}

type Group = (Vec<usize>, Detail);

#[derive(Default)]
pub(crate) struct Review {
    pub(crate) groups: Vec<Group>,
    pub(crate) skipped: usize,
}

pub(crate) fn scan(items: &[Item], kind: Kind) -> Result<Review> {
    let mut review = match kind {
        Kind::Rendered => rendered::scan(items)?,
        Kind::Similar => similar::scan(items)?,
        Kind::Entries | Kind::Visual => artwork::scan(items, kind)?,
        _ => models(items, kind)?,
    };
    review.groups.sort_by_key(|(rows, _)| rows[0]);
    Ok(review)
}

impl Studio {
    pub(crate) fn scan_advanced_duplicates(&mut self, kind: Kind) -> Result<()> {
        let Review { groups, skipped } = scan(&self.p.items, kind)?;
        let warning = if skipped > 0 {
            format!(" · {skipped} unreadable or unsupported inputs skipped")
        } else {
            String::new()
        };
        progress::begin_commit()?;
        if groups.is_empty() {
            self.message = format!("No matches found{warning}. Marks unchanged.");
            return Ok(());
        }
        let t = &mut self.tools;
        (t.duplicate_groups, t.duplicate_details) = groups
            .into_iter()
            .map(|(rows, mut detail)| {
                detail.label.push_str(&warning);
                (rows, detail)
            })
            .unzip();
        t.duplicate_index = t.duplicate_groups.len().saturating_sub(1);
        self.tool(Tool::StepDuplicate(false))
    }
}

// Triangle lists can be reordered by exporters. Rotate each face to its
// smallest cyclic form, retaining winding, repeated faces and degenerates.
fn ordered_faces(mut faces: Vec<[u32; 3]>) -> Vec<[u32; 3]> {
    for face in &mut faces {
        let [a, b, c] = *face;
        *face = (*face).min([b, c, a]).min([c, a, b]);
    }
    faces.sort_unstable();
    faces
}

fn geometry(path: &str) -> Result<Hash> {
    let mesh = crate::preview::legacy_mesh::inspect(Path::new(path))?;
    ensure!(
        mesh.parts.iter().any(|part| !part.triangles.is_empty()),
        "No triangles"
    );
    let mut hash = Sha256::new();
    for part in mesh.parts {
        progress::checkpoint()?;
        hash.update(part.key.drawable.to_le_bytes());
        hash.update([part.key.lod]);
        hash.update(part.key.model.to_le_bytes());
        hash.update(part.key.geometry.to_le_bytes());
        hash.update(part.positions.len().to_le_bytes());
        // Compare surface geometry only. Coincident seam vertices share a
        // position ID, but their multiplicity is retained in the sorted list.
        let mut points = Vec::with_capacity(part.positions.len());
        for (index, point) in part.positions.into_iter().enumerate() {
            ensure!(
                point.iter().all(|v| v.is_finite()),
                "Invalid mesh coordinates"
            );
            points.push((point.map(|v| if v == 0. { 0 } else { v.to_bits() }), index));
        }
        points.sort_unstable();
        let mut ids = vec![0u32; points.len()];
        let mut id = 0;
        for (rank, &(point, index)) in points.iter().enumerate() {
            if rank == 0 || points[rank - 1].0 != point {
                id = u32::try_from(rank)?;
            }
            ids[index] = id;
            hash.update(bytemuck::bytes_of(&point));
        }
        progress::checkpoint()?;
        let mut faces = part.triangles;
        for face in &mut faces {
            for index in face {
                *index = *ids.get(*index as usize).context("Invalid vertex index")?;
            }
        }
        hash.update(faces.len().to_le_bytes());
        hash.update(bytemuck::cast_slice::<_, u8>(&ordered_faces(faces)));
    }
    Ok(hash.finalize().into())
}

// Ignore source filenames and drawable numbers, preserve all serialized settings,
// companion order, file types and content, including custom first-person masks.
fn signature(item: &Item, cache: &mut HashMap<String, Hash>) -> Result<Hash> {
    let mut row = item.clone();
    row.index = 0;
    let custom = row
        .first_person_mask
        .as_mut()
        .and_then(|mask| mask.custom.as_mut());
    for path in std::iter::once(&mut row.model)
        .chain(&mut row.textures)
        .chain(&mut row.alternates)
        .chain(&mut row.physics)
        .chain(custom.into_iter().flat_map(|assets| assets.paths_mut()))
    {
        progress::checkpoint()?;
        let digest = match cache.get(path) {
            Some(hash) => *hash,
            None => {
                let hash = audit::digest(path)?;
                cache.insert(path.clone(), hash);
                hash
            }
        };
        let ext = Path::new(path.as_str())
            .extension()
            .unwrap_or_default()
            .to_string_lossy();
        *path = format!("{digest:x?}.{}", ext.to_ascii_lowercase());
    }
    Ok(Sha256::digest(serde_json::to_vec(&row)?).into())
}

fn models(items: &[Item], kind: Kind) -> Result<Review> {
    let mut review = Review::default();
    let mut hashes = HashMap::new();
    let mut meshes = HashMap::new();
    let mut groups = BTreeMap::new();
    for (i, item) in items.iter().enumerate() {
        progress::checkpoint()?;
        progress::report(format_args!(
            "Comparing garment {} of {}",
            i + 1,
            items.len()
        ));
        if item.reserved_drawable {
            continue;
        }
        let key = if kind == Kind::Exact {
            signature(item, &mut hashes).ok()
        } else {
            *meshes
                .entry(&item.model)
                .or_insert_with(|| geometry(&item.model).ok())
        };
        if let Some(key) = key {
            groups
                .entry((&item.gender, &item.slot, key))
                .or_insert_with(Vec::new)
                .push(i);
        } else {
            review.skipped += 1;
        }
    }
    for rows in groups.into_values().filter(|rows| rows.len() > 1) {
        let label = if kind == Kind::Exact {
            "Exact assets and settings"
        } else {
            "Same vertex positions and triangles across LODs · compare textures and materials"
        };
        review.groups.push((rows, label.to_owned().into()));
    }
    progress::checkpoint()?;
    Ok(review)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preview::legacy_mesh::synth::build_synthetic_ydd;

    #[test]
    fn reordered_exports_are_review_only_and_preserve_winding() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let make = |name: &str, points, faces| -> Result<Item> {
            let path = dir.path().join(format!("{name}.ydd"));
            let lod = (0, points, vec![[0., 0., 1.]; 4], faces, 0);
            std::fs::write(&path, build_synthetic_ydd(&[lod], Default::default()))?;
            Ok(Item {
                gender: "female".into(),
                slot: "jbib".into(),
                model: path.display().to_string(),
                ..Default::default()
            })
        };
        let [a, b, c, d] = [[0., 0., 0.], [1., 0., 0.], [1., 1., 0.], [0., 1., 0.]];
        let base = make("base", vec![a, b, c, d], vec![[0, 1, 2], [0, 2, 3]])?;
        let shuffled = make("shuffled", vec![c, a, d, b], vec![[0, 2, 1], [3, 0, 1]])?;
        let flipped = make("flipped", vec![a, b, c, d], vec![[0, 2, 1], [0, 2, 3]])?;
        let alternate = make("alternate", vec![a, b, c, d], vec![[0, 1, 3], [1, 2, 3]])?;
        let edited = make(
            "edited",
            vec![[0.002, 0., 0.], b, c, d],
            vec![[2, 3, 0], [1, 2, 0]],
        )?;
        let mut male = shuffled.clone();
        male.gender = "male".into();
        let items = [base, shuffled, flipped, alternate, edited, male];
        let shared = models(&items, Kind::Geometry)?;
        assert_eq!(shared.groups.len(), 1);
        assert_eq!(shared.groups[0].0, [0, 1]);
        assert!(models(&items, Kind::Exact)?.groups.is_empty());
        let near = similar::scan(&items)?;
        assert_eq!(near.groups.len(), 1);
        assert_eq!(near.groups[0].0, [0, 4]);
        Ok(())
    }

    #[test]
    fn same_mesh_can_have_different_textures_and_settings() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let model = dir.path().join("top.ydd");
        let lod = (
            0,
            vec![[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]],
            vec![[0., 0., 1.]; 3],
            vec![[0, 1, 2]],
            0,
        );
        std::fs::write(&model, build_synthetic_ydd(&[lod], Default::default()))?;
        let mut items = Vec::new();
        for (i, bytes) in ["blue", "red", "blue", "blue"].iter().enumerate() {
            let path = dir.path().join(format!("{i}.ytd"));
            std::fs::write(&path, bytes.as_bytes())?;
            items.push(Item {
                index: i as u32,
                gender: "male".into(),
                model: model.display().to_string(),
                textures: vec![path.display().to_string()],
                auto_compress: i == 3,
                ..Default::default()
            });
        }
        let mut other = items[0].clone();
        other.gender = "female".into();
        items.push(other);
        let exact = models(&items, Kind::Exact)?;
        let geometry = models(&items, Kind::Geometry)?;
        assert_eq!(exact.groups.len(), 1);
        assert_eq!(geometry.groups.len(), 1);
        assert_eq!(exact.groups[0].0, [0, 2]);
        assert_eq!(geometry.groups[0].0, [0, 1, 2, 3]);
        Ok(())
    }
}
