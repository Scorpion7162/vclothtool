//! Review small positional edits. Every candidate is checked against the
//! first garment, so chains of small edits cannot bridge unrelated meshes.
use super::*;
use crate::preview::legacy_mesh::{self, LegacyMesh};

struct Shape {
    topology: Hash,
    positions: Hash,
    min: glam::DVec3,
    max: glam::DVec3,
    centres: [glam::DVec3; 16],
}

fn describe(mesh: &LegacyMesh) -> Result<Shape> {
    let mut topology = Sha256::new();
    let mut positions = Sha256::new();
    let mut min = glam::DVec3::splat(f64::INFINITY);
    let mut max = -min;
    ensure!(
        mesh.parts.iter().any(|p| !p.triangles.is_empty()),
        "No triangles"
    );
    let mut centres = [glam::DVec3::ZERO; 16];
    let count = mesh
        .parts
        .iter()
        .map(|part| part.positions.len())
        .sum::<usize>();
    ensure!(count > 0, "No vertices");
    let mut index = 0;
    for p in &mesh.parts {
        progress::checkpoint()?;
        topology.update(p.key.drawable.to_le_bytes());
        topology.update([p.key.lod]);
        topology.update(p.key.model.to_le_bytes());
        topology.update(p.key.geometry.to_le_bytes());
        topology.update(p.positions.len().to_le_bytes());
        topology.update(p.triangles.len().to_le_bytes());
        topology.update(bytemuck::cast_slice::<_, u8>(&ordered_faces(
            p.triangles.clone(),
        )));
        positions.update(bytemuck::cast_slice::<_, u8>(&p.positions));
        for &v in &p.positions {
            let point = glam::DVec3::from(v);
            ensure!(point.is_finite(), "Invalid mesh coordinates");
            centres[index * 16 / count] += point;
            index += 1;
            min = min.min(point);
            max = max.max(point);
        }
    }
    // Divide each block sum by sqrt(block length * total length).
    // The squared distance of these summaries is a lower bound on
    // mean squared vertex displacement, even for uneven block sizes.
    for (i, centre) in centres.iter_mut().enumerate() {
        let length = ((i + 1) * count).div_ceil(16) - (i * count).div_ceil(16);
        if length > 0 {
            *centre /= (length as f64 * count as f64).sqrt();
        }
    }
    Ok(Shape {
        centres,
        topology: topology.finalize().into(),
        positions: positions.finalize().into(),
        min,
        max,
    })
}

fn vertices(mesh: &LegacyMesh) -> impl Iterator<Item = glam::DVec3> + '_ {
    mesh.parts
        .iter()
        .flat_map(|part| part.positions.iter().copied().map(glam::DVec3::from))
}

fn difference(a: &LegacyMesh, b: &LegacyMesh, limit: f64) -> Result<Option<(f64, f64)>> {
    let mut sum = 0.;
    let mut peak = 0_f64;
    let mut n = 0;
    for (u, v) in vertices(a).zip(vertices(b)) {
        if n % 8192 == 0 {
            progress::checkpoint()?;
        }
        let squared = u.distance_squared(v);
        if squared > (5. * limit).powi(2) {
            return Ok(None);
        }
        peak = peak.max(squared);
        sum += squared;
        n += 1;
    }
    let rms = (sum / f64::from(n)).sqrt();
    Ok((rms <= limit && peak > 0.).then_some((rms, peak.sqrt())))
}

struct Cluster {
    first: usize,
    shape: Shape,
    rows: Vec<usize>,
    rms: f64,
    peak: f64,
}

