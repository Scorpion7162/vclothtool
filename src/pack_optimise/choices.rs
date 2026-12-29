use super::*;

pub(super) struct Choices {
    pub(super) kept: BTreeSet<usize>,
    linked: Vec<bool>,
    peers: HashMap<usize, Vec<usize>>,
}

impl Choices {
    pub(super) fn new(items: &[Item], plan: &merges::Plan, r: &mut Report) -> Self {
        let choices = Self::build(
            items,
            plan,
            r.files
                .iter()
                .map(|f| (&f.source, f.original_digest, f.copy.is_some())),
        );
        choices.refresh(r);
        choices
    }

    pub(super) fn build<'a>(
        items: &[Item],
        plan: &merges::Plan,
        files: impl Iterator<Item = (&'a String, [u8; 32], bool)> + Clone,
    ) -> Self {
        let linked: BTreeSet<_> = plan
            .items
            .iter()
            .filter(|i| !i.reserved_drawable)
            .flat_map(eligible)
            .collect();
        let indices: HashMap<_, _> = files
            .clone()
            .enumerate()
            .filter_map(|(i, (path, digest, copy))| copy.then_some((path, (i, digest))))
            .collect();
        let mut peers: HashMap<usize, Vec<usize>> = HashMap::new();
        // A shared texture can participate in more than one merge.
        let mut first = HashMap::new();
        for &[keep, remove] in &plan.rows {
            for path in eligible(&items[keep]).chain(eligible(&items[remove])) {
                let Some(&(i, digest)) = indices.get(path) else {
                    continue;
                };
                let key = (
                    keep,
                    digest,
                    Path::new(path).extension().unwrap().to_ascii_lowercase(),
                );
                let j = *first.entry(key).or_insert(i);
                if i != j {
                    peers.entry(i).or_default().push(j);
                    peers.entry(j).or_default().push(i);
                }
            }
        }
        Self {
            kept: BTreeSet::new(),
            linked: files
                .map(|(source, _, _)| linked.contains(source))
                .collect(),
            peers,
        }
    }

    pub(super) fn toggle(&mut self, i: usize, merge: bool, r: &mut Report) {
        let keep = !self.kept.contains(&i);
        self.set(vec![i], keep, merge, r);
    }

    pub(super) fn sync_merges(&mut self, r: &mut Report) {
        // A replacement plan may have different linked files even if none
        // of the user's decisions changed.
        self.refresh(r);
        self.set(self.kept.iter().copied().collect(), true, true, r);
    }

    pub(super) fn set(&mut self, mut pending: Vec<usize>, keep: bool, merge: bool, r: &mut Report) {
        let mut seen = BTreeSet::new();
        while let Some(i) = pending.pop() {
            if !seen.insert(i) {
                continue;
            }
            let changed = if keep {
                self.kept.insert(i)
            } else {
                self.kept.remove(&i)
            };
            if changed {
                self.account(r, i, !keep, false);
                self.account(r, i, keep, true);
            }
            if merge && let Some(peers) = self.peers.get(&i) {
                pending.extend(peers);
            }
        }
        Self::savings(r);
    }

    fn refresh(&self, r: &mut Report) {
        r.after_disk = 0;
        r.after_vram = 0;
        r.linked_disk_after = 0;
        r.linked_vram_after = 0;
        r.linked_oversized_after = 0;
        r.linked_incomplete_mips_after = 0;
        r.changed = 0;
        r.oversized_after = 0;
        r.incomplete_mips_after = 0;
        for i in 0..r.files.len() {
            self.account(r, i, self.kept.contains(&i), true);
        }
        Self::savings(r);
    }

