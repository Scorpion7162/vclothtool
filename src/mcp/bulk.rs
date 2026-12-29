use super::{create_directory, project_file};
use crate::{
    bulk::{BehaviorEdit, Operation, edit_batch_with_behavior},
    project,
};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{collections::BTreeSet, path::PathBuf};

pub(super) fn schema() -> Value {
    let mut schema = edit_schema();
    schema["required"] = json!(["project", "destination", "items"]);
    for field in ["project", "destination"] {
        schema["properties"][field] = json!({"type":"string","minLength":1});
    }
    schema
}

pub(super) fn edit_schema() -> Value {
    let text = json!({"type":"string","minLength":1});
    let effect = json!({"type":"object","additionalProperties":false,"required":["name","intensity","duration","delay"],"properties":{"name":{"type":"string","minLength":1},"intensity":{"type":"number"},"duration":{"type":"number"},"delay":{"type":"number"}}});
    let tags = json!({"type":"array","items":text});
    json!({
        "type":"object","additionalProperties":false,
        "required":["items"],"minProperties":2,
        "properties":{
            "mask_edit":{"type":"string","enum":["model","offset","both","clear"],"description":"Use alone with mask_source except clear. Model keeps existing offsets."},
            "mask_source":{"type":"integer","minimum":0,"description":"Zero-based source garment for mask_edit."},
            "shared_ytd_folder":{"type":"string","minLength":1,"description":"Attach unique matching YTDs to untextured garments. Use alone."},
            "move_to":{"type":"integer","minimum":0,"description":"Move selected garments together to this zero-based start in original project order. Use alone."},
            "items":{"type":"array","minItems":1,"uniqueItems":true,"items":{"type":"integer","minimum":0}},
            "remove_tags":tags,"add_tags":tags,"group":text,"flip_gender":{"type":"boolean"},"split_overflow":{"type":"boolean"},
            "collection":{"type":"string","maxLength":48,"pattern":"^[a-zA-Z0-9_-]*$","description":"Assign the selected garments to a collection, or clear with an empty string."},
            "slot":{"type":"string","enum":crate::pack::SLOTS},
            "copy_shop":{"type":"object","additionalProperties":false,"required":["item","texture"],"properties":{"item":{"type":"integer","minimum":0},"texture":{"type":"integer","minimum":0}},"description":"Copy price, store and restrictions from a filled variation. Omit shop."},
            "copy_fitting":{"type":"integer","minimum":0,"description":"Copy the fitting setting from this row to matching slots. Omit fitting."},
            "shop":{"type":"object","minProperties":1,"additionalProperties":false,"description":"Apply supplied fields to every non-reserved texture on selected garments.","properties":{"price":{"type":"integer","minimum":0,"maximum":2147483647},"store":{"type":"string","enum":crate::pack::shop::STORES.map(|s|s.1)},"restrictions":{"type":"array","items":{"type":"string","pattern":"^[A-Za-z0-9_]{1,64}$"},"uniqueItems":true}}},
            "secondary_sound":{"type":"string","minLength":1,"description":"Second component sound preset. Use none to clear. Props have no secondary sound."},
            "sound":{"type":"string","minLength":1,"description":"Sound preset valid for every chosen slot. See garment_options. Use none to clear."},
            "reset_behavior":{"type":"boolean","enum":[true],"description":"Reset sound, drawable flags and prop rendering to empty values. Use alone."},
            "reviewed_options":{"type":"boolean","description":"Mark imported Durty switches reviewed (true) or reopen review (false). Every selected garment must have imported options."},
            "equip_effects":{"type":"object","additionalProperties":false,"properties":{"put_on":effect,"take_off":effect},"description":"Custom first-person equip effects; enables equip blink. Cannot combine with equip_blink."},
            "equip_blink":{"type":"boolean","description":"First-person equip and remove blink for hats, glasses, masks, legs and undershirts."},
            "usual_flags":{"type":"boolean","description":"Apply GTA defaults to hats, bags and heads. Other slots and reserved rows stay unchanged. Omit set_flags and clear_flags."},
            "set_flags":{"type":"integer","minimum":0,"maximum":2097151,"description":"Drawable flag bits to enable, preserving all other bits."},
            "clear_flags":{"type":"integer","minimum":0,"maximum":2097151,"description":"Drawable flag bits to disable. Must not overlap set_flags."},
            "fitting":{"type":"object","minProperties":1,"maxProperties":1,"additionalProperties":false,"description":"One fitting setting for matching slots. Null clears a numeric setting.","properties":{
                "heel_height":{"type":["number","null"],"minimum":-3,"maximum":3},
                "hair_scale":{"type":["number","null"],"minimum":-1,"maximum":1},
                "hide_hair":{"type":"boolean"}
            }},
            "prop_render":{"type":"integer","enum":[0,1,2],"description":"Props only. 0 alpha, 1 decal, 2 cutout."}
        }
    })
}

