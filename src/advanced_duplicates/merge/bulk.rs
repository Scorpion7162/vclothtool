use super::*;

#[derive(Default)]
pub(super) struct Bulk {
    pub(super) copies: BTreeMap<usize, usize>,
    pub(super) survivors: BTreeMap<usize, Item>,
    pub(super) skipped: Rows,
    pub(super) mapped: BTreeMap<(usize, usize), usize>,
}

pub(super) fn label(project: &Project, i: usize) -> String {
    format!(
        "#{} · {}",
        i + 1,
        crate::asset_leaf(&project.items[i].model)
    )
}

fn chunks(row: &Item) -> usize {
    row.textures.len().max(1).div_ceil(26)
}

type HashCache = std::cell::RefCell<HashMap<String, Hash>>;

#[cfg(test)]
pub(super) fn plan(
    project: &Project,
    groups: Vec<Vec<usize>>,
    protected: &BTreeSet<usize>,
    blocked: &BTreeMap<usize, &'static str>,
) -> Result<Bulk> {
    plan_cached(project, groups, protected, blocked, HashMap::new())
}

pub(super) fn plan_cached(
    project: &Project,
    groups: Vec<Vec<usize>>,
    protected: &BTreeSet<usize>,
    blocked: &BTreeMap<usize, &'static str>,
    hashes: HashMap<String, Hash>,
) -> Result<Bulk> {
    let hashes = HashCache::new(hashes);
    ensure!(project.addon, "Bulk cleanup requires an add-on project.");
    let result = propose(&hashes, project, &groups, protected, blocked)?;
    if result.copies.is_empty()
        || (!project.keep_ids_on_remove && protected.is_empty() && blocked.is_empty())
    {
        return Ok(result);
    }
    let conflicts = shifted_prefixes(project, &result, protected, blocked)?;
    if conflicts.is_empty() {
        return Ok(result);
    }
    // Rebuild the affected groups rather than dropping a removal while
    // retaining its textures or mappings on the proposed survivor.
    let mut blocked = blocked.clone();
    for &i in groups.iter().flatten() {
        if conflicts
            .get(&stream(&project.items[i]))
            .is_some_and(|&last| i <= last)
        {
            blocked
                .entry(i)
                .or_insert("Would shift a protected export ID");
        }
    }
    drop(result);
    propose(&hashes, project, &groups, protected, &blocked)
}

// Components paginate independently. Props also share a per-page limit.
fn stream(row: &Item) -> (&str, &str, &str) {
    let slot = if row.slot.starts_with("p_") {
        "p_"
    } else {
        &row.slot
    };
    (&row.gender, &row.collection, slot)
}

type Prefixes<'a> = BTreeMap<(&'a str, &'a str, &'a str), usize>;

fn shifted_prefixes<'a>(
    project: &'a Project,
    result: &Bulk,
    protected: &BTreeSet<usize>,
    blocked: &BTreeMap<usize, &'static str>,
) -> Result<Prefixes<'a>> {
    let stable = project.keep_ids_on_remove;
    let (before, indices) = project.fivem_build_plan()?;
    let source = |i: usize| indices.as_ref().map_or(i, |rows| rows[i]);
    let mut limits = Prefixes::new();
    let mut check = Vec::new();
    let mut draft = Vec::with_capacity(before.items.len());
    for (i, row) in before.items.iter().enumerate() {
        progress::checkpoint()?;
        let id = source(i);
        let removed = result.copies.contains_key(&id);
        if removed && !stable {
            continue;
        }
        if stable || protected.contains(&id) || blocked.contains_key(&id) || row.reserved_drawable {
            // Overflow drawables follow every original row. Prop slots are
            // ordered by slot name, not by the original row number.
            let last = if row.slot.starts_with("p_") || chunks(row) > 1 {
                usize::MAX
            } else {
                id
            };
            let limit = limits.entry(stream(&project.items[id])).or_default();
            *limit = (*limit).max(last);
            check.push((i, draft.len()));
        }
        // Only these fields determine pagination. A reservation exports one
        // blank drawable, with no need to generate a temporary model here.
        let count = if removed {
            0
        } else {
            result.survivors.get(&id).unwrap_or(row).textures.len()
        };
        draft.push(Item {
            gender: row.gender.clone(),
            collection: row.collection.clone(),
            slot: row.slot.clone(),
            textures: vec![String::new(); count],
            ..Default::default()
        });
    }
    let old = ExportIds::default();
    let new = ExportIds::default();
    let mut conflicts = Prefixes::new();
    for (i, target) in check {
        progress::checkpoint()?;
        let row = &before.items[i];
        let key = stream(&project.items[source(i)]);
        if (0..row.textures.len().max(1)).step_by(26).any(|v| {
            old.lookup(&before.items, i, v, true, "project")
                != new.lookup(&draft, target, v, true, "project")
        }) {
            conflicts.insert(key, limits[&key]);
        }
    }
    Ok(conflicts)
}

