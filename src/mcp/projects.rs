use super::*;
use serde::Deserialize;
use std::collections::BTreeSet;

pub(super) fn tools() -> Vec<Value> {
    let path = json!({"type":"string","minLength":1});
    vec![
        tool(
            "search_project",
            "Filter saved garments in project order. Page after filtering. Use view=indices for bulk tools or full for asset paths. Item numbers are zero-based project rows, independent of source IDs.",
            true,
            json!({
                "project":path,
                "query":{"type":"string","maxLength":1024,"description":"Studio library search. Combine words, slot codes, props, reserved, collection:name, durty, options-pending or audio-pending. Quote a filename for an exact match. Use tag:name or group:name alone."},
                "gender":{"type":"string","enum":["male","female"]},
                "slot":{"type":"string","enum":pack::SLOTS},
                "has_textures":{"type":"boolean","description":"Filter by presence of attached texture variations."},
                "items":{"type":"array","items":{"type":"integer","minimum":0},"minItems":1,"uniqueItems":true,"description":"Search only these project rows."},
                "view":{"type":"string","enum":["summary","indices","full"],"default":"summary"},
                "offset":{"type":"integer","minimum":0,"default":0},
                "limit":{"type":"integer","minimum":1,"maximum":500,"default":50}
            }),
            &["project"],
        ),
        tool(
            "export_editor_preset",
            "Save the project's workflow and author plus optional Studio renderer settings to a new JSON preset. Excludes assets, project identity and load order. Renderer defaults are local Studio defaults.",
            false,
            json!({
                "project":path,"destination":path,
                "quality":{"type":"string","enum":["Stable","Adaptive","Original"]},
                "samples":{"type":"integer","enum":[1,2,4]},
                "budget_mib":{"type":"integer","enum":[128,256,512,1024],"description":"Set a fixed GPU budget unless auto_budget is true."},
                "auto_budget":{"type":"boolean"},
                "native_motion":{"type":"boolean"},
                "background":{"type":"string","enum":["studio","gray","white","black"]},
                "transparent":{"type":"boolean","default":true},"uhd":{"type":"boolean","default":false}
            }),
            &["project", "destination"],
        ),
    ]
}

pub(super) fn settings_schema(create: bool) -> Value {
    let path = json!({"type":"string","minLength":1});
    let collection = json!({"type":"string","maxLength":48,"pattern":"^[a-zA-Z0-9_-]*$","description":"Stored in lowercase. Empty restores the default."});
    let mut fields = json!({
        "destination":path,"addon":{"type":"boolean","description":"True for add-on, false for replacement."},
        "gender":{"type":"string","enum":["male","female"],"description":"Fallback gender for imports. Existing garments keep their gender."},
        "author":{"type":"string","maxLength":128},"title":{"type":"string","maxLength":128},
        "version":{"type":"string","maxLength":64},"notes":{"type":"string","maxLength":4096},
        "collection_name":collection,"female_collection_name":collection,
        "single_player_order":{"type":["integer","null"],"minimum":0,"maximum":u32::MAX,"description":"Single-player load order. Null restores default 100."},
        "resource_size_cap_bytes":{"type":["integer","null"],"minimum":1,"description":"FiveM split resource size cap. Null removes the cap."},
        "texture_limit":{"enum":[null,512,1024,2048]},
        "mute_ytd_advice":{"type":"boolean"},"mute_embedded_advice":{"type":"boolean"},
        "map_limits":{"type":"array","minItems":3,"maxItems":3,"items":{"enum":[null,512,1024,2048,4096]},"description":"Diffuse, normal and specular ceilings. Null resets each ceiling."},
        "group_folders":{"type":"boolean","description":"Use stream/[gender]/group/category folders for FiveM. Overrides category_folders."},
        "clothes_dump":{"type":"boolean","description":"Write Durty clothes_dump.json for FiveM add-ons. Global IDs assume Durty v5 build preset 75 without other custom packs."},
        "tattoo_outputs":{"type":"array","items":{"type":"string","enum":["xn_qb","illenium","esx","rcore","menyoo"]},"uniqueItems":true},
        "tattoos_dump":{"type":"boolean","description":"Write Durty tattoos_dump.json for FiveM tattoos and badges."},
        "category_folders":{"type":"boolean"},
        "disable_draft_autosave":{"type":"boolean","description":"Disable automatic recovery drafts for this Studio project."},
        "review_duplicates":{"type":"boolean","description":"Review matching clothing models before importing in Studio."},
        "auto_compress_imports":{"type":"boolean","description":"Enable automatic texture compression for newly imported garments."},
        "fill_reserved_ids":{"type":"boolean"},"keep_ids_on_remove":{"type":"boolean"}
    });
    if create {
        fields["template"] = path;
        fields["editor_preset"] = json!({"type":"string","minLength":1,"description":"Import project settings only from a Studio JSON preset. Mutually exclusive with template."});
        fields["link_assets"] = json!({"type":"boolean","description":"Prefer linked files for future desktop imports."});
    } else {
        fields["project"] = path;
    }
    fields
}