    // A checkbox changes only this resource and its merge peers. Use the
    // same contributions for initial totals and later incremental updates.
    fn account(&self, r: &mut Report, i: usize, keep: bool, add: bool) {
        let f = &r.files[i];
        let count = |total: &mut usize, value: bool| {
            if add {
                *total += usize::from(value);
            } else {
                *total -= usize::from(value);
            }
        };
        let bytes = |total: &mut u64, value: u64| {
            if add {
                *total += value;
            } else {
                *total -= value;
            }
        };
        count(&mut r.changed, !keep && f.copy.is_some());
        let disk = if keep { f.before_disk } else { f.after_disk };
        bytes(&mut r.after_disk, disk);
        if self.linked[i] {
            bytes(&mut r.linked_disk_after, disk);
        }
        for m in &f.maps {
            let ([w, h], levels, size) = if keep {
                (m.before, m.old_levels, m.old_bytes)
            } else {
                (m.after, m.levels, m.bytes)
            };
            let oversized = m.oversized && (keep || m.output.is_none());
            let incomplete = u32::from(levels) < w.max(h).ilog2() + 1;
            bytes(&mut r.after_vram, size as u64);
            count(&mut r.oversized_after, oversized);
            count(&mut r.incomplete_mips_after, incomplete);
            if self.linked[i] {
                bytes(&mut r.linked_vram_after, size as u64);
                count(&mut r.linked_oversized_after, oversized);
                count(&mut r.linked_incomplete_mips_after, incomplete);
            }
        }
    }

    fn savings(r: &mut Report) {
        r.disk_bytes_saved = i128::from(r.before_disk) - i128::from(r.after_disk);
        r.vram_bytes_saved = i128::from(r.before_vram) - i128::from(r.after_vram);
    }

    pub(super) fn apply(self, r: &mut Report, stage: &Path) -> Result<()> {
        for i in self.kept {
            let f = &mut r.files[i];
            let copy = stage.join(f.copy.take().context("Missing staged copy")?);
            let dir = copy.parent().context("Missing staging directory")?;
            ensure!(
                !fs::symlink_metadata(dir)?.is_symlink()
                    && dir.canonicalize()?.parent() == Some(stage.canonicalize()?.as_path()),
                "Invalid staging directory"
            );
            fs::remove_file(&copy)?;
            fs::remove_dir(dir)?;
            f.staged_digest = None;
            f.after_disk = f.before_disk;
            r.kept_originals.push(f.source.clone());
            for m in &mut f.maps {
                m.after = m.before;
                m.levels = m.old_levels;
                m.bytes = m.old_bytes;
                m.output = None;
                m.reason = None;
                m.opacity_weighted = false;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn incremental_totals_match_full_refresh_across_overlapping_choices() -> Result<()> {
        let (project, mut report) = merges::tests::fixture();
        for (i, file) in report.files.iter_mut().enumerate() {
            file.copy = Some(file.source.clone());
            file.before_disk = 100;
            file.after_disk = 70 + i as u64 * 17;
        }
        let plan = merges::plan(&project, &report, Default::default(), 0, 0)?;
        let mut choices = Choices::new(&project.items, &plan, &mut report);
        for (files, keep, merge) in [
            (vec![0, 1], true, false),
            (vec![0, 1, 1], true, true),
            (vec![2, 3, 4], false, true),
            (vec![1, 5], false, false),
        ] {
            choices.set(files, keep, merge, &mut report);
            let incremental = serde_json::to_vec(&report)?;
            choices.refresh(&mut report);
            assert_eq!(incremental, serde_json::to_vec(&report)?);
        }
        Ok(())
    }

    #[test]
    fn only_equivalent_files_share_a_merge_decision() -> Result<()> {
        let (project, mut report) = merges::tests::fixture();
        for f in &mut report.files {
            f.copy = Some(f.source.clone());
            f.before_disk = 100;
            f.after_disk = 50;
        }
        let plan = merges::plan(&project, &report, Default::default(), 0, 0)?;
        assert_eq!(plan.rows, [[0, 1], [0, 2]]);
        let mut c = Choices::new(&project.items, &plan, &mut report);
        c.toggle(5, false, &mut report);
        assert_eq!(c.kept, BTreeSet::from([5]));
        c.sync_merges(&mut report);
        assert_eq!(c.kept, BTreeSet::from([1, 5]));
        assert_eq!(report.after_disk, 400);
        assert_eq!(report.linked_disk_after, 200);
        c.toggle(1, true, &mut report);
        assert!(c.kept.is_empty());
        c.toggle(0, true, &mut report);
        assert_eq!(c.kept, BTreeSet::from([0, 2, 4]));
        assert_eq!(report.changed, 3);
        Ok(())
    }
}
