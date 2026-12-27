//! Phase 2: Safe Legacy v165 YDD binary writeback, shading rotation (§6.5),
//! verified bounds updates (§8), protected-byte diff, and reopen verification.

use super::{
    pipeline::{FitCandidate, FitReport, part_key_of, part_to_surface},
    quality::{Verdict, evaluate_quality},
    solve::{Settings, eps_for_height},
};
use crate::preview::{
    Preview, Resource,
    legacy_mesh::{BoundsSpace, LegacyMesh, inspect},
};
use anyhow::{Context, Result, bail, ensure};
use glam::{DQuat, DVec3};
use std::{collections::BTreeSet, io::Write, path::Path};

fn write_f32_le(buf: &mut [u8], at: usize, val: f32) -> Result<()> {
    ensure!(val.is_finite(), "Refusing to write non-finite float");
    buf.get_mut(at..at + 4)
        .context("Write out of bounds")?
        .copy_from_slice(&val.to_le_bytes());
    Ok(())
}

fn read_f32_le(buf: &[u8], at: usize) -> Result<f32> {
    let bytes: [u8; 4] = buf
        .get(at..at + 4)
        .context("Read out of bounds")?
        .try_into()?;
    Ok(f32::from_le_bytes(bytes))
}

fn angle_weighted_normals(positions: &[DVec3], triangles: &[[u32; 3]]) -> Vec<DVec3> {
    let mut normals = vec![DVec3::ZERO; positions.len()];
    for &tri in triangles {
        let [a, b, c] = tri.map(|i| positions[i as usize]);
        let fn_vec = (b - a).cross(c - a);
        let len = fn_vec.length();
        if len <= 1e-18 {
            continue;
        }
        let fn_unit = fn_vec / len;
        for (k, (p0, p1, p2)) in [(a, b, c), (b, c, a), (c, a, b)].into_iter().enumerate() {
            let d1 = (p1 - p0).normalize_or_zero();
            let d2 = (p2 - p0).normalize_or_zero();
            let angle = d1.dot(d2).clamp(-1.0, 1.0).acos();
            normals[tri[k] as usize] += fn_unit * angle;
        }
    }
    for n in &mut normals {
        *n = n.normalize_or_zero();
    }
    normals
}

fn shortest_arc(from: DVec3, to: DVec3) -> Option<DQuat> {
    if from.length_squared() < 1e-12 || to.length_squared() < 1e-12 {
        return None;
    }
    let dot = from.dot(to);
    if dot < -0.999 {
        return None;
    }
    let c = from.cross(to);
    let q = DQuat::from_xyzw(c.x, c.y, c.z, 1.0 + dot);
    if q.length_squared() < 1e-18 {
        None
    } else {
        Some(q.normalize())
    }
}

fn encode_snorm8(v: f64) -> u8 {
    (v.clamp(-1.0, 1.0) * 127.0).round() as i8 as u8
}

fn merge_allowlist(mut ranges: Vec<(usize, usize)>) -> Vec<(usize, usize)> {
    if ranges.is_empty() {
        return ranges;
    }
    ranges.sort_unstable();
    let mut merged = Vec::with_capacity(ranges.len());
    let mut cur = ranges[0];
    for &(s, e) in &ranges[1..] {
        if s <= cur.1 {
            cur.1 = cur.1.max(e);
        } else {
            merged.push(cur);
            cur = (s, e);
        }
    }
    merged.push(cur);
    merged
}

/// Verify that `patched` equals `original` byte-for-byte outside `allowlist` (§8).
fn verify_protected_bytes(
    original: &[u8],
    patched: &[u8],
    allowlist: &[(usize, usize)],
) -> Result<()> {
    ensure!(
        original.len() == patched.len(),
        "Inflated resource length changed ({} -> {})",
        original.len(),
        patched.len()
    );
    let merged = merge_allowlist(allowlist.to_vec());
    let mut cursor = 0usize;
    for (s, e) in merged {
        ensure!(
            s <= e && e <= original.len(),
            "Allowlist range out of bounds"
        );
        if cursor < s {
            ensure!(
                original[cursor..s] == patched[cursor..s],
                "Protected-byte mismatch in range {cursor}..{s}"
            );
        }
        cursor = e;
    }
    if cursor < original.len() {
        ensure!(
            original[cursor..] == patched[cursor..],
            "Protected-byte mismatch in trailing range {cursor}..{}",
            original.len()
        );
    }
    Ok(())
}