pub(super) fn scan(items: &[Item]) -> Result<Review> {
    let mut review = Review::default();
    let mut paths = BTreeMap::new();
    for (i, item) in items
        .iter()
        .enumerate()
        .filter(|(_, v)| !v.reserved_drawable)
    {
        paths
            .entry((&item.gender, &item.slot, &item.model))
            .or_insert_with(Vec::new)
            .push(i);
    }
    let mut paths: Vec<_> = paths.into_values().collect();
    paths.sort_unstable_by_key(|rows| rows[0]);
    let total = paths.len();
    let mut clusters = Vec::<Cluster>::new();
    let mut buckets = BTreeMap::new();
    let mut identical = BTreeMap::<_, usize>::new();
    for (offset, rows) in paths.into_iter().enumerate() {
        progress::checkpoint()?;
        progress::report(format_args!("Comparing mesh {} of {total}", offset + 1));
        let first = rows[0];
        let item = &items[first];
        let Ok((mesh, shape)) = legacy_mesh::inspect(Path::new(&item.model))
            .and_then(|mesh| describe(&mesh).map(|shape| (mesh, shape)))
        else {
            review.skipped += rows.len();
            continue;
        };
        let key = (&item.gender, &item.slot, shape.topology);
        let exact = (key, shape.positions);
        if let Some(&id) = identical.get(&exact) {
            let group: &mut Cluster = &mut clusters[id];
            group.rows.extend(rows);
            continue;
        }
        let bucket = buckets.entry(key).or_insert_with(Vec::<usize>::new);
        let mut found = None;
        for &id in bucket.iter() {
            progress::checkpoint()?;
            let anchor = &clusters[id];
            let original = &anchor.shape;
            let limit = ((original.max - original.min).length() * 0.02).clamp(0.0005, 0.005);
            if (original.min - shape.min).abs().max_element() > 5. * limit
                || (original.max - shape.max).abs().max_element() > 5. * limit
            {
                continue;
            }
            let lower = original
                .centres
                .iter()
                .zip(&shape.centres)
                .map(|(a, b)| a.distance_squared(*b))
                .sum::<f64>();
            if lower > limit * limit + 1e-14 {
                continue;
            }
            // Keep complete meshes out of the index even on large projects.
            let reference = legacy_mesh::inspect(Path::new(&items[anchor.first].model))?;
            let current = describe(&reference)?;
            ensure!(
                current.topology == original.topology && current.positions == original.positions,
                "Model changed during comparison. Scan again."
            );
            if let Some((rms, peak)) = difference(&reference, &mesh, limit)? {
                found = Some((id, rms, peak));
                break;
            }
        }
        if let Some((id, rms, peak)) = found {
            let group = &mut clusters[id];
            group.rms = group.rms.max(rms);
            group.peak = group.peak.max(peak);
            group.rows.extend(rows);
            identical.insert(exact, id);
        } else {
            let id = clusters.len();
            identical.insert(exact, id);
            bucket.push(id);
            clusters.push(Cluster {
                first,
                shape,
                rows,
                rms: 0.,
                peak: 0.,
            });
        }
    }
    for mut group in clusters.into_iter().filter(|g| g.peak > 0.) {
        group.rows.sort_unstable();
        review.groups.push((
            group.rows,
            format!(
                "Similar meshes · up to {:.2} mm RMS, {:.2} mm peak from first · review only",
                group.rms * 1000.,
                group.peak * 1000.
            )
            .into(),
        ));
    }
    progress::checkpoint()?;
    Ok(review)
}

#[cfg(test)]
mod tests {
    use super::*;
    use legacy_mesh::synth::build_synthetic_ydd;

    #[test]
    fn similar_meshes_verify_all_vertices_and_keep_the_first_anchor() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let create = |name: &str, delta: f32, reverse: bool, scale: f32| -> Result<Item> {
            let path = temp.path().join(format!("{name}.ydd"));
            let positions = vec![[delta, 0., 0.], [scale + delta, 0., 0.], [delta, scale, 0.]];
            let face = if reverse { [2, 1, 0] } else { [0, 1, 2] };
            let lod = (0, positions, vec![[0., 0., 1.]; 3], vec![face], 0);
            std::fs::write(&path, build_synthetic_ydd(&[lod], Default::default()))?;
            Ok(Item {
                model: path.to_string_lossy().into_owned(),
                slot: "jbib".into(),
                gender: "female".into(),
                ..Default::default()
            })
        };
        let base = create("base", 0., false, 1.)?;
        let copy = create("copy", 0., false, 1.)?;
        let close = create("close", 0.004, false, 1.)?;
        let distant = create("chain", 0.008, false, 1.)?;
        let reversed = create("flipped", 0.002, true, 1.)?;
        assert!(scan(&[base.clone(), copy.clone()])?.groups.is_empty());
        let mut other = close.clone();
        other.gender = "male".into();
        let mut slot = close.clone();
        slot.slot = "lowr".into();
        let mut reserved = close.clone();
        reserved.reserved_drawable = true;
        let missing = Item {
            model: "".into(),
            ..Default::default()
        };
        let review = scan(&[
            base.clone(),
            close.clone(),
            distant,
            reversed,
            copy,
            other,
            slot,
            reserved,
            base,
            close,
            missing,
        ])?;
        assert_eq!(review.groups.len(), 1);
        assert_eq!(review.groups[0].0, [0, 1, 4, 8, 9]);
        assert!(review.groups[0].1.label.contains("4.00 mm"));
        assert_eq!(review.skipped, 1);
        assert!(
            scan(&[
                create("ring", 0., false, 0.01)?,
                create("ring2", 0.004, false, 0.01)?
            ])?
            .groups
            .is_empty()
        );
        Ok(())
    }
}
