use super::*;
use crate::advanced_duplicates::{self, Kind, merge::Cleanup};
use crate::pack_optimise::{REPORT_FILE, SavedReview};
use std::collections::BTreeSet;

pub(super) fn tools() -> Vec<Value> {
    let path = json!({"type":"string","minLength":1});
    let index = json!({"type":"integer","minimum":0});
    let indices = json!({"type":"array","items":index,"uniqueItems":true,"minItems":1, "description":"Apply only candidates with these remove indices. Omit merge."});
    let limit = json!({"type":"integer","minimum":1,"maximum":500,"default":50});
    let review = json!({"type":"string","pattern":"^[0-9a-f]{64}$","description":"Require the review_id from a previous scan."});
    vec![
        tool(
            "find_duplicates",
            "Group garments by model bytes, exact settings and files, mesh, texture entries or appearance. Similarity is for review only. Filter by zero-based item.",
            true,
            json!({"project":path,"kind":{"type":"string","enum":["models","exact","geometry","similar","entries","visual","rendered"],"default":"models"},
                "item":index,"offset":index,"limit":limit}),
            &["project"],
        ),
        tool(
            "cleanup_duplicates",
            "Preview exact copy removal in an add-on. Optionally restrict to zero-based items. Set combine=true instead to merge compatible variations pack-wide. Supply a new destination to save the revision and impact.",
            false,
            json!({"project":path,"destination":path,"items":{"type":"array","items":index,"uniqueItems":true,"minItems":2},
                "combine":{"type":"boolean","default":false},"review_id":review,"offset":index,"limit":limit}),
            &["project"],
        ),
        tool(
            "optimise_pack",
            "Review Legacy YDD/YTD conversions and merge candidates. Supply a new destination to save the revision and optimisation.json. File and garment indices are zero-based. Merges are opt-in.",
            false,
            json!({"project":path,"destination":path,"review_id":review,"offset":index,"limit":limit,
                "include_maps":{"type":"boolean","description":"Include detailed texture changes per file."},
                "include_impact":{"type":"boolean","description":"Page selected merge ID changes and skipped pairs with reasons."},
                "keep_files":{"description":"Keep originals by file index. Includes linked merge peers.", "type":"array","items":index,"uniqueItems":true,"minItems":1},
                "merge":{"type":"boolean","default":false,"description":"Apply all safe merges. Omit when selecting merge_rows."},
                "merge_rows":indices}),
            &["project"],
        ),
    ]
}