/// Patch a copy of `mesh.inflated` with fitted positions, rotated normals/tangents,
/// and verified bounds updates, returning `(patched_inflated, shading_warnings)`.
pub(crate) fn plan_patched_bytes(
    mesh: &LegacyMesh,
    candidate: &FitCandidate<'_>,
) -> Result<(Vec<u8>, Vec<String>)> {
    let mut warnings = Vec::new();
    let out = patch_streams_and_bounds(mesh, candidate, |_, warning| warnings.push(warning))?;
    Ok((out, warnings))
}

fn patch_streams_and_bounds(
    mesh: &LegacyMesh,
    candidate: &FitCandidate<'_>,
    mut warn: impl FnMut(usize, String),
) -> Result<Vec<u8>> {
    ensure!(
        candidate.report.verdict != Verdict::Blocked,
        "Cannot export a Blocked fit candidate"
    );
    ensure!(
        candidate.part_positions.len() == mesh.parts.len(),
        "Candidate part count mismatch"
    );

    let mut out = mesh.inflated.clone();
    let mut allowlist: Vec<(usize, usize)> = Vec::new();
    let mut patched_streams: BTreeSet<usize> = BTreeSet::new();

    // 1. Patch vertex positions, normals, and tangents once per physical stream.
    for (pi, part) in mesh.parts.iter().enumerate() {
        if !patched_streams.insert(part.stream) {
            continue;
        }
        let stream = &mesh.streams[part.stream];
        let orig_pos: Vec<DVec3> = part
            .positions
            .iter()
            .copied()
            .map(DVec3::from_array)
            .collect();
        let new_pos = &candidate.part_positions[pi];
        ensure!(
            new_pos.len() == stream.count,
            "Fitted vertex count mismatch"
        );

        let norm_field = stream.field(3);
        let tan_field = stream.field(14);
        if let Some(nf) = norm_field {
            ensure!(
                matches!(nf.kind, 6 | 7 | 10),
                "Unsupported normal encoding type {}",
                nf.kind
            );
        }
        if let Some(tf) = tan_field {
            ensure!(
                tf.kind == 7,
                "Unsupported tangent encoding type {} (expected float4 type 7)",
                tf.kind
            );
        }

        let geo_n_old = angle_weighted_normals(&orig_pos, &part.triangles);
        let geo_n_new = angle_weighted_normals(new_pos, &part.triangles);

        for v in 0..stream.count {
            let at = stream.base + v * stream.stride;
            let moved = orig_pos[v] != new_pos[v];
            if moved {
                for a in 0..3 {
                    write_f32_le(&mut out, at + a * 4, new_pos[v][a] as f32)?;
                }
                allowlist.push((at, at + 12));
            }

            // Update shading only if the vertex's geometric normal changed.
            let n_changed = geo_n_old[v].distance_squared(geo_n_new[v]) > 1e-12;
            if (norm_field.is_none() && tan_field.is_none())
                || (!n_changed && (!moved || geo_n_old[v].length_squared() > 1e-12))
            {
                continue;
            }
            let Some(rot) = shortest_arc(geo_n_old[v], geo_n_new[v]) else {
                warn(
                    part.stream,
                    format!(
                        "Singular shading frame on stream {} vertex {v}; preserved original shading",
                        part.stream
                    ),
                );
                continue;
            };

            let mut updated_normal = None;
            if let Some(nf) = norm_field {
                let nat = at + nf.offset;
                if matches!(nf.kind, 6 | 7) {
                    let old_n = DVec3::new(
                        f64::from(read_f32_le(&mesh.inflated, nat)?),
                        f64::from(read_f32_le(&mesh.inflated, nat + 4)?),
                        f64::from(read_f32_le(&mesh.inflated, nat + 8)?),
                    );
                    if old_n.length_squared() > 1e-10 {
                        let new_n = (rot * old_n).normalize();
                        for a in 0..3 {
                            write_f32_le(&mut out, nat + a * 4, new_n[a] as f32)?;
                        }
                        allowlist.push((nat, nat + 12));
                        updated_normal = Some(new_n);
                    }
                } else if nf.kind == 10 {
                    let raw = &mesh.inflated[nat..nat + 3];
                    let old_n = DVec3::new(
                        (f64::from(raw[0] as i8) / 127.0).max(-1.0),
                        (f64::from(raw[1] as i8) / 127.0).max(-1.0),
                        (f64::from(raw[2] as i8) / 127.0).max(-1.0),
                    );
                    if old_n.length_squared() > 1e-10 {
                        let new_n = (rot * old_n).normalize();
                        out[nat] = encode_snorm8(new_n.x);
                        out[nat + 1] = encode_snorm8(new_n.y);
                        out[nat + 2] = encode_snorm8(new_n.z);
                        // 4th byte at nat+3 preserved untouched.
                        allowlist.push((nat, nat + 3));
                        updated_normal = Some(new_n);
                    }
                }
            }

            if let Some(tf) = tan_field {
                let tat = at + tf.offset;
                let old_t = DVec3::new(
                    f64::from(read_f32_le(&mesh.inflated, tat)?),
                    f64::from(read_f32_le(&mesh.inflated, tat + 4)?),
                    f64::from(read_f32_le(&mesh.inflated, tat + 8)?),
                );
                if old_t.length_squared() > 1e-10 {
                    let mut new_t = rot * old_t;
                    if let Some(n) = updated_normal {
                        new_t -= n * new_t.dot(n);
                    }
                    if new_t.length_squared() > 1e-10 {
                        new_t = new_t.normalize();
                        for a in 0..3 {
                            write_f32_le(&mut out, tat + a * 4, new_t[a] as f32)?;
                        }
                        // Tangent handedness (w at tat+12..tat+16) preserved untouched.
                        allowlist.push((tat, tat + 12));
                    }
                }
            }
        }
    }

    // 2. Verified bounds updates (§8).
    for bref in &mesh.bounds {
        let z_shift = match bref.space {
            BoundsSpace::Zero => 0.0,
            BoundsSpace::PlusOneZ => 1.0,
            BoundsSpace::Unknown(delta) => {
                bail!(
                    "BoundsSpaceUnknown on drawable {}: unrecognized bounds offset ({:.4}, {:.4}, {:.4})",
                    bref.drawable,
                    delta[0],
                    delta[1],
                    delta[2]
                );
            }
        };

        // Compute new vertex union across all LODs/parts for this drawable.
        let mut new_min = DVec3::splat(f64::INFINITY);
        let mut new_max = DVec3::splat(f64::NEG_INFINITY);
        for (pi, part) in mesh.parts.iter().enumerate() {
            if part.key.drawable != bref.drawable {
                continue;
            }
            for &p in &candidate.part_positions[pi] {
                let shifted = DVec3::new(p.x, p.y, p.z + z_shift);
                new_min = new_min.min(shifted);
                new_max = new_max.max(shifted);
            }
        }

        if new_min.x.is_finite() {
            let d = bref.drawable_offset;
            let old_min = DVec3::new(
                f64::from(read_f32_le(&mesh.inflated, d + 0x30)?),
                f64::from(read_f32_le(&mesh.inflated, d + 0x34)?),
                f64::from(read_f32_le(&mesh.inflated, d + 0x38)?),
            );
            let old_max = DVec3::new(
                f64::from(read_f32_le(&mesh.inflated, d + 0x40)?),
                f64::from(read_f32_le(&mesh.inflated, d + 0x44)?),
                f64::from(read_f32_le(&mesh.inflated, d + 0x48)?),
            );
            let needs_aabb = new_min.x < old_min.x
                || new_min.y < old_min.y
                || new_min.z < old_min.z
                || new_max.x > old_max.x
                || new_max.y > old_max.y
                || new_max.z > old_max.z;
            if needs_aabb {
                let umin = old_min.min(new_min);
                let umax = old_max.max(new_max);
                for a in 0..3 {
                    let lo = (umin[a] as f32).next_down();
                    let hi = (umax[a] as f32).next_up();
                    write_f32_le(&mut out, d + 0x30 + a * 4, lo)?;
                    write_f32_le(&mut out, d + 0x40 + a * 4, hi)?;
                }
                // Preserve w padding at +0x3c..+0x40 and +0x4c..+0x50.
                allowlist.push((d + 0x30, d + 0x3c));
                allowlist.push((d + 0x40, d + 0x4c));
            }

            // Retain sphere center, expand radius only if any vertex exceeds it.
            let center = DVec3::new(
                f64::from(read_f32_le(&mesh.inflated, d + 0x20)?),
                f64::from(read_f32_le(&mesh.inflated, d + 0x24)?),
                f64::from(read_f32_le(&mesh.inflated, d + 0x28)?),
            );
            let old_r = f64::from(read_f32_le(&mesh.inflated, d + 0x2c)?);
            let mut max_dist = old_r;
            for (pi, part) in mesh.parts.iter().enumerate() {
                if part.key.drawable != bref.drawable {
                    continue;
                }
                for &p in &candidate.part_positions[pi] {
                    let shifted = DVec3::new(p.x, p.y, p.z + z_shift);
                    max_dist = max_dist.max(shifted.distance(center));
                }
            }
            if max_dist > old_r {
                write_f32_le(&mut out, d + 0x2c, ((max_dist + 1e-4) as f32).next_up())?;
                allowlist.push((d + 0x2c, d + 0x30));
            }
        }

        // Update Model.Bounds entries (in vertex rest space, no Z shift).
        for mb in &bref.model_bounds {
            let matching_parts: Vec<usize> = mesh
                .parts
                .iter()
                .enumerate()
                .filter(|(_, p)| {
                    p.key.drawable == mb.drawable && p.key.lod == mb.lod && p.key.model == mb.model
                })
                .map(|(i, _)| i)
                .collect();
            if matching_parts.is_empty() {
                continue;
            }
            let mut patch_entry = |entry_idx: usize, p_min: DVec3, p_max: DVec3| -> Result<()> {
                let base = mb.offset + entry_idx * 32;
                let omin = DVec3::new(
                    f64::from(read_f32_le(&mesh.inflated, base)?),
                    f64::from(read_f32_le(&mesh.inflated, base + 4)?),
                    f64::from(read_f32_le(&mesh.inflated, base + 8)?),
                );
                let omax = DVec3::new(
                    f64::from(read_f32_le(&mesh.inflated, base + 16)?),
                    f64::from(read_f32_le(&mesh.inflated, base + 20)?),
                    f64::from(read_f32_le(&mesh.inflated, base + 24)?),
                );
                if p_min.x < omin.x
                    || p_min.y < omin.y
                    || p_min.z < omin.z
                    || p_max.x > omax.x
                    || p_max.y > omax.y
                    || p_max.z > omax.z
                {
                    let umin = omin.min(p_min);
                    let umax = omax.max(p_max);
                    for a in 0..3 {
                        write_f32_le(&mut out, base + a * 4, (umin[a] as f32).next_down())?;
                        write_f32_le(&mut out, base + 16 + a * 4, (umax[a] as f32).next_up())?;
                    }
                    allowlist.push((base, base + 12));
                    allowlist.push((base + 16, base + 28));
                }
                Ok(())
            };

            let mut agg_min = DVec3::splat(f64::INFINITY);
            let mut agg_max = DVec3::splat(f64::NEG_INFINITY);
            for (local_i, &pi) in matching_parts.iter().enumerate() {
                let mut gmin = DVec3::splat(f64::INFINITY);
                let mut gmax = DVec3::splat(f64::NEG_INFINITY);
                for &p in &candidate.part_positions[pi] {
                    gmin = gmin.min(p);
                    gmax = gmax.max(p);
                }
                agg_min = agg_min.min(gmin);
                agg_max = agg_max.max(gmax);
                if mb.entry_count > 1 && local_i + 1 < mb.entry_count {
                    patch_entry(local_i + 1, gmin, gmax)?;
                }
            }
            patch_entry(0, agg_min, agg_max)?;
        }
    }

    // 3. Verify every protected byte outside allowlist is bit-for-bit identical (§8).
    verify_protected_bytes(&mesh.inflated, &out, &allowlist)?;

    Ok(out)
}

