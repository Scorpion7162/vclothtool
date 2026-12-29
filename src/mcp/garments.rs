use super::*;
use crate::{catalog::LabelDraft, progress};
use serde::Deserialize;
use std::collections::BTreeSet;

const MAX_STEPS: usize = 128;

pub(super) fn tools() -> Vec<Value> {
    let path = json!({"type":"string","minLength":1});
    let rows = json!({"type":"array","minItems":1,"uniqueItems":true,"items":{"type":"integer","minimum":0}});
    let mut edit = edit_tool()["inputSchema"].take();
    let fields = edit["properties"].as_object_mut().unwrap();
    fields.remove("project");
    fields.remove("destination");
    edit["required"] = json!(["item"]);
    edit["minProperties"] = json!(2);
    edit["description"] = json!("Use edit_project fields without project or destination.");
    let mut bulk = bulk::edit_schema();
    bulk["description"] = json!("Use bulk_edit_project fields without project or destination.");
    // Keep constraints but avoid repeating both tools' field descriptions in tools/list.
    for schema in [&mut edit, &mut bulk] {
        for field in schema["properties"].as_object_mut().unwrap().values_mut() {
            field.as_object_mut().unwrap().remove("description");
        }
    }
    vec![
        tool(
            "garment_options",
            "Look up a slot's sound presets, fitting and first-person controls, shop stores and drawable flag masks for bulk_edit_project and edit_project.",
            true,
            json!({"slot":{"type":"string","enum":pack::SLOTS}}),
            &["slot"],
        ),
        tool(
            "edit_garments",
            "Apply ordered steps to current zero-based rows in one new managed revision. Omit destination to preview. Each step has one key. Duplicate appends in supplied order without shop IDs or switch links. Remove honours keep_ids_on_remove. Reorder lists every row in desired order. Renumber resets source IDs by gender and slot.",
            false,
            json!({
                "project":path, "destination":path,
                "steps":{"type":"array","minItems":1,"maxItems":MAX_STEPS,"items":{
                    "type":"object","minProperties":1,"maxProperties":1,"additionalProperties":false,
                    "properties":{
                        "bulk":bulk, "edit":edit,
                        "duplicate":rows, "remove":rows, "reorder":rows,
                        "renumber":{"type":"boolean","enum":[true]},
                        "rename":{
                            "type":"object","additionalProperties":false,"required":["items"],
                            "oneOf":[{"required":["name"]},{"required":["prefix"]},{"required":["clear"]}],
                            "dependentRequired":{"exclude":["prefix"]},
                            "description":"Set a catalog name, number a prefix in supplied order (001 onward), or clear one language. Excluded row IDs keep their old labels and consume numbers.",
                            "properties":{
                                "items":rows,"language":{"type":"string","minLength":2,"maxLength":16,"default":"en"},
                                "name":path,"prefix":path,"clear":{"type":"boolean","enum":[true]},"exclude":rows
                            }
                        }
                    }
                }}
            }),
            &["project", "steps"],
        ),
    ]
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Step {
    Bulk(Box<bulk::Batch>),
    Edit(Box<Edit>),
    Duplicate(Vec<usize>),
    Remove(Vec<usize>),
    Reorder(Vec<usize>),
    Renumber(bool),
    Rename(Rename),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Rename {
    items: Vec<usize>,
    language: Option<String>,
    name: Option<String>,
    prefix: Option<String>,
    #[serde(default)]
    clear: bool,
    exclude: Option<Vec<usize>>,
}

fn selection(rows: &[usize], len: usize) -> Result<BTreeSet<usize>> {
    let mut selected = BTreeSet::new();
    ensure!(!rows.is_empty(), "Select at least one garment");
    for &row in rows {
        ensure!(row < len, "Unknown garment row {row}");
        ensure!(selected.insert(row), "Repeated garment row {row}");
    }
    Ok(selected)
}

fn rename(items: &mut [pack::Item], edit: Rename) -> Result<Value> {
    let selected = selection(&edit.items, items.len())?;
    ensure!(
        usize::from(edit.name.is_some())
            + usize::from(edit.prefix.is_some())
            + usize::from(edit.clear)
            == 1,
        "Choose one of name, prefix or clear"
    );
    let excluded = if let Some(rows) = edit.exclude {
        let skipped = selection(&rows, items.len())?;
        ensure!(
            edit.prefix.is_some() && skipped.is_subset(&selected) && skipped != selected,
            "Exclude only a proper subset of numbered rows"
        );
        skipped
    } else {
        BTreeSet::new()
    };
    let mut draft = LabelDraft::new(&Default::default());
    if let Some(language) = edit.language {
        draft.language = language;
    }
    let numbered = edit.prefix.is_some();
    draft.value = edit.prefix.or(edit.name).unwrap_or_default();
    if numbered {
        draft.validate_series(edit.items.len())?;
    }
    let mut changed = 0;
    let mut examples = Vec::new();
    for (offset, row) in edit.items.into_iter().enumerate() {
        progress::checkpoint()?;
        if excluded.contains(&row) {
            continue;
        }
        let labels = &mut items[row].labels;
        let before = labels.get(&draft.language);
        if numbered {
            let next = draft.numbered_name(offset + 1);
            if before == Some(&next) {
                continue;
            }
            labels.insert(draft.language.clone(), next);
        } else {
            let next = draft
                .updated(labels, edit.clear)
                .with_context(|| format!("Garment {row}"))?;
            if *labels == next {
                continue;
            }
            *labels = next;
        }
        changed += 1;
        if examples.len() < 3 {
            examples.push(json!({"item":row,"name":labels.get(&draft.language)}));
        }
    }
    Ok(json!({"changed":changed,"language":draft.language,"examples":examples}))
}

fn step(
    p: &mut project::Project,
    args: &Value,
    scratch: &mut Vec<tempfile::TempDir>,
) -> Result<Value> {
    let len = p.items.len();
    match Step::deserialize(args)? {
        Step::Edit(edit) => Ok(json!({"item":apply_edit(p, *edit, scratch)?})),
        Step::Bulk(batch) => bulk::apply(
            p,
            *batch,
            args["bulk"]
                .as_object()
                .context("Expected bulk edits")?
                .len(),
            scratch,
        ),
        Step::Rename(edit) => rename(&mut p.items, edit),
        Step::Renumber(enabled) => {
            ensure!(enabled, "Use renumber: true");
            Ok(json!({"changed":crate::bulk::renumber(&mut p.items)}))
        }
        Step::Duplicate(rows) => {
            selection(&rows, len)?;
            let indices = slots::append_indices(&p.items, &rows)?;
            for (&source, index) in rows.iter().zip(indices) {
                progress::checkpoint()?;
                p.items
                    .push(crate::bulk::duplicate_at(&p.items[source], index));
            }
            Ok(json!({"first_added":len,"added":rows.len()}))
        }
        Step::Reorder(rows) => {
            ensure!(
                rows.len() == len,
                "List every garment once in desired order"
            );
            selection(&rows, len)?;
            let mut order = vec![0; len];
            let mut changed = 0;
            for (new, old) in rows.into_iter().enumerate() {
                order[old] = new;
                changed += usize::from(old != new);
            }
            crate::bulk::apply_order(&mut p.items, order);
            Ok(json!({"changed":changed}))
        }
        Step::Remove(rows) => {
            let selected = selection(&rows, len)?;
            if p.keep_ids_on_remove {
                let dir = tempfile::tempdir()?;
                let reserved = crate::bulk::clear_drawables(&mut p.items, &selected, dir.path())?;
                scratch.push(dir);
                return Ok(json!({"reserved":reserved,"removed":0}));
            }
            let mut report = json!({"removed":rows.len(),"reserved":0});
            if rows.len() == 1 {
                report["impact"] = json!(pack::impact::removal(&p.items, p.addon, rows[0])?);
            }
            pack::remove_conditional_items(&mut p.items, &selected);
            pack::conditional_switches(&p.items)?;
            Ok(report)
        }
    }
}

pub(super) fn call(name: &str, args: &Value) -> Result<Value> {
    if name == "garment_options" {
        let slot = args["slot"].as_str().context("Expected slot")?;
        ensure!(pack::SLOTS.contains(&slot), "Unknown slot");
        let item = pack::Item {
            slot: slot.into(),
            ..Default::default()
        };
        let prop = slot.starts_with("p_");
        let fitting = crate::bulk::Fitting::read(&item).ok().map(|fit| match fit {
            crate::bulk::Fitting::HeelHeight(_) => "heel_height",
            crate::bulk::Fitting::HairScale(_) => "hair_scale",
            crate::bulk::Fitting::HideHair(_) => "hide_hair",
        });
        return text_content(&json!({
            "slot":slot, "name":crate::slot_name(slot), "prop":prop,
            "sounds":pack::audio::presets(slot), "supports_secondary_sound":!prop,
            "fitting":fitting, "supports_equip_effects":item.supports_equip_effects(),
            "supports_lens":item.supports_first_person_timecycle(),
            "supports_first_person_mask":item.supports_first_person_mask(),
            "flag_masks":pack::flags::options().iter().copied().collect::<std::collections::BTreeMap<_,_>>(),
            "default_flags":pack::flags::usual(slot,0),
            "stores":pack::shop::STORES.into_iter().collect::<std::collections::BTreeMap<_,_>>()
        }));
    }
    let steps = args["steps"].as_array().context("Expected garment steps")?;
    let count = steps.len();
    ensure!(
        (1..=MAX_STEPS).contains(&count),
        "Supply 1 to {MAX_STEPS} steps"
    );
    let source = project_file(args["project"].as_str().context("Expected project")?)?;
    let destination = args["destination"].as_str().map(Path::new);
    let mut p = project::open(&source)?;
    let before = p.items.len();
    let mut scratch = Vec::new();
    let mut reports = Vec::new();
    for (index, args) in steps.iter().enumerate() {
        progress::checkpoint()?;
        progress::report(format_args!(
            "Editing garments, step {} of {count}",
            index + 1
        ));
        reports.push(step(&mut p, args, &mut scratch).with_context(|| format!("steps[{index}]"))?);
    }
    let mut report = json!({"before":before,"after":p.items.len(),"preview":destination.is_none()});
    report["steps"] = Value::Array(reports);
    if let Some(dest) = destination {
        progress::checkpoint()?;
        create_directory(dest, |stage| project::stage_revision(stage, p, &source))?;
        report["project"] = json!(dest.join("pack.vcloth"));
    }
    text_content(&report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preview::legacy_mesh::synth::build_synthetic_ydd;
    use std::{fs, path::PathBuf};

    fn fixture(root: &Path, keep: bool) -> Result<PathBuf> {
        let model = root.join("model.ydd");
        let texture = root.join("a.ytd");
        let points = vec![[0., 0., 0.], [0., 1., 0.], [1., 0., 0.]];
        let lod = (0, points, vec![[0., 0., 1.]; 3], vec![[0, 1, 2]], 1);
        fs::write(&model, build_synthetic_ydd(&[lod], Default::default()))?;
        fs::write(&texture, b"test")?;
        let mut items = ["feet", "feet", "jbib"].map(|slot| pack::Item {
            model: model.display().to_string(),
            textures: vec![texture.display().to_string()],
            slot: slot.into(),
            suffix: "u".into(),
            gender: "female".into(),
            ..Default::default()
        });
        items[1].index = 4;
        items[2].alternates.push(model.display().to_string());
        items[0].set_heel_height(Some(0.5))?;
        items[0].set_shop_price(0, 120)?;
        items[0].set_store(0, "CLO_SHOP_HIGH")?;
        items[0].set_restrictions(0, &["SUMMER".into()])?;
        pack::set_conditional_switch(&mut items, 0, 2, 1, true)?;
        let source = root.join("source.vcloth");
        project::save(
            &source,
            &project::Project {
                items: items.into(),
                addon: true,
                keep_ids_on_remove: keep,
                ..Default::default()
            },
        )?;
        Ok(source)
    }

    fn run(args: &Value) -> Result<Value> {
        let content = super::super::call(&json!({"name":"edit_garments","arguments":args}))?;
        Ok(serde_json::from_str(
            content["text"].as_str().context("Missing JSON")?,
        )?)
    }

    #[test]
    fn options_match_supported_garment_controls() -> Result<()> {
        let options = |slot: &str| -> Result<Value> {
            let result =
                super::super::call(&json!({"name":"garment_options","arguments":{"slot":slot}}))?;
            Ok(serde_json::from_str(result["text"].as_str().unwrap())?)
        };
        let feet = options("feet")?;
        assert_eq!(feet["fitting"], "heel_height");
        assert_eq!(feet["stores"]["High"], "CLO_SHOP_HIGH");
        assert!(
            feet["sounds"]
                .as_array()
                .unwrap()
                .contains(&json!("shoe_heels"))
        );
        let hat = options("p_head")?;
        assert_eq!(hat["flag_masks"]["Motorcycle helmet"], 4096);
        assert_eq!(hat["default_flags"], 65569);
        assert_eq!(hat["supports_secondary_sound"], false);
        assert_eq!(hat["supports_first_person_mask"], true);
        assert!(options("unknown").is_err());
        Ok(())
    }

    #[test]
    fn ordered_steps_preview_and_commit_to_one_revision() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let source = fixture(dir.path(), false)?;
        let original = fs::read(&source)?;
        let dest = dir.path().join("edited");
        let mut args = json!({"project":source,"steps":[
            {"duplicate":[0,1]},
            {"bulk":{"items":[1],"copy_shop":{"item":0,"texture":0},"copy_fitting":0}},
            {"rename":{"items":[4,3,1],"prefix":"Boot","exclude":[3]}},
            {"rename":{"items":[1],"language":"fr","name":"Botte"}},
            {"remove":[0]},
            {"reorder":[2,1,3,0]},
            {"renumber":true},
            {"bulk":{"items":[2,3],"group":"Formal","set_flags":512,"sound":"shoe_heels"}},
            {"bulk":{"items":[2],"reset_behavior":true}}
        ]});
        let preview = run(&args)?;
        assert_eq!(preview["preview"], true);
        assert_eq!(preview["before"], 3);
        assert_eq!(preview["after"], 4);
        assert_eq!(preview["steps"][0]["first_added"], 3);
        assert_eq!(preview["steps"][2]["changed"], 2);
        assert!(
            preview["steps"][4]["impact"]
                .as_str()
                .unwrap()
                .contains("Conditional switches removed")
        );
        assert!(!dest.exists());
        args["destination"] = json!(dest);
        let result = run(&args)?;
        assert_eq!(result["steps"], preview["steps"]);
        assert_eq!(result["preview"], false);
        assert!(run(&args).is_err());
        let saved = project::open(&dest.join("pack.vcloth"))?;
        let rows = &saved.items;
        assert_eq!(
            rows.iter().map(|i| i.index).collect::<Vec<_>>(),
            [0, 0, 1, 2]
        );
        assert!(pack::conditional_switches(rows)?.is_empty());
        assert!(rows[0].shop_entries.is_empty() && rows[0].labels.is_empty());
        assert_eq!(rows[1].slot, "jbib");
        assert_eq!(rows[2].labels["en"], "Boot 001");
        assert_eq!(rows[3].labels["en"], "Boot 003");
        assert_eq!(rows[3].labels["fr"], "Botte");
        assert_eq!(rows[3].source_group, "Formal");
        assert_eq!(rows[3].behavior.flags, 512);
        assert_eq!(rows[2].behavior, Default::default());
        assert_eq!(rows[3].shop_price(0), Some(120));
        assert_eq!(rows[3].store_label(0).as_deref(), Some("High"));
        assert_eq!(rows[3].restrictions(0)?, ["SUMMER"]);
        assert_eq!(rows[3].heel_height(), Some(0.5));
        let revised = dir.path().join("revised");
        run(&json!({"project":dest,"destination":revised,"steps":[
            {"rename":{"items":[3],"clear":true}},{"remove":[2,0]}
        ]}))?;
        let revised = project::open(&revised.join("pack.vcloth"))?;
        assert_eq!(revised.items.len(), 2);
        assert_eq!(revised.items[1].labels.len(), 1);
        assert_eq!(revised.items[1].labels["fr"], "Botte");
        assert_eq!(fs::read(source)?, original);
        Ok(())
    }

    #[test]
    fn reservations_and_bulk_copies_survive_scratch_cleanup() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let source = fixture(dir.path(), true)?;
        let copied = dir.path().join("copied");
        bulk::run(&json!({"project":source,"destination":copied,"items":[1],
            "copy_shop":{"item":0,"texture":0},"copy_fitting":0
        }))?;
        let dest = dir.path().join("reserved");
        let report = run(&json!({"project":copied,"destination":dest,"steps":[
            {"remove":[0,2]},{"bulk":{"items":[1],"move_to":0}}
        ]}))?;
        assert_eq!(report["steps"][0]["reserved"], 2);
        let saved = project::open(&dest.join("pack.vcloth"))?;
        assert_eq!(saved.items.len(), 3);
        assert_eq!(saved.items[0].shop_price(0), Some(120));
        assert_eq!(saved.items[0].heel_height(), Some(0.5));
        for row in &saved.items[1..] {
            assert!(row.reserved_drawable && row.textures.is_empty());
            assert!(Path::new(&row.model).is_file());
        }
        Ok(())
    }

    #[test]
    fn single_item_steps_reuse_generated_variations_and_preserve_nulls() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let source = fixture(dir.path(), false)?;
        let dest = dir.path().join("changes");
        let png = dir.path().join("red.png");
        let base = dir.path().join("base.ytd");
        image::RgbaImage::from_pixel(16, 16, image::Rgba([240, 0, 0, 255])).save(&png)?;
        crate::texture::write_clothing_ytd(&png, "diffuse", &base)?;
        run(&json!({"project":source,"destination":dest,"steps":[
            {"edit":{"item":2,"first_person_alt":0,"replace_texture":{"index":0,"path":base}}},
            {"edit":{"item":2,"attach_texture":png}},
            {"edit":{"item":2,"replace_texture":{"index":1,"path":png}}},
            {"edit":{"item":2,"texture_label":{"texture":1,"name":"Ruby"},"move_to":0}}
        ]}))?;
        let saved = project::open(&dest.join("pack.vcloth"))?;
        let first = &saved.items[0];
        assert_eq!(first.first_person_alt, Some(0));
        assert_eq!(first.texture_label(1), Some("Ruby"));
        assert_eq!(
            crate::texture::TextureEditor::entries(Path::new(&first.textures[1]))?,
            ["diffuse"]
        );
        let reset = dir.path().join("reset");
        run(&json!({"project":dest,"destination":reset,"steps":[
            {"edit":{"item":0,"first_person_alt":null}}
        ]}))?;
        assert_eq!(
            project::open(&reset.join("pack.vcloth"))?.items[0].first_person_alt,
            None
        );
        Ok(())
    }

    #[test]
    fn cancelled_batch_and_multiple_removals_preserve_original_links() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let source = fixture(dir.path(), false)?;
        let dest = dir.path().join("removed");
        let args = json!({"project":source,"destination":dest,"steps":[{"remove":[2,1]}]});
        let token = progress::Cancellation::default();
        token.cancel();
        let error = progress::with_cancellation(Some(token), || run(&args)).unwrap_err();
        assert!(format!("{error:#}").contains("Cancelled"));
        assert!(!dest.exists());
        run(&args)?;
        let saved = project::open(&dest.join("pack.vcloth"))?;
        assert_eq!(saved.items.len(), 1);
        assert!(
            !saved.items[0]
                .tags
                .iter()
                .any(|tag| tag.starts_with("conditional-"))
        );
        assert_eq!(
            pack::conditional_switches(&project::open(&source)?.items)?.len(),
            1
        );
        Ok(())
    }

    #[test]
    fn invalid_steps_discard_prior_edits() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let source = fixture(dir.path(), false)?;
        let dest = dir.path().join("invalid");
        let before = fs::read(&source)?;
        for bad in [
            json!({"remove":[2,2]}),
            json!({"duplicate":[4]}),
            json!({"reorder":[0,1,2]}),
            json!({"reorder":[0,1,2,2]}),
            json!({"renumber":false}),
            json!({"edit":{"item":1,"first_person_alt":1}}),
            json!({"edit":{"item":1,"tags":["valid","bad\ntag"]}}),
            json!({"edit":{"item":1,"tags":["summer"," SUMMER "]}}),
            json!({"edit":{"item":1,"tags":["conditional-id:fake"]}}),
            json!({"edit":{"item":1,"destination":dest,"tags":[]}}),
            json!({"edit":{"item":1,"shader_alternate":0}}),
            json!({"remove":[0],"duplicate":[1]}),
            json!({"rename":{"items":[1],"name":"a","prefix":"b"}}),
            json!({"rename":{"items":[1],"language":"XX","name":"x"}}),
            json!({"rename":{"items":[1],"clear":true}}),
            json!({"rename":{"items":[1],"prefix":"Boot","exclude":[1]}}),
            json!({"rename":{"items":[1],"prefix":"é".repeat(512)}}),
            json!({"bulk":{"items":[3],"copy_shop":{"item":0,"texture":2}}}),
            json!({"bulk":{"items":[1],"copy_shop":{"item":0,"texture":0},"shop":{"price":5}}}),
            json!({"bulk":{"items":[1],"copy_fitting":0,"fitting":{"heel_height":null}}}),
            json!({"bulk":{"items":[2],"copy_fitting":0}}),
            json!({"bulk":{"items":[1],"set_flags":16,"reset_behavior":true}}),
            json!({"bulk":{"items":[1],"move_to":0,"group":"both"}}),
            json!({"bulk":{"items":[1],"add_tags":["oops"],"destination":dest}}),
        ] {
            let args = json!({"project":source,"destination":dest,"steps":[{"duplicate":[0]},bad]});
            assert!(run(&args).is_err(), "{args}");
            assert!(!dest.exists());
        }
        for steps in [vec![], vec![json!({"renumber":true}); MAX_STEPS + 1]] {
            assert!(run(&json!({"project":source,"steps":steps})).is_err());
        }
        let invalid = json!({"project":source,"destination":dest,"item":0,"tags":["bad\0tag"]});
        assert!(super::super::call(&json!({"name":"edit_project","arguments":invalid})).is_err());
        assert!(!dest.exists());
        assert_eq!(fs::read(source)?, before);
        Ok(())
    }
}