pub(super) fn apply_settings(p: &mut project::Project, args: &Value) -> Result<bool> {
    let mut changed = apply_project_limits(p, args)?;
    for (key, field) in [
        ("title", &mut p.details.title),
        ("author", &mut p.details.author),
        ("version", &mut p.details.version),
        ("notes", &mut p.details.notes),
        ("collection_name", &mut p.collection_name),
        ("female_collection_name", &mut p.female_collection_name),
    ] {
        if let Some(value) = args.get(key) {
            let value = value
                .as_str()
                .with_context(|| format!("Expected text for {key}"))?;
            *field = match key {
                "notes" => value.replace("\r\n", "\n").replace('\r', "\n"),
                "collection_name" | "female_collection_name" => value.to_ascii_lowercase(),
                _ => value.to_owned(),
            };
            changed = true;
        }
    }
    for (key, field) in [
        ("addon", &mut p.addon),
        ("category_folders", &mut p.category_folders),
        ("clothes_dump", &mut p.clothes_dump),
        ("tattoos_dump", &mut p.tattoos_dump),
        ("group_folders", &mut p.group_folders),
        ("review_duplicates", &mut p.review_duplicates),
        ("auto_compress_imports", &mut p.auto_compress_imports),
        ("disable_draft_autosave", &mut p.disable_draft_autosave),
        ("fill_reserved_ids", &mut p.fill_reserved_ids),
        ("keep_ids_on_remove", &mut p.keep_ids_on_remove),
        ("link_assets", &mut p.link_assets),
    ] {
        if let Some(value) = args.get(key) {
            *field = value
                .as_bool()
                .with_context(|| format!("Expected boolean {key}"))?;
            changed = true;
        }
    }
    if let Some(value) = args.get("tattoo_outputs") {
        p.tattoo_outputs = serde::Deserialize::deserialize(value)?;
        changed = true;
    }
    if let Some(value) = args.get("gender") {
        p.female = match value.as_str() {
            Some("male") => false,
            Some("female") => true,
            _ => anyhow::bail!("Choose male or female"),
        };
        changed = true;
    }
    if let Some(value) = args.get("single_player_order") {
        p.single_player_order =
            serde::Deserialize::deserialize(value).context("Invalid single_player_order")?;
        changed = true;
    }
    if let Some(value) = args.get("resource_size_cap_bytes") {
        if value.is_null() {
            p.resource_size_cap_bytes = None;
        } else {
            apply_resource_cap(p, args)?;
        }
        changed = true;
    }
    p.details.validate()?;
    p.layout().validate()?;
    Ok(changed)
}