fn decoded_report(
    original: &LegacyMesh,
    decoded: &LegacyMesh,
    candidate: &FitCandidate<'_>,
    shading_warnings: &[Vec<String>],
) -> Result<FitReport> {
    let mut report = candidate.report.clone();
    ensure!(
        decoded.drawables == original.drawables
            && decoded.parts.len() == original.parts.len()
            && report.parts.len() == original.parts.len()
            && candidate.bindings.len() == original.parts.len(),
        "Reopened YDD structure changed"
    );
    report.warnings.clear();
    let eps = eps_for_height(candidate.settings.ref_height);
    for (i, summary) in report.parts.iter_mut().enumerate() {
        let before = &original.parts[i];
        let after = &decoded.parts[i];
        ensure!(
            part_key_of(summary) == before.key
                && before.key == after.key
                && before.positions.len() == after.positions.len()
                && before.triangles == after.triangles,
            "Reopened YDD topology changed at part {i}"
        );
        let rest = part_to_surface(original, before, eps)?;
        let positions: Vec<_> = after
            .positions
            .iter()
            .copied()
            .map(DVec3::from_array)
            .collect();
        summary.quality = evaluate_quality(
            &rest,
            &positions,
            candidate.pair,
            &candidate.bindings[i],
            &candidate.settings,
            summary.quality.sample_count,
        );
        ensure!(
            summary.quality.verdict != Verdict::Blocked,
            "Decoded fit blocked at LOD {} geo {}: {}",
            summary.lod,
            summary.geometry,
            summary.quality.warnings.join("; ")
        );
        if !shading_warnings[before.stream].is_empty() {
            summary.quality.verdict = Verdict::Review;
            summary
                .quality
                .warnings
                .extend_from_slice(&shading_warnings[before.stream]);
        }
        for warning in &summary.quality.warnings {
            report.warnings.push(format!(
                "LOD {} geo {}: {warning}",
                summary.lod, summary.geometry
            ));
        }
    }
    report.verdict = if report.warnings.is_empty() {
        Verdict::Ready
    } else {
        Verdict::Review
    };
    Ok(report)
}