fn propose(
    hashes: &HashCache,
    project: &Project,
    groups: &[Vec<usize>],
    protected: &BTreeSet<usize>,
    blocked: &BTreeMap<usize, &'static str>,
) -> Result<Bulk> {
    let mut result = Bulk::default();
    let mut seen = BTreeSet::new();
    for group in groups {
        progress::checkpoint()?;
        // An embedded-only garment has no external slot to map to. Attaching
        // another row's YTD would silently replace its default appearance.
        let mut buckets = BTreeMap::<_, Vec<usize>>::new();
        for &i in group {
            let row = project.items.get(i).context("Duplicate group changed")?;
            ensure!(seen.insert(i), "Overlapping duplicate groups.");
            let reason = if let Some(&reason) = blocked.get(&i) {
                Some(reason)
            } else if !row.texture_gaps.is_empty() {
                Some("Missing texture slots")
            } else if row
                .tags
                .iter()
                .any(|tag| project.removes_tag_from_build(tag))
            {
                Some("Excluded from export")
            } else {
                None
            };
            if let Some(reason) = reason {
                result.skipped.push((label(project, i), reason.into()));
                continue;
            }
            let omissions = MetadataRule::ALL.map(|rule| {
                row.tags
                    .iter()
                    .any(|tag| project.omits_metadata_for_tag(rule, tag))
            });
            buckets
                .entry((
                    row.textures.is_empty(),
                    omissions,
                    &row.collection,
                    &row.source_group,
                ))
                .or_default()
                .push(i);
        }
        // Explain each isolated row against a real peer, favouring the largest
        // compatible set. Two references suffice even if every row differs.
        let Some((&reference, members)) = buckets.iter().max_by_key(|(_, rows)| rows.len()) else {
            continue;
        };
        let reference_row = members[0];
        let other = buckets.iter().find(|(_, rows)| rows[0] != reference_row)
            .map(|(&key, rows)| (key, rows[0]));
        for (key, mut rows) in buckets {
            if rows.len() < 2 {
                if protected.contains(&rows[0]) {
                    result.skipped.push((label(project, rows[0]), "Saved outfit reference".into()));
                } else if let Some((peer, index)) = other {
                    let (peer, index) = if rows[0] == reference_row {
                        (peer, index)
                    } else {
                        (reference, reference_row)
                    };
                    let (embedded, omissions, collection, folder) = key;
                    let mut fields = Vec::new();
                    if folder != peer.3 {
                        fields.push("folder");
                    }
                    if collection != peer.2 {
                        fields.push("collection");
                    }
                    if embedded != peer.0 {
                        fields.push("embedded vs external textures");
                    }
                    for (j, rule) in MetadataRule::ALL.iter().enumerate() {
                        if omissions[j] != peer.1[j] {
                            fields.push(rule.label());
                        }
                    }
                    result.skipped.push((
                        label(project, rows[0]),
                        format!("Differs from #{} · {}", index + 1, fields.join(", ")),
                    ));
                }
                continue;
            }
            if project.keep_ids_on_remove {
                // A split drawable can receive textures but one reservation
                // cannot replace all of its exported slots.
                rows.sort_by_key(|&i| chunks(&project.items[i]) == 1);
            }
            // A saved layer cannot be removed, but can receive extra colours.
            // Keep it out of the source list even on the pairwise fallback.
            let (targets, sources) = rows.into_iter().partition(|i| protected.contains(i));
            result.combine(project, targets, sources, hashes)?;
        }
    }
    Ok(result)
}