pub(super) fn call(name: &str, args: &Value) -> Result<Value> {
    let (offset, limit) = page_args(args, 50, 500)?;
    let start = usize::try_from(offset)?;
    let end = start.saturating_add(limit as usize);
    let range = |n: usize| start.min(n)..end.min(n);
    let next = |n: usize| (n > end).then_some(end);
    let source = project_file(args["project"].as_str().context("Missing project")?)?;
    let dest = args
        .get("destination")
        .map(|v| {
            v.as_str()
                .filter(|s| !s.trim().is_empty())
                .map(Path::new)
                .context("Choose a new destination")
        })
        .transpose()?;
    let (p, stamp) = if dest.is_some() {
        project::reload(&source)?
    } else {
        (project::open(&source)?, None)
    };
    let verify = |review: &str| -> Result<()> {
        ensure!(
            args.get("review_id").is_none_or(|id| id == review),
            "Review changed. Scan again before applying."
        );
        Ok(())
    };
    let verify_source = || -> Result<()> {
        ensure!(
            project::stamp_matches(&source, &stamp)?,
            "Source project changed during review"
        );
        Ok(())
    };
    let rows = |key: &str| -> Result<Option<Vec<usize>>> {
        let Some(value) = args.get(key) else {
            return Ok(None);
        };
        let mut values: Vec<usize> = serde::Deserialize::deserialize(value)?;
        values.sort_unstable();
        ensure!(
            !values.is_empty() && values.windows(2).all(|v| v[0] != v[1]),
            "Choose distinct {key}"
        );
        Ok(Some(values))
    };
    let result = match name {
        "find_duplicates" => {
            let kind = args
                .get("kind")
                .map_or(Some("models"), Value::as_str)
                .context("Invalid duplicate scan kind")?;
            let item: Option<usize> = args
                .get("item")
                .map(serde::Deserialize::deserialize)
                .transpose()?;
            ensure!(item.is_none_or(|i| i < p.items.len()), "Unknown garment");
            let (mut groups, skipped) = if kind == "models" {
                let (groups, skipped) = audit::cleanup_groups(&p.items)?;
                (
                    groups
                        .into_iter()
                        .map(|rows| (rows, advanced_duplicates::Detail::from(String::new())))
                        .collect::<Vec<_>>(),
                    skipped.len(),
                )
            } else {
                let mode = match kind {
                    "exact" => Kind::Exact,
                    "geometry" => Kind::Geometry,
                    "similar" => Kind::Similar,
                    "entries" => Kind::Entries,
                    "visual" => Kind::Visual,
                    "rendered" => Kind::Rendered,
                    _ => anyhow::bail!("Unknown duplicate scan kind"),
                };
                let review = advanced_duplicates::scan(&p.items, mode)?;
                (review.groups, review.skipped)
            };
            if let Some(i) = item {
                groups.retain(|(items, _)| items.contains(&i));
            }
            let total = groups.len();
            let groups: Vec<_> = groups[range(total)]
                .iter()
                .map(|(items, detail)| {
                    let mut group = json!({"items":items});
                    if !detail.examples.is_empty() {
                        group["examples"] = json!(detail.examples);
                    } else if kind != "models" {
                        group["detail"] = json!(detail.label);
                    }
                    if !detail.variations.is_empty() {
                        group["variations"] = json!(detail.variations);
                    }
                    group
                })
                .collect();
            json!({"kind":kind,"groups":groups,"skipped":skipped,"total":total,"next_offset":next(total)})
        }
        "cleanup_duplicates" => {
            ensure!(p.addon, "Duplicate cleanup requires an add-on project");
            let items = rows("items")?;
            let exact = if args["combine"] == true {
                ensure!(
                    items.is_none(),
                    "Combined cleanup covers the whole project. Omit items."
                );
                None
            } else {
                ensure!(
                    items
                        .as_ref()
                        .is_none_or(|v| v.len() >= 2 && v[v.len() - 1] < p.items.len()),
                    "Choose at least two valid garments"
                );
                Some(audit::exact_in_group(&p.items, items.as_deref())?)
            };
            let review = Cleanup::prepare(&p, Some(&source), 0, 0, exact)?;
            let id = review.review_id(&p)?;
            verify(&id)?;
            let count = review.copies.len();
            let pairs: Vec<_> = review
                .copies
                .iter()
                .skip(start)
                .take(limit as usize)
                .map(|(remove, keep)| json!({"remove":remove,"keep":keep}))
                .collect();
            let sizes = [
                count,
                review.skipped.len(),
                review.changes.len(),
                review.outfits.len(),
            ];
            let export_impact = review.pending.as_ref().is_some_and(|p| p.has_impact());
            let mut result = json!({"review_id":id,"pairs":pairs,"total":count,"export_impact":export_impact,"reserve_blanks":p.keep_ids_on_remove,
                "shifted_ids":review.shifted,"added_textures":review.added,"skipped_count":sizes[1],"skipped":&review.skipped[range(sizes[1])],
                "drawables":&review.changes[range(sizes[2])],"outfits":&review.outfits[range(sizes[3])],
                "next_offset":next(*sizes.iter().max().unwrap())});
            if let Some(dest) = dest {
                let mut pending = review.pending.context("No removable duplicates")?;
                create_directory(dest, |stage| {
                    let mut p = p;
                    let original = std::mem::take(&mut p.items);
                    let revision = project::Project {
                        items: std::mem::take(&mut pending.plan.items),
                        ..p.clone()
                    };
                    p.items = original;
                    project::stage_revision(stage, revision, &source)?;
                    let path = stage.join("pack.vcloth");
                    pending.verify_contents(&p)?;
                    pending
                        .plan
                        .verify_outfits(&p, Some(&path), &project::open(&path)?.items)?;
                    if export_impact {
                        use std::io::Write;
                        let mut impact = std::io::BufWriter::new(std::fs::File::create_new(
                            stage.join("merge-impact.json"),
                        )?);
                        serde_json::to_writer_pretty(
                            &mut impact,
                            &pending.report(&review.changes)?,
                        )?;
                        impact.flush()?;
                    }
                    verify_source()
                })?;
                result["project"] = json!(dest.join("pack.vcloth"));
                result["impact"] = json!(export_impact.then(|| dest.join("merge-impact.json")));
            }
            result
        }
        "optimise_pack" => {
            let selected = rows("merge_rows")?.map(|v| v.into_iter().collect::<BTreeSet<_>>());
            ensure!(
                selected.is_none() || args.get("merge").is_none(),
                "Choose merge or merge_rows"
            );
            let merge = selected.is_some() || args["merge"] == true;
            let review = SavedReview::prepare(
                &p,
                &source,
                rows("keep_files")?.unwrap_or_default(),
                merge,
                selected.as_ref(),
            )?;
            verify(&review.review_id)?;
            let r = &review.report;
            let total = r.files.len();
            let files: Vec<_> = range(total)
                .map(|index| {
                    let f = &r.files[index];
                    let mut file = json!({
                        "index":index,"source":f.source,"changed":f.copy.is_some(),
                        "before_disk":f.before_disk,"after_disk":f.after_disk,"map_count":f.maps.len()
                    });
                    if !f.warnings.is_empty() { file["warnings"]=json!(f.warnings); }
                    if args["include_maps"]==true { file["maps"]=json!(f.maps); }
                    file
                }).collect();
            let candidates = review.candidates.len();
            let pairs: Vec<_> = review.candidates[range(candidates)]
                .iter()
                .map(|&[keep, remove]| {
                    json!({"keep":keep,"remove":remove,
                "selected":review.selected().binary_search_by_key(&remove,|pair|pair[1]).is_ok()})
                })
                .collect();
            let mut result = json!({"review_id":review.review_id,"files":files,"total":total,"changed":r.changed,
                "role_limits":r.role_limits,"before_disk":r.before_disk,"after_disk":r.linked_disk_after,"before_vram":r.before_vram,"after_vram":r.linked_vram_after,
                "duplicate_maps":r.duplicate_maps,"model_warnings":r.model_warnings,"merge_candidates":pairs,"candidate_count":candidates,
                "selected_merges":review.selected().len(),"skipped_merges":r.skipped_merges,"duplicate_check_error":r.duplicate_check_error,
                "unavailable_count":r.unavailable.len(),"unavailable":&r.unavailable[range(r.unavailable.len())],
                "next_offset":next(total.max(candidates).max(r.unavailable.len()))});
            if args["include_impact"] == true {
                let skipped = review.skipped();
                let changes = review.changes();
                result["skipped"] = json!(&skipped[range(skipped.len())]);
                result["changes"] = json!(&changes[range(changes.len())]);
                result["next_offset"] = json!(next(
                    total
                        .max(candidates)
                        .max(r.unavailable.len())
                        .max(skipped.len())
                        .max(changes.len())
                ));
            }
            if let Some(dest) = dest {
                create_directory(dest, |stage| {
                    review.write(p, &source, stage)?;
                    verify_source()
                })?;
                result["project"] = json!(dest.join("pack.vcloth"));
                result["report"] = json!(dest.join(REPORT_FILE));
            }
            result
        }
        _ => anyhow::bail!("Unknown duplicate tool"),
    };
    text_content(&result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, path::PathBuf};

    fn fixture(root: &Path, count: u32) -> Result<PathBuf> {
        let source = root.join("source.vcloth");
        let model = root.join("shirt.ydd");
        let mut rig = zip::ZipArchive::new(std::io::Cursor::new(crate::FREEMODE_ZIP))?;
        std::io::copy(
            &mut rig.by_name("mp_m_freemode_01/jbib_000_u.ydd")?,
            &mut fs::File::create(&model)?,
        )?;
        let texture = root.join("shirt.ytd");
        crate::texture::dictionary_fixture(&texture, false, 32u32.to_le_bytes(), 32, 400)?;
        let items = (0..count)
            .map(|index| pack::Item {
                index,
                model: model.display().to_string(),
                textures: vec![texture.display().to_string()],
                gender: "male".into(),
                slot: "jbib".into(),
                suffix: "u".into(),
                ..Default::default()
            })
            .collect();
        project::save(
            &source,
            &project::Project {
                items,
                addon: true,
                ..Default::default()
            },
        )?;
        Ok(source)
    }

    fn run(name: &str, project: &Path, mut args: Value) -> Result<Value> {
        args["project"] = json!(project);
        let result = super::super::call(&json!({"name":name,"arguments":args}))?;
        Ok(serde_json::from_str(
            result["text"].as_str().context("No text result")?,
        )?)
    }

    #[test]
    fn scans_and_exact_cleanup_preserve_original() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let source = fixture(dir.path(), 3)?;
        let original = fs::read(&source)?;
        for kind in [
            "models", "exact", "geometry", "similar", "entries", "visual", "rendered",
        ] {
            let scan = run(
                "find_duplicates",
                &source,
                json!({"kind":kind,"item":1,"limit":1}),
            )?;
            if kind == "similar" {
                assert_eq!(scan["total"], 0, "Similar excludes identical geometry");
            } else {
                assert_eq!(
                    scan["groups"][0]["items"],
                    json!([0, 1, 2]),
                    "{kind} {scan}"
                );
            }
            if matches!(kind, "entries" | "visual") {
                assert!(scan["groups"][0]["examples"][0]["entry"].is_u64());
            }
            if kind == "rendered" {
                assert_eq!(scan["groups"][0]["variations"], json!([0, 0, 0]));
            }
        }
        let empty = run("find_duplicates", &source, json!({"offset":u64::MAX}))?;
        assert_eq!(empty["groups"], json!([]));
        assert!(empty["next_offset"].is_null());
        let preview = run("cleanup_duplicates", &source, json!({"limit":1}))?;
        assert_eq!(preview["next_offset"], 1);
        assert_eq!(preview["total"], 2);
        let output = dir.path().join("clean");
        let applied = run(
            "cleanup_duplicates",
            &source,
            json!({"items":[2,1],"destination":output}),
        )?;
        assert_eq!(applied["pairs"], json!([{"keep":1,"remove":2}]));
        let saved = project::open(&output.join("pack.vcloth"))?;
        assert_eq!(saved.items.len(), 2);
        assert!(output.join("merge-impact.json").is_file());
        assert_eq!(fs::read(&source)?, original);
        assert!(run("cleanup_duplicates", &source, json!({"destination":output})).is_err());
        let combined = dir.path().join("combined");
        let r = run(
            "cleanup_duplicates",
            &source,
            json!({"combine":true,"destination":combined}),
        )?;
        assert_eq!(r["total"], 2);
        assert_eq!(project::open(&combined.join("pack.vcloth"))?.items.len(), 1);
        Ok(())
    }

    #[test]
    fn excluded_duplicates_can_be_cleaned_without_a_migration_report() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let source = fixture(dir.path(), 3)?;
        let mut p = project::open(&source)?;
        p.remove_from_build_tags.push("archive".into());
        for row in &mut p.items[..2] {
            row.tags.push("archive".into());
        }
        let filtered = dir.path().join("filtered.vcloth");
        project::save(&filtered, &p)?;
        let preview = run("cleanup_duplicates", &filtered, json!({}))?;
        assert_eq!(preview["pairs"], json!([{"keep":0,"remove":1}]));
        assert_eq!(preview["export_impact"], false);
        let output = dir.path().join("clean");
        let result = run(
            "cleanup_duplicates",
            &filtered,
            json!({"destination":output,"review_id":preview["review_id"]}),
        )?;
        assert_eq!(result.get("impact"), Some(&Value::Null));
        assert!(!output.join("merge-impact.json").exists());
        let cleaned = project::open(&output.join("pack.vcloth"))?;
        assert_eq!(cleaned.items.len(), 2);
        assert_eq!(cleaned.fivem_build_plan()?.0.items.len(), 1);
        Ok(())
    }

    #[test]
    fn pack_choices_and_merged_revision_reuse_preview_indices() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let source = fixture(dir.path(), 3)?;
        let original = project::open(&source)?;
        let texture = fs::read(&original.items[0].textures[0])?;
        let preview = run(
            "optimise_pack",
            &source,
            json!({"limit":1,"include_impact":true}),
        )?;
        assert_eq!(preview["skipped"][0]["reason"], "Kept by user");
        assert_eq!(preview["next_offset"], 1);
        assert_eq!(preview["candidate_count"], 2, "{preview}");
        assert_eq!(preview["selected_merges"], 0);
        let full = run(
            "optimise_pack",
            &source,
            json!({"merge":true,"include_maps":true,"review_id":preview["review_id"]}),
        )?;
        assert_eq!(full["selected_merges"], 2);
        let changed = full["files"]
            .as_array()
            .unwrap()
            .iter()
            .find(|file| {
                file["changed"] == true && file["source"].as_str().unwrap().ends_with(".ytd")
            })
            .context("Expected a texture conversion")?;
        assert!(changed["maps"].is_array());
        let kept = run(
            "optimise_pack",
            &source,
            json!({"keep_files":[changed["index"]]}),
        )?;
        assert!(kept["changed"].as_u64() < full["changed"].as_u64());
        let output = dir.path().join("optimised");
        let saved = run(
            "optimise_pack",
            &source,
            json!({"destination":output,"merge_rows":[2],"review_id":full["review_id"]}),
        )?;
        assert_eq!(saved["selected_merges"], 1);
        let project = project::open(&output.join("pack.vcloth"))?;
        assert_eq!(project.items.len(), 2);
        let report: Value = serde_json::from_slice(&fs::read(output.join(REPORT_FILE))?)?;
        assert_eq!(report["merged_rows"], json!([[1, 3]]));
        for file in report["files"].as_array().unwrap() {
            if let Some(copy) = file["copy"].as_str() {
                assert!(output.join(copy).is_file());
            }
        }
        assert_eq!(fs::read(&original.items[0].textures[0])?, texture);
        assert_ne!(fs::read(&project.items[0].textures[0])?, texture);
        Ok(())
    }

    #[test]
    fn managed_revisions_preserve_reserved_ids_and_saved_outfits() -> Result<()> {
        use crate::outfit;
        let dir = tempfile::tempdir()?;
        let source = fixture(dir.path(), 2)?;
        let mut p = project::open(&source)?;
        p.keep_ids_on_remove = true;
        let stable = dir.path().join("stable.vcloth");
        project::save(&stable, &p)?;
        let dest = dir.path().join("reserved");
        let preview = run("cleanup_duplicates", &stable, json!({}))?;
        assert_eq!(preview["reserve_blanks"], true);
        run(
            "cleanup_duplicates",
            &stable,
            json!({"destination":dest,"review_id":preview["review_id"]}),
        )?;
        let saved = project::open(&dest.join("pack.vcloth"))?;
        assert!(saved.items[1].reserved_drawable);
        assert!(Path::new(&saved.items[1].model).is_file());

        p.items.truncate(1);
        let single = dir.path().join("single.vcloth");
        project::save(&single, &p)?;
        outfit::library::directory(&single)?;
        let look = outfit::library::path(&single, "Test")?;
        outfit::save_new(
            &look,
            &p.items,
            &outfit::Scene {
                camera: [0., 0., 1.],
                ..Default::default()
            },
        )?;
        let optimised = dir.path().join("looks");
        run("optimise_pack", &single, json!({"destination":optimised}))?;
        let file = optimised.join("pack.vcloth");
        let copied = outfit::library::path(&file, "Test")?;
        assert_eq!(fs::read(&copied)?, fs::read(&look)?);
        assert_eq!(
            outfit::load(&copied, &project::open(&file)?.items)?
                .scene
                .index,
            0
        );
        Ok(())
    }

    #[test]
    fn invalid_or_stale_decisions_leave_no_output() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let source = fixture(dir.path(), 2)?;
        let output = dir.path().join("invalid");
        for bad in [
            json!({"item":2}),
            json!({"kind":"random"}),
            json!({"limit":0}),
        ] {
            assert!(run("find_duplicates", &source, bad).is_err());
        }
        for bad in [
            json!({"combine":true,"items":[0,1]}),
            json!({"items":[1,1]}),
            json!({"items":[0,2]}),
        ] {
            assert!(run("cleanup_duplicates", &source, bad).is_err());
        }
        for bad in [
            json!({"merge_rows":[0]}),
            json!({"merge_rows":[1],"merge":false}),
            json!({"keep_files":[999]}),
            json!({"merge":"true"}),
        ] {
            assert!(run("optimise_pack", &source, bad).is_err());
        }
        let cleanup = run("cleanup_duplicates", &source, json!({}))?;
        let pack = run("optimise_pack", &source, json!({}))?;
        let mut p = project::open(&source)?;
        p.items[1].tags.push("changed".into());
        let changed = dir.path().join("edited.vcloth");
        project::save(&changed, &p)?;
        for (name, preview) in [("cleanup_duplicates", cleanup), ("optimise_pack", pack)] {
            assert!(
                run(
                    name,
                    &changed,
                    json!({"review_id":preview["review_id"],"destination":output})
                )
                .unwrap_err()
                .to_string()
                .contains("Review changed")
            );
            assert!(!output.exists());
        }
        Ok(())
    }
}