/// Write a validated fitted Legacy YDD to an unused destination path using a
/// staged transaction, independent reopen verification, and `persist_noclobber` (§8).
pub(crate) fn export_checked_ydd(
    mesh: &LegacyMesh,
    candidate: &FitCandidate<'_>,
    settings: &Settings,
    source_path: Option<&Path>,
    destination: &Path,
) -> Result<FitReport> {
    ensure!(
        candidate.report.verdict != Verdict::Blocked,
        "Cannot export a Blocked fit candidate"
    );
    ensure!(
        candidate.report.garment_sha256 == mesh.sha256 && candidate.settings == *settings,
        "Fit candidate no longer matches the garment or settings"
    );
    ensure!(
        !destination.try_exists()?,
        "Destination already exists; choose an unused output path"
    );
    if let Some(src) = source_path
        && src.try_exists()?
        && let (Ok(sc), Ok(dc)) = (
            src.parent().unwrap_or(Path::new(".")).canonicalize(),
            destination
                .parent()
                .unwrap_or(Path::new("."))
                .canonicalize(),
        )
        && sc == dc
        && src.file_name() == destination.file_name()
    {
        bail!("Destination aliases source file");
    }

    let parent = destination
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut temp = tempfile::NamedTempFile::new_in(parent)?;

    let mut shading_warnings = vec![Vec::new(); mesh.streams.len()];
    if settings.strength == 0.0 {
        // §6.2 & §8: zero strength copies original compressed bytes identically.
        temp.write_all(&mesh.raw_bytes)?;
        temp.flush()?;
        let reopened = Resource::open(temp.path())?;
        ensure!(
            reopened.0 == mesh.inflated,
            "Zero-strength reopen verification failed"
        );
    } else {
        let planned = patch_streams_and_bounds(mesh, candidate, |stream, warning| {
            shading_warnings[stream].push(warning)
        })?;

        temp.write_all(&mesh.header)?;
        let mut encoder =
            flate2::write::DeflateEncoder::new(&mut temp, flate2::Compression::fast());
        encoder.write_all(&planned)?;
        encoder.finish()?;
        temp.flush()?;

        // Independent reopen verification (§8): Resource::open + legacy_mesh::inspect + Preview.
        let reopened_res = Resource::open(temp.path())?;
        ensure!(
            reopened_res.0 == planned,
            "Reopened inflated bytes do not match planned patch"
        );
    }
    let reopened_mesh = inspect(temp.path())?;
    let report = decoded_report(mesh, &reopened_mesh, candidate, &shading_warnings)?;
    let lods = Preview::lod_stats(temp.path())?;
    ensure!(!lods.is_empty(), "Reopened YDD has no previewable LODs");
    for lod in &lods {
        let view = Preview::load_at(temp.path(), None, Some(lod.level), 0)?;
        ensure!(
            view.has_geometry(),
            "Reopened YDD failed preview load at LOD {}",
            lod.level
        );
    }

    temp.persist_noclobber(destination)
        .map_err(|e| anyhow::anyhow!("Failed to persist without clobbering: {}", e.error))?;
    Ok(report)
}