impl Bulk {
    fn combine(&mut self, project: &Project, targets: Vec<usize>, mut rows: Vec<usize>, hashes: &HashCache) -> Result<()> {
        let stable = project.keep_ids_on_remove;
        let mut conflict = String::new();
        let mut targets = targets.into_iter();
        loop {
            progress::checkpoint()?;
            let target = targets.next();
            let (keep, rest) = match (target, rows.split_first()) {
                (Some(i), None) => {
                    self.skipped.push((label(project, i), "Saved outfit reference".into()));
                    continue;
                }
                (Some(i), _) => (i, rows.as_slice()),
                (None, Some((&i, tail))) => (i, tail),
                (None, None) => break,
            };
            if rest.is_empty() {
                self.skipped.push((label(project, keep), conflict));
                break;
            }
            let base = &project.items[keep];
            if target.is_none() && stable && chunks(&project.items[*rest.last().unwrap()]) > 1 {
                for &i in rest {
                    self.skipped.push((
                        label(project, i),
                        "Split drawable needs multiple reservations".into(),
                    ));
                }
                break;
            }
            let fits = |merged: &Item| !stable || chunks(merged) == chunks(base);
            let mut mapping = Vec::new();
            let mut merged = base.clone();
            let mut remaining = Vec::new();
            let mut sources = Vec::new();
            // Most groups need just one pass over their model and texture files.
            if (!stable || rest.iter().all(|&i| chunks(&project.items[i]) == 1))
                && let Ok(all) = audit::merge_cached(
                    &project.items,
                    &std::iter::once(keep).chain(rest.iter().copied()).collect(),
                    keep,
                    hashes,
                    |i, old, new| mapping.push(((i, old), new)),
                )
                && fits(&all)
            {
                merged = all;
                sources.extend_from_slice(rest);
            } else {
                // One incompatible row must not prevent the other rows merging.
                // Reconsider rejected rows together with their own retained model.
                mapping.clear();
                let pair = BTreeSet::from([0, 1]);
                for &i in rest {
                    progress::checkpoint()?;
                    let source = &project.items[i];
                    if stable && chunks(source) > 1 {
                        conflict = "Split drawable needs multiple reservations".into();
                        remaining.push(i);
                        continue;
                    }
                    let start = mapping.len();
                    let items = [merged, source.clone()];
                    let candidate =
                        audit::merge_cached(&items, &pair, 0, hashes, |_, old, new| {
                            mapping.push(((i, old), new))
                        });
                    match candidate {
                        Ok(row) if fits(&row) => {
                            merged = row;
                            sources.push(i);
                            continue;
                        }
                        Ok(_) => conflict = "Extra drawable would shift preserved IDs".into(),
                        Err(e) => conflict = e.to_string().replace("Model #2", "Model"),
                    }
                    mapping.truncate(start);
                    [merged, _] = items;
                    remaining.push(i);
                }
            }
            if sources.is_empty() && target.is_some() {
                self.skipped.push((label(project, keep), "Saved outfit reference".into()));
            } else if sources.is_empty() && remaining.len() > 1 {
                self.skipped.push((label(project, keep), conflict.clone()));
            }
            if merged != *base {
                self.survivors.insert(keep, merged);
            }
            self.mapped.extend(mapping);
            for source in sources {
                self.copies.insert(source, keep);
                if project.items[source].textures.is_empty() {
                    self.mapped.insert((source, 0), 0);
                }
            }
            rows = remaining;
        }
        progress::checkpoint()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> Result<(tempfile::TempDir, Project)> {
        let dir = tempfile::tempdir()?;
        let file = |name: &str| -> Result<String> {
            let path = dir.path().join(name);
            std::fs::write(&path, name)?;
            Ok(path.display().to_string())
        };
        let row = Item {
            gender: "female".into(),
            slot: "jbib".into(),
            model: file("top.ydd")?,
            textures: vec![file("blue.ytd")?],
            ..Default::default()
        };
        let mut items = vec![row; 4];
        items[2].textures.push(file("red.ytd")?);
        Ok((
            dir,
            Project {
                addon: true,
                items,
                ..Default::default()
            },
        ))
    }

    #[test]
    fn split_rows_identify_the_actual_difference_and_peer() -> Result<()> {
        let (_dir, mut p) = fixture()?;
        p.items[2].source_group = "Summer".into();
        p.items[3].collection = "winter".into();
        let result = plan(&p, vec![vec![0, 1, 2, 3]], &BTreeSet::new(), &BTreeMap::new())?;
        assert_eq!(result.copies, [(1, 0)].into());
        assert_eq!(result.skipped, vec![
            (label(&p, 2), "Differs from #1 · folder".into()),
            (label(&p, 3), "Differs from #1 · collection".into()),
        ]);
        p.items[1].textures.clear();
        p.items[1].tags.push("hidden".into());
        p.set_metadata_tag_rule(MetadataRule::Shop, "hidden", true)?;
        let pair = plan(&p, vec![vec![0, 1]], &BTreeSet::new(), &BTreeMap::new())?;
        assert!(pair.copies.is_empty());
        assert_eq!(pair.skipped, vec![
            (label(&p, 0), "Differs from #2 · embedded vs external textures, Shop".into()),
            (label(&p, 1), "Differs from #1 · embedded vs external textures, Shop".into()),
        ]);
        Ok(())
    }

    #[test]
    fn combines_copies_and_variants_into_the_saved_row() -> Result<()> {
        let (_dir, mut p) = fixture()?;
        p.keep_ids_on_remove = true;
        let result = plan(&p, vec![vec![0, 1, 2, 3]], &[3].into(), &BTreeMap::new())?;
        assert_eq!(result.copies, [(0, 3), (1, 3), (2, 3)].into());
        assert_eq!(result.survivors[&3].textures, p.items[2].textures);
        assert_eq!(
            result.mapped,
            [((0, 0), 0), ((1, 0), 0), ((2, 0), 0), ((2, 1), 1)].into()
        );
        assert!(result.skipped.is_empty());
        Ok(())
    }

    #[test]
    fn saved_targets_never_become_sources_even_on_fallback() -> Result<()> {
        let (_dir, mut p) = fixture()?;
        p.keep_ids_on_remove = false;
        let pair = plan(&p, vec![vec![0, 1]], &[0].into(), &BTreeMap::new())?;
        assert_eq!(pair.copies, [(1, 0)].into());
        assert!(pair.survivors.is_empty());
        let both = plan(&p, vec![vec![0, 1]], &[0, 1].into(), &BTreeMap::new())?;
        assert!(both.copies.is_empty());
        p.items[0].auto_compress = true;
        let mixed = plan(&p, vec![vec![0, 1, 2]], &[0, 1].into(), &BTreeMap::new())?;
        assert_eq!(mixed.copies, [(2, 1)].into());
        assert_eq!(mixed.survivors[&1].textures, p.items[2].textures);
        let blocked = plan(&p, vec![vec![1, 2]], &[1].into(), &[(1, "Linked")].into())?;
        assert!(blocked.copies.is_empty());
        Ok(())
    }

    #[test]
    fn compact_cleanup_keeps_safe_groups_after_a_protected_id() -> Result<()> {
        let (_dir, mut p) = fixture()?;
        p.keep_ids_on_remove = false;
        let mut other = p.items[0].clone();
        other.slot = "lowr".into();
        p.items.extend([p.items[0].clone(), other.clone(), other]);
        let protected = BTreeSet::from([2]);
        let result = plan(
            &p,
            vec![vec![0, 1, 2, 3, 4], vec![5, 6]],
            &protected,
            &BTreeMap::new(),
        )?;
        assert_eq!(result.copies, [(4, 3), (6, 5)].into());
        assert_eq!(result.mapped, [((4, 0), 0), ((6, 0), 0)].into());
        assert!(result.survivors.is_empty());
        assert!(
            result
                .skipped
                .iter()
                .any(|(_, reason)| reason.contains("protected export ID"))
        );
        let mut draft = p.clone();
        draft.items.remove(6);
        draft.items.remove(4);
        let removed = result.copies.keys().copied().collect();
        let (_, shifted) = impacts(&p, &draft, &removed, &protected, false, "test", None)?;
        assert_eq!(shifted, 0);
        Ok(())
    }

    #[test]
    fn stable_cleanup_skips_changes_that_repaginate_unrelated_drawables() -> Result<()> {
        let (_dir, mut p) = fixture()?;
        p.keep_ids_on_remove = true;
        let mut full = p.items[0].clone();
        full.textures.resize(26, full.textures[0].clone());
        let mut other = p.items[0].clone();
        other.slot = "lowr".into();
        p.items = vec![full; 10];
        p.items.extend([other.clone(), other]);
        // Replacing the second 26-texture drawable with a blank would
        // move the tenth drawable from page two onto page one.
        let result = plan(
            &p,
            vec![vec![0, 1], vec![10, 11]],
            &BTreeSet::new(),
            &BTreeMap::new(),
        )?;
        assert_eq!(result.copies, [(11, 10)].into());
        assert!(
            result
                .skipped
                .iter()
                .any(|(_, reason)| reason.contains("protected export ID"))
        );
        Ok(())
    }

    #[test]
    fn respects_stable_chunk_capacity_and_keeps_compatible_rows() -> Result<()> {
        let (dir, mut p) = fixture()?;
        let png = dir.path().join("colour.png");
        let mut textures = Vec::new();
        let mut dictionaries = BTreeSet::new();
        for i in 0..28u8 {
            let ytd = dir.path().join(format!("colour-{i}.ytd"));
            image::RgbaImage::from_pixel(8, 8, image::Rgba([32, i * 8, 128, 255])).save(&png)?;
            crate::texture::write_clothing_ytd(&png, "diffuse", &ytd)?;
            assert!(dictionaries.insert(std::fs::read(&ytd)?));
            textures.push(ytd.display().to_string());
        }
        p.items[0].textures = textures[..26].to_vec();
        p.items[1].textures = textures[..1].to_vec();
        p.items[2].textures = textures[25..].to_vec();
        let run = |p: &Project| plan(p, vec![vec![0, 1, 2]], &BTreeSet::new(), &BTreeMap::new());
        let compact = run(&p)?;
        assert_eq!(compact.survivors[&0].textures, textures);
        assert_eq!(
            compact.mapped,
            [((1, 0), 0), ((2, 0), 25), ((2, 1), 26), ((2, 2), 27)].into()
        );
        p.keep_ids_on_remove = true;
        let stable = run(&p)?;
        assert_eq!(stable.copies, [(1, 0)].into());
        assert!(!stable.mapped.contains_key(&(2, 0)));
        assert_eq!(stable.skipped.len(), 1);
        p.items[0].textures.push(textures[26].clone());
        let split = run(&p)?;
        assert_eq!(split.survivors[&0].textures, textures);
        assert_eq!(split.mapped, compact.mapped);
        Ok(())
    }

    #[test]
    fn incompatible_first_row_does_not_hide_a_compatible_pair() -> Result<()> {
        let (_dir, mut p) = fixture()?;
        p.items[0].auto_compress = true;
        let result = plan(&p, vec![vec![0, 1, 2]], &BTreeSet::new(), &BTreeMap::new())?;
        assert_eq!(result.copies, [(2, 1)].into());
        assert_eq!(result.survivors[&1].textures, p.items[2].textures);
        assert_eq!(result.skipped.len(), 1);
        Ok(())
    }
}