pub(super) fn call(name: &str, args: &Value) -> Result<Value> {
    let file = project_file(args["project"].as_str().context("Expected project")?)?;
    match name {
        "search_project" => search(&file, args),
        "export_editor_preset" => {
            let dest = Path::new(
                args["destination"]
                    .as_str()
                    .context("Expected destination")?,
            );
            let project = project::open_page(&file, 0, 0)?.0;
            let mut renderer = crate::DesktopRenderer::default();
            if let Some(value) = args.get("quality") {
                renderer.quality = serde::Deserialize::deserialize(value)?;
            }
            if let Some(value) = args.get("samples") {
                renderer.samples = serde::Deserialize::deserialize(value)?;
            }
            if let Some(value) = args.get("budget_mib") {
                renderer.budget_mib = serde::Deserialize::deserialize(value)?;
                renderer.auto_budget = false;
            }
            if let Some(value) = args.get("auto_budget") {
                renderer.auto_budget = serde::Deserialize::deserialize(value)?;
            }
            if let Some(value) = args.get("native_motion") {
                renderer.native_motion = serde::Deserialize::deserialize(value)?;
            }
            renderer.backdrop = background(args)?;
            crate::editor_preset::Preset::from_project(
                &project,
                &renderer,
                args["transparent"].as_bool().unwrap_or(true),
                args["uhd"].as_bool().unwrap_or(false),
            )
            .save(dest)?;
            text_content(&json!({"editor_preset":dest}))
        }
        _ => anyhow::bail!("Unknown project tool"),
    }
}