#[derive(serde::Deserialize)]
struct Request {
    project: String,
    destination: PathBuf,
    #[serde(flatten)]
    batch: Batch,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct ShopSource {
    item: usize,
    texture: usize,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Batch {
    items: Vec<usize>,
    mask_edit: Option<crate::pack::MaskEdit>,
    mask_source: Option<usize>,
    shared_ytd_folder: Option<std::path::PathBuf>,
    move_to: Option<usize>,
    #[serde(default)]
    remove_tags: Vec<String>,
    #[serde(default)]
    add_tags: Vec<String>,
    group: Option<String>,
    #[serde(default)]
    flip_gender: bool,
    #[serde(default)]
    split_overflow: bool,
    slot: Option<String>,
    collection: Option<String>,
    shop: Option<crate::pack::shop::ShopEdit>,
    copy_shop: Option<ShopSource>,
    copy_fitting: Option<usize>,
    sound: Option<String>,
    secondary_sound: Option<String>,
    #[serde(default)]
    reset_behavior: bool,
    equip_blink: Option<bool>,
    equip_effects: Option<crate::pack::EquipEffects>,
    #[serde(default)]
    usual_flags: bool,
    #[serde(default)]
    set_flags: u32,
    #[serde(default)]
    clear_flags: u32,
    reviewed_options: Option<bool>,
    prop_render: Option<u32>,
    fitting: Option<crate::bulk::Fitting>,
}

pub(super) fn run(args: &Value) -> Result<Value> {
    let request: Request = serde::Deserialize::deserialize(args)?;
    let source_file = project_file(&request.project)?;
    let mut p = project::open(&source_file)?;
    let mut scratch = Vec::new();
    let mut report = apply(
        &mut p,
        request.batch,
        args.as_object().context("Expected bulk edits")?.len() - 2,
        &mut scratch,
    )?;
    create_directory(&request.destination, |stage| {
        project::stage_revision(stage, p, &source_file)
    })?;
    report["project"] = json!(request.destination.join("pack.vcloth"));
    Ok(report)
}

pub(super) fn apply(
    p: &mut project::Project,
    mut batch: Batch,
    fields: usize,
    scratch: &mut Vec<tempfile::TempDir>,
) -> Result<Value> {
    let indices: BTreeSet<_> = batch.items.iter().copied().collect();
    ensure!(
        !indices.is_empty() && indices.len() == batch.items.len(),
        "Select unique garment indices"
    );
    ensure!(
        indices.last().is_some_and(|i| *i < p.items.len()),
        "Unknown garment"
    );
    if batch.reset_behavior {
        ensure!(
            fields == 2,
            "Use reset_behavior separately from other edits"
        );
        let mut changed = 0;
        for &index in &indices {
            crate::progress::checkpoint()?;
            let behavior = &mut p.items[index].behavior;
            if *behavior != Default::default() {
                *behavior = Default::default();
                changed += 1;
            }
        }
        return Ok(json!({"selected":indices.len(),"changed":changed,"added":0}));
    }
    if let Some(mode) = batch.mask_edit {
        ensure!(p.addon, "Choose an add-on project");
        ensure!(
            fields == 2 + usize::from(batch.mask_source.is_some()),
            "Use mask_edit separately from other edits"
        );
        let changes = mode.changes(&p.items, &indices, batch.mask_source)?;
        let changed = changes.len();
        for (i, mask) in changes {
            p.items[i].first_person_mask = mask;
        }
        return Ok(json!({"selected":indices.len(),"changed":changed,"added":0}));
    }
    ensure!(
        batch.mask_source.is_none(),
        "Specify mask_edit with mask_source"
    );
    if let Some(folder) = batch.shared_ytd_folder {
        ensure!(
            fields == 2,
            "Use shared_ytd_folder separately from other edits"
        );
        let tmp = tempfile::tempdir()?;
        let edits = crate::preview::MapLibrary::scan(&folder)?.matched_variations(
            &p.items,
            &indices,
            tmp.path(),
        )?;
        let changed = edits.len();
        for (i, item) in edits {
            p.items[i] = item;
        }
        scratch.push(tmp);
        return Ok(json!({"selected":indices.len(),"changed":changed,"added":0}));
    }
    if let Some(start) = batch.move_to {
        ensure!(fields == 2, "Use move_to separately from other edits");
        let order = crate::bulk::block_order(p.items.len(), &indices, start)?;
        let changed = indices.iter().filter(|&&i| order[i] != i).count();
        crate::bulk::apply_order(&mut p.items, order);
        return Ok(json!({"selected":indices.len(),"changed":changed,"added":0,"move_to":start}));
    }
    if let Some(source) = batch.copy_shop {
        ensure!(batch.shop.is_none(), "Choose shop or copy_shop");
        let item = p.items.get(source.item).context("Unknown shop source")?;
        ensure!(
            source.texture < item.textures.len(),
            "Unknown shop variation"
        );
        batch.shop = Some(crate::pack::shop::ShopEdit::read(item, source.texture)?);
    }
    if let Some(source) = batch.copy_fitting {
        ensure!(batch.fitting.is_none(), "Choose fitting or copy_fitting");
        batch.fitting = Some(crate::bulk::Fitting::read(
            p.items.get(source).context("Unknown fitting source")?,
        )?);
    }
    ensure!(
        p.addon || batch.collection.is_none(),
        "Collections require an add-on project"
    );
    let operations = batch
        .remove_tags
        .iter()
        .map(|s| (Operation::Remove, s.as_str()))
        .chain(batch.add_tags.iter().map(|s| (Operation::Add, s.as_str())))
        .chain(batch.group.as_deref().map(|s| (Operation::Group, s)))
        .chain(
            batch
                .collection
                .as_deref()
                .map(|s| (Operation::Collection, s)),
        )
        .chain(batch.slot.as_deref().map(|s| (Operation::Category, s)))
        .chain(batch.flip_gender.then_some((Operation::Flip, "")));
    ensure!(
        !batch.split_overflow || p.addon,
        "Splitting requires an add-on project."
    );
    ensure!(
        batch.shop.is_none() || p.addon,
        "Shop editing requires an add-on project"
    );
    let behavior = BehaviorEdit {
        sound: batch.sound.as_deref(),
        secondary_sound: batch.secondary_sound.as_deref(),
        equip_blink: batch.equip_blink,
        equip_effects: batch.equip_effects.as_ref(),
        usual_flags: batch.usual_flags,
        set_flags: batch.set_flags,
        clear_flags: batch.clear_flags,
        prop_render: batch.prop_render,
        fitting: batch.fitting,
        reviewed_options: batch.reviewed_options,
    };
    let (items, changed, added) = edit_batch_with_behavior(
        std::mem::take(&mut p.items),
        &indices,
        operations,
        batch.split_overflow,
        behavior,
        batch.shop.as_ref(),
    )?;
    p.items = items;
    Ok(json!({"selected":indices.len(),"changed":changed,"added":added}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn options_review_is_atomic_and_counts_combined_edits_once() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let model = dir.path().join("hat.ydd");
        std::fs::write(&model, b"hat")?;
        let mut item = crate::pack::Item {
            model: model.display().to_string(),
            gender: "male".into(),
            slot: "p_head".into(),
            ..Default::default()
        };
        item.durty_options = Some(Box::new(crate::dct::ImportedOptions {
            switches: vec!["Motorcycle helmet".into()],
            reviewed: false,
        }));
        let mut plain = item.clone();
        plain.durty_options = None;
        let source = dir.path().join("source.vcloth");
        project::save(
            &source,
            &project::Project {
                addon: true,
                items: vec![item, plain],
                ..Default::default()
            },
        )?;
        let dest = dir.path().join("reviewed");
        assert!(run(&json!({"project":source,"destination":dest,"items":[0,1],"reviewed_options":true,"set_flags":4096})).is_err());
        assert!(!dest.exists());
        assert_eq!(
            run(
                &json!({"project":source,"destination":dest,"items":[0],"reviewed_options":true,"set_flags":4096})
            )?["changed"],
            1
        );
        let after = project::open(&dest.join("pack.vcloth"))?;
        assert!(after.items[0].durty_options.as_ref().unwrap().reviewed);
        assert_eq!(after.items[0].behavior.flags, 4096);
        let defaults = dir.path().join("defaults");
        assert!(run(&json!({"project":dest,"destination":defaults,"items":[0],"usual_flags":true,"set_flags":32})).is_err());
        run(&json!({"project":dest,"destination":defaults,"items":[0],"usual_flags":true}))?;
        let updated = project::open(&defaults.join("pack.vcloth"))?;
        assert_eq!(updated.items[0].behavior.flags, 65569);
        assert_eq!(updated.items[1].behavior, after.items[1].behavior);
        assert!(updated.items[0].durty_options.as_ref().unwrap().reviewed);
        let same = dir.path().join("same");
        assert_eq!(
            run(&json!({"project":dest,"destination":same,"items":[0],"reviewed_options":true}))?["changed"],
            0
        );
        let reopened = dir.path().join("reopened");
        assert_eq!(
            run(
                &json!({"project":same,"destination":reopened,"items":[0],"reviewed_options":false})
            )?["changed"],
            1
        );
        assert!(
            !project::open(&reopened.join("pack.vcloth"))?.items[0]
                .durty_options
                .as_ref()
                .unwrap()
                .reviewed
        );
        Ok(())
    }

    #[test]
    fn fitting_validates_selection_and_preserves_other_tags() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let model = root.join("model.ydd");
        std::fs::write(&model, b"model")?;
        let mut source = project::Project {
            addon: true,
            ..Default::default()
        };
        for slot in ["feet", "feet", "p_head", "berd"] {
            source.items.push(crate::pack::Item {
                slot: slot.into(),
                gender: "female".into(),
                model: model.display().to_string(),
                tags: vec!["keep".into()],
                ..Default::default()
            });
        }
        let original = root.join("original");
        project::save_import(source, &original)?;
        let dest = root.join("edited");
        for invalid in [
            json!({"heel_height":1.22}),
            json!({"hair_scale":0.4}),
            json!({"hide_hair":true}),
        ] {
            assert!(
                run(
                    &json!({"project":original,"destination":dest,"items":[0,2],"fitting":invalid})
                )
                .is_err()
            );
            assert!(!dest.exists());
        }
        for invalid in [
            json!({"heel_height":3.1}),
            json!({"heel_height":-3.01}),
            json!({"heel_height":1.2,"hide_hair":true}),
        ] {
            assert!(
                run(
                    &json!({"project":original,"destination":dest,"items":[0,1],"fitting":invalid})
                )
                .is_err()
            );
            assert!(!dest.exists());
        }
        let out = run(
            &json!({"project":original,"destination":dest,"items":[0,1],"fitting":{"heel_height":1.23}}),
        )?;
        assert_eq!(out["changed"], 2);
        let cleared = root.join("cleared");
        run(
            &json!({"project":dest,"destination":cleared,"items":[1],"fitting":{"heel_height":null}}),
        )?;
        let items = project::open(&cleared.join("pack.vcloth"))?.items;
        assert_eq!(items[0].heel_height(), Some(1.23));
        assert_eq!(items[1].tags, ["keep"]);
        for (name, index, fit) in [
            ("hat", 2, json!({"hair_scale":0.37})),
            ("mask", 3, json!({"hide_hair":true})),
        ] {
            let target = root.join(name);
            run(&json!({"project":original,"destination":target,"items":[index],"fitting":fit}))?;
            let items = project::open(&target.join("pack.vcloth"))?.items;
            if index == 2 {
                assert_eq!(items[2].hair_scale(), Some(0.37));
            } else {
                assert!(items[3].hides_hair());
            }
        }
        Ok(())
    }

    #[test]
    fn split_prop_inherits_behavior_in_one_revision() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let model = root.join("hat.ydd");
        let texture = root.join("hat.ytd");
        std::fs::write(&model, b"hat")?;
        std::fs::write(&texture, b"texture")?;
        let mut source = project::Project {
            addon: true,
            ..Default::default()
        };
        source.items.push(crate::pack::Item {
            model: model.display().to_string(),
            textures: vec![texture.display().to_string(); 28],
            gender: "male".into(),
            slot: "p_head".into(),
            ..Default::default()
        });
        let path = root.join("hat.vcloth");
        project::save(&path, &source)?;
        let dest = root.join("split");
        let result = run(
            &json!({"project":path,"destination":dest,"items":[0],"prop_render":2,"set_flags":4096,"split_overflow":true}),
        )?;
        assert_eq!(result["changed"], 1);
        assert_eq!(result["added"], 1);
        let after = project::open(&dest.join("pack.vcloth"))?;
        assert_eq!(after.items.len(), 2);
        for item in &after.items {
            assert_eq!(item.behavior.render, 2);
            assert_eq!(item.behavior.flags, 4096);
        }
        assert_eq!(project::open(&path)?.items[0].behavior, Default::default());
        Ok(())
    }

    #[test]
    fn selected_edits_publish_one_independent_revision() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        for i in 0..3 {
            std::fs::write(root.join(format!("jbib_{i:03}_u.ydd")), [i as u8])?;
        }
        let original = root.join("original");
        super::super::call(
            &json!({"name":"import_project","arguments":{"source":root,"destination":original,"gender":"male","addon":true}}),
        )?;
        let destination = root.join("edited");
        let mut args = json!({"project":original,"destination":destination,"items":[0,2],"group":"Office","add_tags":["smart","SMART"],"flip_gender":true,"sound":"cloth_default","secondary_sound":"cloth_default","set_flags":513});
        for bad in [
            json!({"items":[]}),
            json!({"items":[1,1]}),
            json!({"items":[0,3]}),
            json!({"add_tags":["smart","high-heels:1"]}),
            json!({"clear_flags":1}),
            json!({"prop_render":2}),
            json!({"sound":"shoe_high_heels"}),
            json!({"set_flags":2097152}),
        ] {
            let mut invalid = args.clone();
            invalid
                .as_object_mut()
                .unwrap()
                .extend(bad.as_object().unwrap().clone());
            assert!(run(&invalid).is_err());
            assert!(!destination.exists());
        }
        let report = run(&args)?;
        assert_eq!(report["changed"], 2);
        assert!(run(&args).is_err());
        let after = project::open(&destination.join("pack.vcloth"))?;
        assert!(after.items[1].tags.is_empty());
        assert_eq!(after.items[1].behavior, Default::default());
        for i in [0, 2] {
            assert_eq!(after.items[i].gender, "female");
            assert_eq!(after.items[i].source_group, "Office");
            assert_eq!(after.items[i].tags, ["smart"]);
            assert_eq!(after.items[i].behavior.sound(), "cloth_default");
            assert_eq!(after.items[i].behavior.secondary_sound(), "cloth_default");
            assert_eq!(after.items[i].behavior.flags, 513);
        }
        assert!(
            project::open(&original.join("pack.vcloth"))?
                .items
                .iter()
                .all(|i| i.tags.is_empty())
        );
        args = json!({"project":destination,"destination":root.join("clean"),"items":[0,1,2],"remove_tags":["Smart"]});
        assert_eq!(run(&args)?["changed"], 2);
        let cleared = root.join("cleared");
        let mut flags = json!({"project":destination,"destination":cleared,"items":[0,2]});
        assert!(run(&flags).is_err());
        assert!(!cleared.exists());
        flags["clear_flags"] = json!(1);
        assert_eq!(run(&flags)?["changed"], 2);
        let updated = project::open(&cleared.join("pack.vcloth"))?;
        assert_eq!(updated.items[0].behavior.flags, 512);
        assert_eq!(updated.items[0].behavior.sound(), "cloth_default");
        let noop = json!({"project":cleared,"destination":root.join("same"),"items":[0,2],"set_flags":512});
        assert_eq!(run(&noop)?["changed"], 0);
        Ok(())
    }
}