fn search(file: &Path, args: &Value) -> Result<Value> {
    let (offset, limit) = page_args(args, 50, 500)?;
    let view = args["view"].as_str().unwrap_or("summary");
    let mut query = crate::LibraryQuery::from(args["query"].as_str().unwrap_or(""));
    query.female = args["gender"].as_str().map(|gender| gender == "female");
    if let Some(slot) = args["slot"].as_str() {
        query.slot = Some(
            pack::SLOTS
                .into_iter()
                .find(|&s| s == slot)
                .context("Invalid slot")?,
        );
    }
    let textured = args["has_textures"].as_bool();
    let selected = args
        .get("items")
        .map(BTreeSet::<usize>::deserialize)
        .transpose()?;
    let filtered = !query.text.is_empty()
        || query.female.is_some()
        || query.slot.is_some()
        || textured.is_some()
        || selected.is_some();
    let (project, count, base) = if filtered {
        let project = project::open(file)?;
        let count = project.items.len();
        if let Some(rows) = &selected {
            ensure!(
                rows.last().is_some_and(|&i| i < count),
                "Select valid project rows"
            );
        }
        (project, count, 0)
    } else {
        project::open_page(file, offset, limit)?
    };
    let mut items = Vec::new();
    let mut total = base;
    for (local, row) in project.items.iter().enumerate() {
        if local.is_multiple_of(256) {
            crate::progress::checkpoint()?;
        }
        let item = base + local;
        if selected.as_ref().is_some_and(|set| !set.contains(&item))
            || textured.is_some_and(|has| has == row.textures.is_empty())
            || !query.matches(row)
        {
            continue;
        }
        total += 1;
        if total as u64 <= offset || items.len() == limit as usize {
            continue;
        }
        let record = match view {
            "indices" => json!(item),
            "full" => {
                let mut record = serde_json::to_value(row)?;
                record["item"] = json!(item);
                record
            }
            _ => {
                let mut record = json!({"item":item,"name":crate::garment_title(row),"gender":row.gender,
                    "slot":row.slot,"source_id":row.index,"textures":row.textures.len(),"alternates":row.alternates.len()});
                if !row.source_group.is_empty() {
                    record["group"] = json!(row.source_group);
                }
                if !row.collection.is_empty() {
                    record["collection"] = json!(row.collection);
                }
                if !row.tags.is_empty() {
                    record["tags"] = json!(row.tags);
                }
                if row.reserved_drawable {
                    record["reserved_drawable"] = json!(true);
                }
                record
            }
        };
        items.push(record);
    }
    if !filtered {
        total = count;
    }
    let start = offset.min(total as u64) as usize;
    let end = start + items.len();
    let mut page = json!({"item_count":count,"total":total,"offset":start,"next_offset":(end < total).then_some(end)});
    page["items"] = Value::Array(items);
    text_content(&page)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn invoke(name: &str, arguments: Value) -> Result<Value> {
        let response = respond(&json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":name,"arguments":arguments}})).unwrap();
        let result = &response["result"];
        ensure!(
            response.get("error").is_none() && result["isError"] != true,
            "{response}"
        );
        let decoded: Value = serde_json::from_str(
            result["content"][0]["text"]
                .as_str()
                .context("Missing text")?,
        )?;
        assert_eq!(result["structuredContent"], decoded);
        Ok(decoded)
    }

    #[test]
    fn search_returns_original_rows_and_drives_bulk_edit() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let file = root.join("pack.vcloth");
        let mut p = project::Project {
            addon: true,
            ..Default::default()
        };
        for (i, gender) in ["male", "female", "male", "female"].into_iter().enumerate() {
            let model = format!("coat{i}.ydd");
            std::fs::write(root.join(&model), [i as u8])?;
            p.items.push(pack::Item {
                model,
                gender: gender.into(),
                index: i as u32 + 6,
                slot: "jbib".into(),
                tags: vec!["Uniform".into()],
                source_group: "Shop".into(),
                ..Default::default()
            });
        }
        std::fs::write(&file, serde_json::to_vec(&p)?)?;
        let first = invoke(
            "search_project",
            json!({"project":root,"query":"tag:uniform","slot":"jbib","gender":"female","limit":1}),
        )?;
        assert_eq!(first["total"], 2);
        assert_eq!(first["items"][0]["item"], 1);
        assert_eq!(first["items"][0]["source_id"], 7);
        assert_eq!(first["next_offset"], 1);
        let second = invoke(
            "search_project",
            json!({"project":file,"query":"female jbib","has_textures":false,"offset":first["next_offset"],"view":"full"}),
        )?;
        assert_eq!(second["items"][0]["item"], 3);
        assert_eq!(second["items"][0]["index"], 9);
        assert!(second["next_offset"].is_null());
        let last = invoke(
            "search_project",
            json!({"project":file,"offset":3,"view":"indices"}),
        )?;
        assert_eq!(last["items"], json!([3]));
        let beyond = invoke("search_project", json!({"project":file,"offset":u64::MAX}))?;
        assert_eq!(beyond["offset"], 4);
        assert_eq!(beyond["items"], json!([]));
        let selection = invoke(
            "search_project",
            json!({"project":file,"query":"group:shop","items":[3,0],"view":"indices"}),
        )?;
        assert_eq!(selection["items"], json!([0, 3]));
        let edit = invoke(
            "bulk_edit_project",
            json!({"project":file,"items":selection["items"],"destination":root.join("edit"),"add_tags":["Ready"]}),
        )?;
        let changed = invoke(
            "search_project",
            json!({"project":edit["project"],"query":"tag:Ready","view":"indices"}),
        )?;
        assert_eq!(changed["items"], selection["items"]);
        assert_eq!(
            invoke(
                "search_project",
                json!({"project":file,"query":"tag:Ready"})
            )?["total"],
            0
        );
        for invalid in [
            json!({"items":[4]}),
            json!({"items":[1,1]}),
            json!({"items":[]}),
            json!({"slot":"unknown"}),
            json!({"limit":0}),
            json!({"limit":501}),
            json!({"offset":-1}),
            json!({"query":3}),
            json!({"view":"bad"}),
        ] {
            let mut args = invalid;
            args["project"] = json!(file);
            assert!(invoke("search_project", args).is_err());
        }
        std::fs::remove_file(root.join("coat0.ydd"))?;
        let page = invoke(
            "search_project",
            json!({"project":file,"offset":1,"limit":1,"view":"indices"}),
        )?;
        assert_eq!(page["items"], json!([1]));
        assert_eq!(page["next_offset"], 2);
        assert!(invoke("search_project", json!({"project":file,"limit":1})).is_err());
        let template = invoke(
            "create_project",
            json!({"template":file,"destination":root.join("from_template")}),
        )?;
        assert_eq!(template["count"], 0);
        Ok(())
    }

    #[test]
    fn project_settings_and_portable_preset_round_trip() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let folder = dir.path().join("source");
        let source = invoke(
            "create_project",
            json!({
                "destination":folder,"addon":false,"gender":"female","author":"Ada","version":"2","title":"Private",
                "notes":"A\r\nB","resource_size_cap_bytes":12345,"texture_limit":512,"collection_name":"PACK",
                "female_collection_name":"FEMALE","single_player_order":u32::MAX,"link_assets":true
            }),
        )?;
        let file = Path::new(source["project"].as_str().unwrap());
        let original = std::fs::read(file)?;
        let p = project::open(file)?;
        assert_eq!(p.collection_name, "pack");
        assert_eq!(p.female_collection_name, "female");
        assert_eq!(p.details.notes, "A\nB");
        assert_eq!(p.single_player_order, Some(u32::MAX));
        assert_eq!(p.resource_size_cap_bytes, Some(12345));
        assert!(p.female && !p.addon && p.link_assets);
        let revision = invoke(
            "set_project_details",
            json!({
                "project":file,"destination":dir.path().join("revision"),"addon":true,"group_folders":true,
                "review_duplicates":true,"disable_draft_autosave":true,"auto_compress_imports":true,
                "tattoo_outputs":["menyoo"],"tattoos_dump":true,"clothes_dump":true,"category_folders":true,
                "single_player_order":null,"resource_size_cap_bytes":null,"female_collection_name":"",
                "map_limits":[null,512,4096],"fill_reserved_ids":true,"keep_ids_on_remove":true
            }),
        )?;
        let p = project::open(Path::new(revision["project"].as_str().unwrap()))?;
        assert!(p.addon && p.female && p.group_folders && p.category_folders && !p.link_assets);
        assert!(p.auto_compress_imports && p.disable_draft_autosave && p.review_duplicates);
        assert!(p.fill_reserved_ids && p.keep_ids_on_remove && p.clothes_dump && p.tattoos_dump);
        assert_eq!(json!(p.tattoo_outputs), json!(["menyoo"]));
        assert_eq!(p.resource_size_cap_bytes, None);
        assert_eq!(p.single_player_order, None);
        assert_eq!(p.female_collection_name, "");
        assert_eq!(p.collection_name, "pack");
        assert_eq!(p.texture_limit, Some(512));
        assert_eq!(p.map_limits, [None, Some(512), Some(4096)]);
        let preset = dir.path().join("studio.json");
        let options = json!({"project":file,"destination":preset,"samples":2,"quality":"Adaptive","budget_mib":128,"native_motion":true,"background":"gray","transparent":false,"uhd":true});
        let exported = invoke("export_editor_preset", options.clone())?;
        assert!(invoke("export_editor_preset", options).is_err());
        let saved: Value = serde_json::from_slice(&std::fs::read(&preset)?)?;
        assert_eq!(saved["quality"], "Adaptive");
        assert_eq!(saved["budget_mib"], 128);
        assert_eq!(saved["backdrop"], "gray");
        assert_eq!(saved["samples"], 2);
        assert_eq!(saved["transparent"], false);
        assert_eq!(saved["uhd"], true);
        assert_eq!(saved["native_motion"], true);
        assert!(saved["settings"].get("collection_name").is_none());
        let copied = invoke(
            "create_project",
            json!({"editor_preset":exported["editor_preset"],"destination":dir.path().join("copy"),"addon":true}),
        )?;
        let p = project::open(Path::new(copied["project"].as_str().unwrap()))?;
        assert!(p.female && p.addon && p.single_player_order.is_none());
        assert_eq!(p.details.author, "Ada");
        assert!(
            p.details.title.is_empty()
                && p.details.notes.is_empty()
                && p.collection_name.is_empty()
        );
        let target = dir.path().join("invalid");
        for mut args in [
            json!({}),
            json!({"collection_name":"../unsafe"}),
            json!({"single_player_order":4294967296u64}),
            json!({"resource_size_cap_bytes":0}),
            json!({"gender":"other"}),
            json!({"addon":1}),
            json!({"link_assets":true}),
        ] {
            args["project"] = json!(file);
            args["destination"] = json!(target);
            assert!(invoke("set_project_details", args).is_err());
            assert!(!target.exists());
        }
        assert!(
            invoke(
                "create_project",
                json!({"template":file,"editor_preset":preset,"destination":target})
            )
            .is_err()
        );
        assert!(
            invoke(
                "create_project",
                json!({"editor_preset":file,"destination":target})
            )
            .is_err()
        );
        assert!(!target.exists());
        let invalid = target.with_extension("json");
        assert!(
            invoke(
                "export_editor_preset",
                json!({"project":file,"destination":invalid,"samples":3})
            )
            .is_err()
        );
        assert!(!invalid.exists());
        assert_eq!(std::fs::read(file)?, original);
        Ok(())
    }
}
