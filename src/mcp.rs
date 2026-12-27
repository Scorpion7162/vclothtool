mod archives;
mod bulk;
mod compare;
mod encoding;
mod file;
mod ink;
mod makeup;
mod outfit;
mod slots;
use crate::{audit, pack, preview::Preview, project};
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::io::{self, BufRead, Write};
use std::path::Path;

pub fn serve() -> Result<()> {
    let mut output = io::stdout().lock();
    for line in io::stdin().lock().lines() {
        let line = line?;
        let reply = match serde_json::from_str::<Value>(&line) {
            Ok(request) => respond(&request),
            Err(_) => Some(
                json!({"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"Parse error"}}),
            ),
        };
        if let Some(reply) = reply {
            serde_json::to_writer(&mut output, &reply)?;
            writeln!(output)?;
            output.flush()?;
        }
    }
    Ok(())
}

pub(crate) fn is_read_only_request(value: &Value) -> bool {
    match value.get("method").and_then(Value::as_str) {
        Some("initialize" | "notifications/initialized" | "tools/list" | "ping") => true,
        Some("tools/call") => {
            let Some(name) = value
                .get("params")
                .and_then(|p| p.get("name"))
                .and_then(Value::as_str)
            else {
                return false;
            };
            static READ_ONLY: std::sync::OnceLock<std::collections::HashSet<String>> =
                std::sync::OnceLock::new();
            let set = READ_ONLY.get_or_init(|| {
                catalog()["tools"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|t| {
                        t.get("annotations")
                            .and_then(|a| a.get("readOnlyHint"))
                            .and_then(Value::as_bool)
                            == Some(true)
                    })
                    .filter_map(|t| t.get("name").and_then(Value::as_str).map(str::to_owned))
                    .collect()
            });
            set.contains(name)
        }
        _ => false,
    }
}

pub(crate) fn respond(request: &Value) -> Option<Value> {
    let id = request.get("id")?;
    let params = &request["params"];
    let result = match request["method"].as_str() {
        Some("initialize") => {
            let version = params["protocolVersion"]
                .as_str()
                .filter(|v| {
                    matches!(
                        *v,
                        "2024-11-05" | "2025-03-26" | "2025-06-18" | "2025-11-25"
                    )
                })
                .unwrap_or("2025-11-25");
            json!({"protocolVersion":version,"capabilities":{"tools":{}},"serverInfo":{"name":"vclothtool","version":env!("CARGO_PKG_VERSION")}})
        }
        Some("ping") => json!({}),

        Some("tools/list") => catalog(),
        Some("tools/call") => match call(params) {
            Ok(content) => json!({"content":[content]}),
            Err(e) => json!({"isError":true,"content":[{"type":"text","text":format!("{e:#}")}]}),
        },
        _ => {
            return Some(
                json!({"jsonrpc":"2.0","id":id,"error":{"code":-32601,"message":"Method not found"}}),
            );
        }
    };
    Some(json!({"jsonrpc":"2.0","id":id,"result":result}))
}

fn catalog() -> Value {
    let backdrop = json!({"type":"string","enum":["studio","gray","white","black"],"description":"Background when transparent is false."});
    let path = json!({"type":"string","minLength":1});
    let index = json!({"type":"integer","minimum":0});
    let alternate_model = json!({"type":"integer","minimum":0,"description":"Zero-based alternate model index. Omit to use the base drawable."});
    let camera_slot = json!({"type":"integer","minimum":1,"maximum":3,"description":"Saved project view 1–3 including pan. Omit for the default angle. Cannot combine with yaw, pitch or zoom."});
    let edge = json!({"type":"integer","minimum":128,"maximum":2048,"default":512});
    let expected_revision = json!({"type":"string","pattern":"^[0-9a-f]{64}$","description":"Require source_revision from inspection of this Durty or grzy save (other for merges). Covers save metadata, excludes referenced assets."});
    let include_revision = json!({"type":"boolean","default":false,"description":"Return source_revision for subsequent pages, imports and merges."});
    let grzy_rows = json!({"type":"array","minItems":1,"uniqueItems":true,"items":index,"description":"Zero-based grzy garment indices from inspect_grzy_project. Preserves source order. Omit for all rows."});
    let durty_rows = json!({"type":"array","minItems":1,"uniqueItems":true,"items":index,"description":"Zero-based Durty indices from inspect_durty_project. Set include_artwork when inspecting to list artwork indices. Preserves source order. Omit for all rows."});
    let shader_schema = json!({"description":"Set Legacy YDD specular values by zero-based shader index. Omitted fields retain their values.","type":"array","minItems":1,"maxItems":512,"items":{"type":"object","additionalProperties":false,"required":["index"],"minProperties":2,"properties":{"index":index,"intensity":{"type":"number","minimum":0,"exclusiveMaximum":1e12},"falloff":{"type":"number","minimum":0,"exclusiveMaximum":1e12}}}});
    let tool = |name: &str, description: &str, read: bool, properties: Value, required: &[&str]| {
        json!({
        "name":name,"description":description,"annotations":{"readOnlyHint":read,"destructiveHint":false},
        "inputSchema":{"type":"object","properties":properties,"required":required,"additionalProperties":false}
        })
    };
    json!({"tools":[
    tool("set_texture_encoding","Save a managed copy with Legacy export settings on zero-based garments. Auto compression applies to the garment. Target a YTD variation or a named YDD entry for overrides; alternate selects a zero-based alternate model for model limits or named entries. Omitted fields are retained. Reset clears encoding for a texture target. With only alternate, reset clears its model and entry size limits. Limit 0 clears the size ceiling. Omit embedded and texture to set the selected model default.",false,json!({
        "project":path,"destination":path,"items":{"type":"array","minItems":1,"uniqueItems":true,"items":index},
        "repair_missing":{"type":"boolean","description":"Remove missing or ambiguous embedded overrides on selected garments. Use alone."},"auto_compress":{"type":"boolean"},"apply_map_limits":{"type":"boolean","description":"Snapshot current project map limits for each garment when true; clear the snapshot when false."},"texture":index,"embedded":path,"alternate":index,
        "compression":{"type":"string","enum":["AutoAlpha","Dxt1","Dxt3","Dxt5","Rgba","Bc4","Bc5"]},
        "dimensions":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"integer","minimum":1,"maximum":4096}},
        "mip_levels":{"type":"integer","minimum":1,"maximum":15},"limit":{"type":"integer","enum":[0,512,1024,2048]},"reset":{"type":"boolean"}
    }),&["project","destination","items"]),
    tool("snapshot_project","Save an independent copy of the last saved project in a new folder, including linked assets and available Enhanced files. The source and its drafts stay unchanged.",false,json!({"project":path,"destination":path}),&["project","destination"]),
    tool("list_project_backups","List local manifest backups for a project, even if its current manifest is damaged. Depth 0 is the draft, 1 the previous save, 2–5 older saves. Timestamps describe backup file writes. Pass depth and sha256 to restore_project_backup.",true,json!({"project":path}),&["project"]),
    tool("restore_project_backup","Recover a local draft or backup into a new, independent project directory. Supply the depth and manifest sha256 from list_project_backups. Referenced assets must still exist.",false,json!({"project":path,"depth":{"type":"integer","minimum":0,"maximum":5},"sha256":{"type":"string","pattern":"^[a-f0-9]{64}$"},"destination":path}),&["project","depth","sha256","destination"]),
    tool("list_outfits","List project looks by name. Set include_gaps to resolve garments and report missing names on this page.",true,json!({"project":path,"include_gaps":{"type":"boolean","default":false},"offset":index,"limit":{"type":"integer","minimum":1,"maximum":500}}),&["project"]),
    tool("list_project_revisions","List published revision numbers in ascending order and the latest revision.",true,json!({"root":path}),&["root"]),
    tool("publish_project_revision","Publish a project snapshot. Expected must match the current latest revision (zero for a new repository).",false,json!({"project":path,"root":path,"expected":{"type":"integer","minimum":0,"maximum":u64::MAX}}),&["project","root","expected"]),
    tool("checkout_project_revision","Copy a published revision into a new project directory. Omit revision for latest.",false,json!({"root":path,"destination":path,"revision":{"type":"integer","minimum":0,"maximum":u64::MAX}}),&["root","destination"]),
    tool("reserve_slots","Write a managed revision with ID preferences or Legacy reservations. Use zero-based garment indices to clear drawables in place or append blanks from templates. Texture edits clear in place unless append is true. Blank models retain template data.",false,json!({
        "project":path,"destination":path,"keep_ids_on_remove":{"type":"boolean"},"fill_reserved_ids":{"type":"boolean"},
        "resolve_ids_from":{"type":"integer","minimum":0,"description":"Repair duplicate source IDs and sort the selected row's category, gender and collection. Use alone. Changes list original row, old ID and new ID."},
        "fill_missing_from":{"type":"integer","minimum":0,"description":"Use this zero-based garment row as the Legacy template to fill gaps in its collection, gender and category. Use separately from other slot edits."},
        "clear_drawables":{"type":"array","items":index,"uniqueItems":true},"append_drawables":{"type":"array","items":index},
        "textures":{"type":"array","items":{"type":"object","properties":{"item":index,"texture":index,"append":{"type":"boolean"}},"required":["item","texture"],"additionalProperties":false}}
    }),&["project","destination"]),
    tool("edit_tattoo","Create a managed tattoo project or revise an existing add-on project in a new directory. Folder accepts transparent PNGs or a FiveM resource to recover only registered tattoos without clothing or PNG defaults. Omit tattoo to append using name and png. A matching Legacy YTD template is optional (entry defaults to 0). Supply zero-based tattoo to patch fields, or remove=true to delete. Position and positive scale are UV pairs, rotation is degrees. Use build_project to export.",false,ink::schema(),&["destination"]),
    tool("repair_project","Locate missing assets in a moved .assets tree or by unique filename across source and optional additional_sources. Select a moved managed tree alone. Existing project assets take precedence. Omit destination to preview the resolved project and audit. Supply a new folder to save a self-contained managed copy. Source files are unchanged.",false,json!({"project":path,"source":path,"additional_sources":{"type":"array","maxItems":63,"items":path},"destination":path}),&["project","source"]),
    tool("inspect_durty_project","Count garments, linked assets, unsupported settings and blocked records in a v5 save or Durty project folder without accessing referenced files. Lists garment rows in pages of 50 by default.",true,json!({"expected_revision":expected_revision,"include_revision":include_revision,"source":path,"include_artwork":{"type":"boolean","default":false,"description":"Append supported tattoo, badge and makeup rows after garments for selective import and merge."},"query":{"type":"string","description":"Match all words across names, categories, textures, tags, add-ons and creators before paging. Original row indices are retained."},"offset":index,"limit":{"type":"integer","minimum":1,"maximum":500}}),&["source"]),
    tool("import_durty_project","Import unlocked clothing and supported tattoos, badges and makeup from a v5 .dctproj, project folder, .dctexport archive or v1 .dctpackage. Native packages use embedded assets only. Folder assets default to its data subfolder when present. Dated native backups automatically use their project data folder. Supply root for loose projects. ZIP containers with one .dctproj use only bundled assets. Set allow_original_names to true only to allow original filename and unique checksum matches when asset IDs are missing.",false,json!({"expected_revision":expected_revision,"source":path,"root":path,"destination":path,"items":durty_rows,"reserve_locked":{"type":"boolean","description":"Omit locked garments and reserve their IDs with blanks made from unlocked matching models."},"allow_original_names":{"type":"boolean"},"reject_changed":{"type":"boolean","description":"Stop if a recorded model or texture checksum differs. Files without checksums remain unverified."}}),&["source","destination"]),
    tool("list_durty_backups","List dated native Durty backups in a project folder, newest first. Inspect or import a returned path; assets default to the project data folder.",true,json!({"source":path}),&["source"]),
    tool("list_grzy_backups","List timestamped saves in a grzy project folder, newest first. Inspect a returned path or import it with the project folder as root for managed saves and the linked clothing folder for external saves.",true,json!({"source":path}),&["source"]),
    tool("inspect_grzy_project","List grzy garment rows from a JSON save or project folder without accessing referenced assets. Lists rows in pages of 50 by default.",true,json!({"expected_revision":expected_revision,"include_revision":include_revision,"source":path,"query":{"type":"string","description":"Match all words across names, categories, textures, tags, add-ons and creators before paging. Original row indices are retained."},"offset":index,"limit":{"type":"integer","minimum":1,"maximum":500}}),&["source"]),
    tool("import_grzy_project","Import a grzyClothTool save into a new managed directory or use link_assets=true with a new .vcloth filename to reference original files beneath it. Set root to the authorized local directory containing the clothing assets; it defaults to source for project folders and is required for JSON saves. Set relocate to true to replace the common original asset folder with root, preserving filenames and subfolders.",false,json!({"expected_revision":expected_revision,"source":path,"root":path,"destination":path,"items":grzy_rows,"link_assets":{"type":"boolean"},"relocate":{"type":"boolean"},"reserve_locked":{"type":"boolean","description":"Skip encrypted garments and leave blank IDs using matching unlocked garments."}}),&["source","destination"]),
    tool("create_project","Create an empty pack.vcloth in a new folder. Optionally reuse workflow preferences and author from an existing project without copying assets, collection identifiers or load order.",false,json!({
        "destination":path,"template":path,"addon":{"type":"boolean"},"gender":{"enum":["male","female"]},
        "author":{"type":"string","maxLength":128},"title":{"type":"string","maxLength":128},
        "group_folders":{"type":"boolean","description":"Use stream/[gender]/group/category folders for FiveM. Overrides category_folders."},"clothes_dump":{"type":"boolean","description":"Write Durty clothes_dump.json for FiveM add-ons; global IDs assume Durty v5 build preset 75 without other custom packs."},"tattoo_outputs":{"type":"array","items":{"type":"string","enum":["xn_qb","illenium","esx","rcore","menyoo"]},"uniqueItems":true},"tattoos_dump":{"type":"boolean","description":"Write Durty tattoos_dump.json for FiveM tattoos and badges."},"category_folders":{"type":"boolean"},"disable_draft_autosave":{"type":"boolean","description":"Disable automatic recovery drafts for this Studio project."},"review_duplicates":{"type":"boolean","description":"Review matching clothing models before importing in Studio."},"auto_compress_imports":{"type":"boolean","description":"Enable automatic texture compression for newly imported garments."},"fill_reserved_ids":{"type":"boolean"},"keep_ids_on_remove":{"type":"boolean"}
    }),&["destination"]),
    tool("import_project","Import a clothing folder, paired Legacy and Enhanced export or static FiveM resource root with supported metadata into a new directory containing pack.vcloth. Gender is the fallback for unmarked assets. For link_assets=true, destination is a new .vcloth file in or above the source folder.",false,json!({"source":path,"destination":path,"link_assets":{"type":"boolean","description":"Keep local assets linked by relative path. Generated assets are copied."},"gender":{"enum":["male","female"],"type":"string"},"addon":{"type":"boolean","description":"Override automatic mode. Omit to detect freemode replacements in a FiveM resource. Loose files default to add-on."}}),&["source","destination","gender"]),
    tool("inspect_project","Supply shader_item to inspect Legacy specular values for a zero-based garment. Add shader_alternate for a zero-based alternate instead of its base. Otherwise list saved project items in order. Supply offset or limit for a page of up to 500 items.",true,json!({"project":path,"shader_item":index,"shader_alternate":index,"offset":index,"limit":{"type":"integer","minimum":1,"maximum":500}}),&["project"]),
    json!({"name":"bulk_edit_project","description":"Edit selected zero-based items into a new managed revision. Edit tags, group, gender, fitting, sound, drawable flags or prop rendering and optionally split overflow textures into add-on drawables.","annotations":{"readOnlyHint":false,"destructiveHint":false},"inputSchema":bulk::schema()}),
    tool("resource_report","Check saved FiveM projects for duplicate export names, clothing slots, streamed files, tattoo presets and shop IDs. Optional name overrides the project filename for a planned build. Choose view assets for file sizes or missing for unreadable paths. Defaults to duplicates.",true,json!({"view":{"type":"string","enum":["duplicates","assets","missing"]},"resources":{"type":"array","minItems":1,"maxItems":64,"items":{"type":"object","required":["project"],"additionalProperties":false,"properties":{"project":path,"name":{"type":"string","pattern":"^[a-zA-Z0-9_-]{1,48}$"}}}},"offset":index,"limit":{"type":"integer","minimum":1,"maximum":500}}),&["resources"]),
    tool("compare_projects","Compare metadata and SHA-256 asset content. Moved garments include zero-based before_index and after_index. /items/i/@position reports moves. Item paths use the original index except for additions.",true,json!({"project":path,"other":path,"offset":index,"limit":{"type":"integer","minimum":1,"maximum":500}}),&["project","other"]),
    tool("preview_port_file","Read a validated FiveM port file by relative path. Offset and limit count bytes.",true,json!({"grzy_shop_names":{"type":"boolean","description":"Rename matching Durty _shop metadata and update manifest references for grzy Open addon."},"source":path,"name":path,"file":path,"offset":index,"limit":{"type":"integer","minimum":1,"maximum":65536}}),&["source","name","file"]),
    tool("list_switches","List explicit conditional clothing switches. Source and target are zero-based garment indices. Alternate is one-based.",true,json!({"project":path,"offset":index,"limit":{"type":"integer","minimum":1,"maximum":500}}),&["project"]),
    tool("edit_project","Edit one zero-based item into a new project directory. Edit tags, gender or slot, replace assets, set shop_price before moving textures, move a texture, detach a texture, append a YTD, then move the garment. All indices are zero-based.",false,json!({
        "project":path,"destination":path,"item":index,"auto_compress_imports":{"type":"boolean","description":"Enable automatic texture compression for newly imported garments."},
        "tags":{"type":"array","items":path,"uniqueItems":true},
        "gender":{"type":"string","enum":["male","female"]},
        "slot":{"type":"string","enum":pack::SLOTS},
        "first_person_mask":{"type":"object","description":"First-person model for hats, glasses, masks or undershirts. Supply custom assets for an authored model.","required":["model","offset"],"additionalProperties":false,"properties":{"model":{"type":"string","pattern":"^[a-zA-Z0-9_]+$"},"offset":{"type":"array","minItems":3,"maxItems":3,"items":{"type":"number"}},"custom":{"type":"object","required":["drawable","archetypes"],"additionalProperties":false,"properties":{"drawable":path,"archetypes":path,"texture":path}}}},
        "clear_first_person_mask":{"type":"boolean"},
        "collection":{"type":"string","maxLength":48,"pattern":"^[a-zA-Z0-9_-]*$","description":"Set this garment’s collection. Empty uses the project default."},
        "lens":{"type":"object","description":"First-person effect for hats or glasses after texture edits. Omit texture for all non-reserved colors. Omit name and intensity to clear.","properties":{"texture":index,"name":{"type":"string","minLength":1},"intensity":{"type":"number","minimum":0.1,"maximum":1}},"additionalProperties":false,"dependentRequired":{"name":["intensity"],"intensity":["name"]}},
        "shaders":shader_schema,"shader_alternate":{"type":"integer","minimum":0,"description":"Zero-based alternate model to edit with shaders. Defaults to the base model."},
        "embedded_textures":{"description":"Replace or rename embedded textures in Legacy YDDs. Supply path, new_name or both. Omit alternate for base model, otherwise use zero-based alternate index. Paths are replacement images.","type":"array","minItems":1,"maxItems":512,"items":{"type":"object","additionalProperties":false,"required":["name"],"anyOf":[{"required":["path"]},{"required":["new_name"]}],"properties":{"name":{"type":"string","minLength":1},"new_name":{"type":"string","minLength":1,"maxLength":255},"path":path,"alternate":index}}},
        "replace_model":path,"attach_alternate":path,"first_person_alt":{"type":"integer","minimum":0,"maximum":255,"description":"One-based alternate for first-person view. Zero disables it."},"replace_physics":path,"detach_physics":{"type":"boolean"},
        "detach_alternate":{"type":"integer","minimum":0,"maximum":254,"description":"Remove a zero-based alternate first. Compact first-person and conditional references without deleting source files."},
        "conditional_switch":{"type":"object","description":"Set a trigger on this item after alternate edits, before move_to. Source is a zero-based garment index. Alternate is one-based or zero to clear the pair.","required":["source","alternate"],"additionalProperties":false,"properties":{"source":index,"alternate":{"type":"integer","minimum":0,"maximum":255}}},
        "replace_alternate":{"type":"object","properties":{"index":index,"path":path},"required":["index","path"],"additionalProperties":false},
        "replace_texture":{"description":"Replace a variation by zero-based index with a YTD or matching PNG, JPEG or DDS. For images, entry selects a zero-based dictionary texture and is required for multi-entry YTDs.","type":"object","properties":{"index":index,"path":path,"entry":index},"required":["index","path"],"additionalProperties":false},
        "move_texture":{"type":"object","properties":{"from":index,"to":index},"required":["from","to"],"additionalProperties":false},
        "texture_label":{"type":"object","description":"Set a texture display name before moving textures. Maximum 512 UTF-8 bytes; an empty name clears the override.","properties":{"texture":index,"name":{"type":"string","maxLength":512}},"required":["texture","name"],"additionalProperties":false},
        "shop_restrictions":{"type":"object","properties":{"texture":index,"tags":{"type":"array","items":{"type":"string","pattern":"^[A-Za-z0-9_]{1,64}$"},"uniqueItems":true}},"required":["texture","tags"],"additionalProperties":false},
        "shop_store":{"type":"object","properties":{"texture":index,"store":{"type":"string","enum":pack::shop::STORES.map(|s|s.1)}},"required":["texture","store"],"additionalProperties":false},
        "shop_price":{"type":"object","properties":{"texture":index,"price":{"type":"integer","minimum":0,"maximum":2147483647}},"required":["texture","price"],"additionalProperties":false},
        "detach_texture":index,"attach_texture":path,"move_to":index
    }),&["project","destination","item"]),
    tool("preview_port","Validate a single or paired static FiveM port and inspect manifests, output paths, sizes and SHA-256 hashes without publishing.",true,json!({"review":{"type":"boolean","description":"Hash the full output and return review_id for port_resource."},"grzy_shop_names":{"type":"boolean","description":"Rename matching Durty _shop metadata and update manifest references for grzy Open addon."},"source":path,"name":path,"offset":index,"limit":{"type":"integer","minimum":1,"maximum":500}}),&["source","name"]),
    tool("preview_file","Read a generated file from preview_build by relative path. Offset and limit count bytes. Pass preview_id from preview_build to reuse the staged export without rebuilding.",true,json!({"project":path,"preview_id":{"type":"string","minLength":1,"maxLength":64,"description":"Opaque staged export handle returned by preview_build or preview_file."},"refresh":{"type":"boolean","description":"Force a fresh staged export instead of reusing a cached preview."},"resource_size_cap_bytes":{"type":"integer","minimum":1},"split_collections":{"type":"boolean","description":"FiveM only. Write separate resources inside the named folder. Collections linked by switches or hair rules stay together."},"single_player_order":{"type":"integer","minimum":0,"maximum":u32::MAX,"description":"Override setup2.xml order for single-player DLC."},"collection_name":{"type":"string","maxLength":48,"pattern":"^[a-zA-Z0-9_-]*$"},"female_collection_name":{"type":"string","maxLength":48,"pattern":"^[a-zA-Z0-9_-]*$"},"inspector":{"type":"boolean","description":"FiveM inspector and JSON info dumps. Includes tags, translations and shop details."},"group_folders":{"type":"boolean","description":"Use stream/[gender]/group/category folders for FiveM. Overrides category_folders."},"clothes_dump":{"type":"boolean","description":"Write Durty clothes_dump.json for FiveM add-ons; global IDs assume Durty v5 build preset 75 without other custom packs."},"tattoo_outputs":{"type":"array","items":{"type":"string","enum":["xn_qb","illenium","esx","rcore","menyoo"]},"uniqueItems":true},"tattoos_dump":{"type":"boolean","description":"Write Durty tattoos_dump.json for FiveM tattoos and badges."},"category_folders":{"type":"boolean","description":"Override saved FiveM stream grouping by clothing category."},"enhanced_folder":{"type":"string","minLength":1,"description":"Optional folder of matching Enhanced assets for paired FiveM output."},"items":{"type":"array","items":index,"uniqueItems":true,"minItems":1,"description":"Zero-based garment selection plus linked switches. Excludes tattoos."},"name":path,"file":path,"target":{"type":"string","enum":["fivem","altv","ragemp","single_player"]},"offset":index,"limit":{"type":"integer","minimum":1,"maximum":65536}}),&["project","name","file"]),
    tool("export_project_zip","Save the project and its assets to a new ZIP.",false,json!({"project":path,"items":{"type":"array","items":index,"uniqueItems":true,"minItems":1,"description":"Zero-based garment selection including linked switches. Excludes tattoos."},"destination":path}),&["project","destination"]),
    tool("import_project_zip","Import a vCloth, grzy autosave or Durty project, one or more FiveM clothing resources or loose clothing and named makeup YTD, PNG and DDS files in a ZIP. Gender is the fallback for loose clothing. One wrapper ZIP is supported.",false,json!({"source":path,"destination":path,"gender":{"type":"string","enum":["male","female"]}}),&["source","destination"]),
    tool("export_resource_zip","Build audited FiveM resources into a new ZIP.",false,json!({"project":path,"resource_size_cap_bytes":{"type":"integer","minimum":1},"split_collections":{"type":"boolean","description":"Package separate collection resources. Collections linked by switches or hair rules stay together. Incompatible with resource_size_cap_bytes and enhanced_folder."},"enhanced_folder":{"type":"string","minLength":1,"description":"Optional folder of matching Enhanced assets for paired FiveM output."},"items":{"type":"array","items":index,"uniqueItems":true,"minItems":1,"description":"Zero-based garment selection including linked switches. Excludes tattoos."},"name":path,"destination":path}),&["project","name","destination"]),
    tool("port_resource","Copy one static FiveM resource or matching Legacy and Enhanced resources into output/name, keeping collection names.",false,json!({"review_id":{"type":"string","description":"Require the same output bytes and names as preview_port with review enabled.","minLength":64,"maxLength":64},"grzy_shop_names":{"type":"boolean","description":"Rename matching Durty _shop metadata and update manifest references for grzy Open addon."},"source":path,"output":path,"name":path}),&["source","output","name"]),
    tool("edit_makeup","Create or revise a managed project in a new destination directory. Supply exactly one of folder, assignments or remove. Folder uses mp_fm_faov_ filenames. Each assignment pairs a PNG, DDS or YTD source with a target mp_fm_faov_*.ytd template. Each slot may occur once. Existing slots are replaced in the new revision. Remove takes a YTD filename.",false,json!({"project":path,"destination":path,"folder":path,"remove":path,"assignments":{"type":"array","minItems":1,"items":{"type":"object","additionalProperties":false,"properties":{"source":path,"template":path},"required":["source","template"]}}}),&["destination"]),
    tool("makeup_folder","Extract or rebuild PNG and YTD pairs. Build also accepts named .vmakeup stacks with optional matching YTD templates. Use png_only to create BC3 replacements from named overlay PNG or DDS images.",false,json!({"source":path,"destination":path,"action":{"type":"string","enum":["extract","build","png_only"]}}),&["source","destination","action"]),
    tool("export_models","Copy original YDD models and alternates to a new directory with a models.jsonl index.",false,json!({"include_related":{"type":"boolean","description":"Include YTD variations, YLD physics and custom first-person mask files with an assets.jsonl index."},"project":path,"destination":path,"items":{"type":"array","items":index,"minItems":1,"uniqueItems":true}}),&["project","destination","items"]),
    tool("export_textures","Copy complete original YTD dictionaries or extract PNG or DDS textures from YTDs and embedded base and alternate YDDs for selected zero-based items. Writes a new directory with a textures.jsonl index.",false,json!({"project":path,"destination":path,"format":{"type":"string","enum":["png","dds","ytd"]},"items":{"type":"array","items":index,"minItems":1,"uniqueItems":true}}),&["project","destination","format","items"]),
    tool("export_thumbnails","Render first textures at 256px or all variations at 512px with thumbnails.jsonl. Optional zero-based item indices preserve full project IDs.",false,json!({"items":{"type":"array","items":index,"minItems":1,"uniqueItems":true},"include_alternates":{"type":"boolean","default":false,"description":"Also render every alternate. Index rows identify alternates starting at zero."},"all_variations":{"type":"boolean","default":false},"camera_slot":camera_slot,"project":path,"destination":path}),&["project","destination"]),
    tool("export_turntable","Export a 60-frame, 512x512 turntable GIF. Item and optional texture variation are zero-based; camera angles are radians.",false,json!({"camera_slot":camera_slot,"project":path,"item":index,"variation":index,"entry":index,"lod":index,"alternate":alternate_model,"destination":path,"background":backdrop,"transparent":{"type":"boolean","default":false},"yaw":{"type":"number","minimum":-std::f64::consts::TAU,"maximum":std::f64::consts::TAU},"pitch":{"type":"number","minimum":-1.57,"maximum":1.57},"zoom":{"type":"number","minimum":0.1,"maximum":8}}),&["project","item","destination"]),
    tool("recover_durty_shop","Preview shop recovery for Durty garments with identical FiveM models and textures. Supply destination to fill default prices, stores and restrictions in a new project copy.",false,json!({"project":path,"source":path,"destination":path}),&["project","source"]),
    tool("recover_durty_flags","Preview missing known drawable flags on unreviewed Durty garments from identical FiveM models in one resource or a parent folder. Conflicting matches are skipped. Supply destination to add flags to a managed copy. Review state is preserved.",false,json!({"project":path,"source":path,"destination":path}),&["project","source"]),
    tool("recover_durty_audio","Recover Durty audio from a FiveM resource or parent folder. Conflicting matches are skipped. Omit destination to preview; matched audio is saved into a new managed project folder when destination is supplied.",false,json!({"project":path,"source":path,"destination":path}),&["project","source"]),
    tool("list_garment_tags","List garment tag names and membership counts, including declared tags without members.",true,json!({"project":path}),&["project"]),
    tool("list_garment_groups","List garment group names and membership counts.",true,json!({"project":path}),&["project"]),
    tool("create_garment_group","Declare an unused garment group in a new managed revision.",false,json!({"project":path,"group":path,"destination":path}),&["project","group","destination"]),
    tool("set_tag_build_rule","Save build rules for a tag in a new managed revision. Provide at least one rule value. Applies to full FiveM add-on builds.",false,json!({"project":path,"tag":path,"remove_from_build":{"type":"boolean"},"keep_as_empty_slot":{"type":"boolean"},"omit_shop":{"type":"boolean"},"omit_alternate_variations":{"type":"boolean"},"omit_creature":{"type":"boolean"},"omit_first_person":{"type":"boolean"},"omit_clothes_dump":{"type":"boolean"},"destination":path}),&["project","tag","destination"]),
    tool("create_garment_tag","Declare an unused garment tag in a new managed revision.",false,json!({"project":path,"tag":path,"destination":path}),&["project","tag","destination"]),
    tool("rename_garment_tag","Rename or merge a tag throughout a new managed revision. An empty new_name removes it. Game behavior tags cannot be edited here.",false,json!({"project":path,"tag":path,"new_name":{"type":"string"},"destination":path}),&["project","tag","new_name","destination"]),
    tool("rename_garment_group","Rename a garment group in a new managed project revision. An empty new_name clears membership.",false,json!({"project":path,"group":{"type":"string"},"new_name":{"type":"string"},"destination":path}),&["project","group","new_name","destination"]),
    tool("preview_duplicate_merge","Preview a compatible duplicate merge without changing the project. Zero-based items and keep. Pages mappings, drawable changes and outfit references independently using the same offset and limit.",true,json!({"project":path,"items":{"type":"array","minItems":2,"uniqueItems":true,"items":index},"keep":index,"offset":index,"limit":{"type":"integer","minimum":1,"maximum":500}}),&["project","items","keep"]),
    tool("merge_duplicate_models","Merge selected identical models into a new project copy with merge-impact.json. Honours keep-IDs reservations. Use zero-based rows and include keep in items. Keeps its textures first, then distinct variations in project order.",false,json!({"project":path,"destination":path,"items":{"type":"array","minItems":2,"uniqueItems":true,"items":index},"keep":index}),&["project","destination","items","keep"]),
    tool("merge_projects","Merge a vcloth, project ZIP, FiveM ZIP, Durty v5 or grzy save or project folder into a new managed folder. Durty and grzy JSON saves require root; Durty folders default root to their data subfolder when present; grzy folders default root to that folder. Keeps the first project settings.",false,json!({"expected_revision":expected_revision,"project":path,"other":path,"destination":path,"root":path,"relocate":{"type":"boolean"},"durty_items":durty_rows,"grzy_items":grzy_rows,"reserve_locked":{"type":"boolean","description":"Omit locked garments and reserve their IDs with blanks made from unlocked matching models."},"allow_original_names":{"type":"boolean"}}),&["project","other","destination"]),
    tool("set_project_details","Create a new managed revision updating details and texture size limits. Omitted fields are kept. Empty strings clear details; null clears limits. Map limits are diffuse, normal and specular.",false,json!({"project":path,"destination":path,"title":{"type":"string","maxLength":128},"author":{"type":"string","maxLength":128},"version":{"type":"string","maxLength":64},"notes":{"type":"string","maxLength":4096},"texture_limit":{"enum":[null,512,1024,2048]},"mute_ytd_advice":{"type":"boolean"},"mute_embedded_advice":{"type":"boolean"},"map_limits":{"type":"array","minItems":3,"maxItems":3,"items":{"enum":[null,512,1024,2048,4096]},"description":"Diffuse, normal and specular ceilings; null resets each ceiling."}}),&["project","destination"]),
    tool("export_catalog","Write FiveM collection assignments, selectable texture IDs with prices, stores and restrictions, tattoo presets, translations and GXT2 files into a new directory.",false,json!({"project":path,"name":path,"destination":path}),&["project","name","destination"]),
    tool("import_translations","Import an edited translations.json into a new project revision, preserving the original.",false,json!({"project":path,"name":path,"translations":path,"destination":path}),&["project","name","translations","destination"]),
    tool("check_project","Audit a saved project for FiveM by default. Full FiveM add-on audits apply saved Remove from the build rules. Up to 500 findings per page. Total matches the severity filter. Errors, warnings and validity cover all findings. Pass report_id to page cached findings without re-reading assets, or refresh:true to force a fresh scan.",true,json!({"project":path,"items":{"type":"array","items":index,"uniqueItems":true,"minItems":1,"description":"Zero-based garment selection plus linked switches. Excludes tattoos."},"offset":index,"limit":{"type":"integer","minimum":1,"maximum":500},"severity":{"type":"string","enum":["all","error","warning"]},"report_id":{"type":"string","minLength":1,"maxLength":64,"description":"Opaque audit report handle returned by a prior check_project call."},"refresh":{"type":"boolean","description":"Force a fresh audit instead of reusing a cached report for this project revision."}}),&["project"]),
    tool("preview_build","Stage an export in temporary storage and list output paths, byte sizes and SHA-256 hashes without publishing. Use next_offset and preview_id to page without rebuilding.",true,json!({"project":path,"preview_id":{"type":"string","minLength":1,"maxLength":64,"description":"Opaque staged export handle returned by a prior preview_build call."},"refresh":{"type":"boolean","description":"Force a fresh staged export instead of reusing a cached preview."},"resource_size_cap_bytes":{"type":"integer","minimum":1},"split_collections":{"type":"boolean","description":"FiveM only. Write separate resources inside the named folder. Collections linked by switches or hair rules stay together."},"single_player_order":{"type":"integer","minimum":0,"maximum":u32::MAX,"description":"Override setup2.xml order for single-player DLC."},"collection_name":{"type":"string","maxLength":48,"pattern":"^[a-zA-Z0-9_-]*$"},"female_collection_name":{"type":"string","maxLength":48,"pattern":"^[a-zA-Z0-9_-]*$"},"inspector":{"type":"boolean","description":"FiveM inspector and JSON info dumps. Includes tags, translations and shop details."},"group_folders":{"type":"boolean","description":"Use stream/[gender]/group/category folders for FiveM. Overrides category_folders."},"clothes_dump":{"type":"boolean","description":"Write Durty clothes_dump.json for FiveM add-ons; global IDs assume Durty v5 build preset 75 without other custom packs."},"tattoo_outputs":{"type":"array","items":{"type":"string","enum":["xn_qb","illenium","esx","rcore","menyoo"]},"uniqueItems":true},"tattoos_dump":{"type":"boolean","description":"Write Durty tattoos_dump.json for FiveM tattoos and badges."},"category_folders":{"type":"boolean","description":"Override saved FiveM stream grouping by clothing category."},"enhanced_folder":{"type":"string","minLength":1,"description":"Optional folder of matching Enhanced assets for paired FiveM output."},"items":{"type":"array","items":index,"uniqueItems":true,"minItems":1,"description":"Zero-based garment selection plus linked switches. Excludes tattoos."},"name":path,"target":{"type":"string","enum":["fivem","altv","ragemp","single_player"]},"offset":index,"limit":{"type":"integer","minimum":1,"maximum":500}}),&["project","name"]),
    tool("build_project","Audit and export to a new directory. FiveM is the default. Other targets support Legacy clothing add-ons, tattoos, badges and makeup replacements.",false,json!({"project":path,"resource_size_cap_bytes":{"type":"integer","minimum":1},"split_collections":{"type":"boolean","description":"FiveM only. Write separate resources inside the named folder. Collections linked by switches or hair rules stay together."},"single_player_order":{"type":"integer","minimum":0,"maximum":u32::MAX,"description":"Override setup2.xml order for single-player DLC."},"collection_name":{"type":"string","maxLength":48,"pattern":"^[a-zA-Z0-9_-]*$"},"female_collection_name":{"type":"string","maxLength":48,"pattern":"^[a-zA-Z0-9_-]*$"},"inspector":{"type":"boolean","description":"FiveM inspector and JSON info dumps. Includes tags, translations and shop details."},"group_folders":{"type":"boolean","description":"Use stream/[gender]/group/category folders for FiveM. Overrides category_folders."},"clothes_dump":{"type":"boolean","description":"Write Durty clothes_dump.json for FiveM add-ons; global IDs assume Durty v5 build preset 75 without other custom packs."},"tattoo_outputs":{"type":"array","items":{"type":"string","enum":["xn_qb","illenium","esx","rcore","menyoo"]},"uniqueItems":true},"tattoos_dump":{"type":"boolean","description":"Write Durty tattoos_dump.json for FiveM tattoos and badges."},"category_folders":{"type":"boolean","description":"Override saved FiveM stream grouping by clothing category."},"enhanced_folder":{"type":"string","minLength":1,"description":"Optional folder of matching Enhanced assets for paired FiveM output."},"items":{"type":"array","items":index,"uniqueItems":true,"minItems":1,"description":"Zero-based garment selection plus linked switches. Excludes tattoos."},"output":path,"name":path,"target":{"type":"string","enum":["fivem","altv","ragemp","single_player"]}}),&["project","output","name"]),
    tool("verify_resource","Inspect a FiveM resource or a complete split or paired export folder offline. Compare streams and metadata.",true,json!({"source":path}),&["source"]),
    tool("inspect_drawable","List model detail levels with vertex and triangle counts per level, UV statistics and names in the selected texture dictionary.",true,json!({"project":path,"item":index,"texture":index,"lod":index,"alternate":alternate_model}),&["project","item"]),
    tool("uv_template","Return the selected drawable UV template as a transparent PNG.",true,json!({"project":path,"item":index,"lod":index,"alternate":alternate_model}),&["project","item"]),
    tool("repack_uv","Pack UV islands or remove unused UV bands in a Legacy single-UV garment, its alternate models and texture dictionaries. Save a separate managed project in a new folder.",false,json!({"project":path,"item":index,"destination":path,"texture_limit":{"type":"integer","enum":[512,1024,2048],"description":"Cap the longest texture edge in pixels and apply alpha-aware compression to the repacked garment. Omit to keep original dimensions."}}),&["project","item","destination"]),
    tool("check_server","Compare a temporary FiveM export with a local resources folder. Returns file collisions, shared drawable IDs, byte and YMT counts and budget warnings. Enhanced scans without counterparts estimate planned sizes from Legacy.",true,json!({"project":path,"source":path,"name":path,"enhanced":{"type":"boolean"},"enhanced_folder":path,"split_collections":{"type":"boolean"}}),&["project","source","name"]),
    tool("save_outfit","Create a new desktop .voutfit from a project garment and optional marked layers. Indices start at zero.",false,outfit::schema(),&["project","destination","item"]),
    tool("export_outfit_turntable","Export a saved .voutfit as a 60-frame 512x512 GIF. Set available_only to skip missing garments. Choose a new .gif filename.",false,json!({"project":path,"outfit":path,"available_only":{"type":"boolean","default":false},"destination":path,"background":backdrop,"transparent":{"type":"boolean","default":false}}),&["project","outfit","destination"]),
    tool("preview_outfit","Render a saved .voutfit as a square PNG using its camera, appearance and visible layers. Set available_only to skip missing garments.",true,json!({"project":path,"outfit":path,"available_only":{"type":"boolean","default":false},"size":{"type":"integer","minimum":128,"maximum":2048,"default":512},"background":backdrop,"transparent":{"type":"boolean","default":false}}),&["project","outfit"]),
    tool("preview_item","Render a project item as PNG. Item, texture variation, dictionary entry and LOD use zero-based indices.",true,json!({"camera_slot":camera_slot,"width":edge,"height":edge,"background":backdrop,"transparent":{"type":"boolean","default":true},"project":path,"item":index,"texture":index,"entry":index,"lod":index,"alternate":alternate_model}),&["project","item"])
    ]})
}

fn create_directory(target: &Path, write: impl FnOnce(&Path) -> Result<()>) -> Result<()> {
    let absolute = std::path::absolute(target)?;
    ensure!(
        !target.try_exists()? && !target.is_symlink(),
        "Destination already exists"
    );
    let stage = tempfile::tempdir_in(absolute.parent().context("Missing destination parent")?)?;
    write(stage.path())?;
    ensure!(
        !target.try_exists()? && !target.is_symlink(),
        "Destination already exists"
    );
    project::publish_directory(stage.path(), target)?;
    Ok(())
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct TextureReplacement {
    index: usize,
    path: std::path::PathBuf,
    entry: Option<usize>,
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Replacement {
    index: usize,
    path: std::path::PathBuf,
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct TextureMove {
    from: usize,
    to: usize,
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct ShopPrice {
    texture: usize,
    price: u32,
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct TextureLabel {
    texture: usize,
    name: String,
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct ShopStore {
    texture: usize,
    store: String,
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct ShopRestrictions {
    texture: usize,
    tags: Vec<String>,
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct LensEdit {
    texture: Option<usize>,
    name: Option<String>,
    intensity: Option<f32>,
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct EmbeddedEdit {
    name: String,
    path: Option<std::path::PathBuf>,
    new_name: Option<String>,
    alternate: Option<usize>,
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct ShaderEdit {
    index: usize,
    intensity: Option<f32>,
    falloff: Option<f32>,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct SwitchEdit {
    source: usize,
    alternate: u8,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Edit {
    auto_compress_imports: Option<bool>,
    detach_alternate: Option<u8>,
    conditional_switch: Option<SwitchEdit>,
    first_person_mask: Option<pack::FirstPersonMask>,
    #[serde(default)]
    clear_first_person_mask: bool,
    collection: Option<String>,
    lens: Option<LensEdit>,
    shaders: Option<Vec<ShaderEdit>>,
    shader_alternate: Option<usize>,
    embedded_textures: Option<Vec<EmbeddedEdit>>,
    shop_restrictions: Option<ShopRestrictions>,
    shop_store: Option<ShopStore>,
    shop_price: Option<ShopPrice>,
    texture_label: Option<TextureLabel>,
    replace_model: Option<std::path::PathBuf>,
    replace_texture: Option<TextureReplacement>,
    replace_alternate: Option<Replacement>,
    attach_alternate: Option<std::path::PathBuf>,
    first_person_alt: Option<u8>,
    replace_physics: Option<std::path::PathBuf>,
    #[serde(default)]
    detach_physics: bool,
    move_texture: Option<TextureMove>,
    project: String,
    destination: std::path::PathBuf,
    item: usize,
    tags: Option<Vec<String>>,
    gender: Option<String>,
    slot: Option<String>,
    detach_texture: Option<usize>,
    attach_texture: Option<std::path::PathBuf>,
    move_to: Option<usize>,
}

fn edit(e: Edit) -> Result<Value> {
    let source_file = project_file(&e.project)?;
    let mut p = project::open(&source_file)?;
    if let Some(enabled) = e.auto_compress_imports {
        p.auto_compress_imports = enabled;
    }
    ensure!(
        e.auto_compress_imports.is_some()
            || e.shop_restrictions.is_some()
            || e.shop_store.is_some()
            || e.shop_price.is_some()
            || e.texture_label.is_some()
            || e.tags.is_some()
            || e.first_person_mask.is_some()
            || e.clear_first_person_mask
            || e.collection.is_some()
            || e.lens.is_some()
            || e.shaders.is_some()
            || e.embedded_textures.is_some()
            || e.replace_model.is_some()
            || e.replace_texture.is_some()
            || e.detach_alternate.is_some()
            || e.conditional_switch.is_some()
            || e.replace_alternate.is_some()
            || e.attach_alternate.is_some()
            || e.first_person_alt.is_some()
            || e.replace_physics.is_some()
            || e.detach_physics
            || e.move_texture.is_some()
            || e.gender.is_some()
            || e.slot.is_some()
            || e.detach_texture.is_some()
            || e.attach_texture.is_some()
            || e.move_to.is_some(),
        "Specify at least one edit"
    );
    if e.shader_alternate.is_some() {
        ensure!(e.shaders.is_some(), "shader_alternate requires shaders");
        ensure!(
            e.detach_alternate.is_none()
                && e.replace_alternate.is_none()
                && e.attach_alternate.is_none(),
            "Edit alternate shaders separately from alternate file changes"
        );
    }
    if let Some(index) = e.detach_alternate {
        pack::remove_alternate(
            &mut p.items,
            e.item,
            index
                .checked_add(1)
                .context("Alternate index exceeds 254")?,
        )?;
    }
    let item = p.items.get_mut(e.item).context("Item out of range")?;
    if let Some(tags) = e.tags {
        item.tags.retain(|tag| crate::bulk::reserved(tag));
        for tag in tags {
            let tag = tag.trim().to_owned();
            ensure!(
                !tag.is_empty()
                    && !crate::bulk::reserved(&tag)
                    && !item.tags.iter().any(|t| t.eq_ignore_ascii_case(&tag)),
                "Empty, reserved or duplicate tag"
            );
            item.tags.push(tag);
        }
    }
    if let Some(gender) = e.gender {
        ensure!(
            matches!(gender.as_str(), "male" | "female"),
            "Invalid gender"
        );
        item.gender = gender;
    }
    if let Some(collection) = e.collection {
        ensure!(p.addon, "Collections require add-on mode");
        if !collection.is_empty() {
            pack::validate_name(&collection)?;
        }
        item.collection = collection.to_ascii_lowercase();
    }
    if e.clear_first_person_mask {
        ensure!(
            e.first_person_mask.is_none(),
            "Choose either set or clear first-person mask"
        );
        item.set_first_person_mask(None)?;
    }
    if let Some(slot) = e.slot {
        item.change_slot(&slot)?;
    }
    if let Some(mask) = e.first_person_mask {
        ensure!(
            p.addon && !item.reserved_drawable,
            "Select an add-on hat or glasses"
        );
        mask.check_assets(|_| {})?;
        item.set_first_person_mask(Some(mask))?;
    }
    use pack::Asset;
    ensure!(
        !e.detach_physics || e.replace_physics.is_none(),
        "Choose either replace or detach physics"
    );
    if let Some(path) = e.replace_model {
        pack::replace(item, Asset::Model, &path)?;
    }
    let shader_dir;
    if let Some(edits) = e.shaders {
        ensure!(!item.reserved_drawable, "Cannot edit a reserved drawable");
        ensure!(
            (1..=512).contains(&edits.len()),
            "Supply 1 to 512 shader edits"
        );
        let model = match e.shader_alternate {
            Some(index) => item
                .alternates
                .get_mut(index)
                .context("Alternate index out of range")?,
            None => &mut item.model,
        };
        let source = Path::new(model);
        let mut material = crate::preview::material::Material::open(source)?;
        let mut seen = std::collections::BTreeSet::new();
        for edit in edits {
            ensure!(seen.insert(edit.index), "Duplicate shader index");
            ensure!(
                edit.intensity.is_some() || edit.falloff.is_some(),
                "Specify intensity or falloff"
            );
            let pair = material
                .values
                .get_mut(edit.index)
                .context("Shader index out of range")?;
            if let Some(v) = edit.intensity {
                pair[0] = v;
            }
            if let Some(v) = edit.falloff {
                pair[1] = v;
            }
        }
        shader_dir = tempfile::tempdir()?;
        let output = shader_dir
            .path()
            .join(source.file_name().context("Missing model name")?);
        material.save(&output)?;
        *model = output.to_string_lossy().into_owned();
    }
    if let Some(change) = e.replace_alternate {
        pack::replace(item, Asset::Alternate(change.index), &change.path)?;
    }
    if let Some(path) = e.attach_alternate {
        ensure!(
            item.alternates.is_empty() || p.addon,
            "Multiple alternates require add-on mode"
        );
        pack::replace(item, Asset::AddAlternate, &path)?;
    }
    if let Some(selected) = e.first_person_alt {
        ensure!(
            usize::from(selected) <= item.alternates.len(),
            "First-person alternate {selected} is unavailable"
        );
        item.first_person_alt = Some(selected);
    }
    if let Some(path) = e.replace_physics {
        pack::replace(item, Asset::Physics, &path)?;
    }
    if e.detach_physics {
        item.physics.take().context("No physics attached")?;
    }
    if let Some(change) = e.shop_restrictions {
        ensure!(p.addon, "Shop restrictions require add-on mode");
        item.set_restrictions(change.texture, &change.tags)?;
    }
    if let Some(change) = e.shop_store {
        ensure!(p.addon, "Stores require add-on mode");
        item.set_store(change.texture, &change.store)?;
    }
    if let Some(change) = e.shop_price {
        ensure!(p.addon, "Shop entries require add-on mode");
        item.set_shop_price(change.texture, change.price)?;
    }
    if let Some(change) = e.texture_label {
        item.set_texture_label(change.texture, &change.name)?;
    }
    let _replacement_dir = if let Some(change) = e.replace_texture {
        item.replace_variation(change.index, &change.path, change.entry)?
    } else {
        None
    };
    if let Some(change) = e.move_texture {
        item.move_texture(change.from, change.to)?;
    }
    let mut scratch = None;
    if let Some(i) = e.detach_texture {
        ensure!(i < item.textures.len(), "Texture out of range");
        if p.keep_ids_on_remove {
            let dir = tempfile::tempdir()?;
            item.reserve_texture(i, false, dir.path(), p.addon)?;
            scratch = Some(dir);
        } else {
            item.remove_texture(i)?;
        }
    }
    let mut generated = None;
    if let Some(mut file) = e.attach_texture {
        if file.extension().is_some_and(|ext| {
            ["png", "jpg", "jpeg", "dds"]
                .iter()
                .any(|kind| ext.eq_ignore_ascii_case(kind))
        }) {
            let tmp = tempfile::tempdir()?;
            let output = tmp.path().join("variation.ytd");
            if let Some(base) = item.textures.first() {
                let path = Path::new(base);
                ensure!(
                    crate::texture::TextureEditor::entries(path)?.len() == 1,
                    "Choose a YTD for multi-entry dictionaries"
                );
                crate::texture::TextureEditor::import_variation(path, 0, &file, &output)?;
            } else {
                let diffuse =
                    crate::preview::Preview::missing_clothing_diffuse(Path::new(&item.model))?
                        .context("No unique diffuse map. Attach a matching YTD first")?;
                crate::texture::write_clothing_ytd(&file, &diffuse, &output)?;
            }
            generated = Some(tmp);
            file = output;
        }
        crate::texture::TextureEditor::open(&file)?;
        item.attach_variation(&file, p.addon && p.fill_reserved_ids, p.addon)?;
    }
    let embedded_dir;
    if let Some(changes) = e.embedded_textures {
        use std::collections::BTreeMap;
        ensure!(!item.reserved_drawable, "Cannot edit a reserved drawable");
        ensure!(
            (1..=512).contains(&changes.len()),
            "Supply 1 to 512 embedded texture edits"
        );
        let mut groups = BTreeMap::new();
        for edit in changes {
            ensure!(
                edit.path.is_some() || edit.new_name.is_some(),
                "Supply path or new_name"
            );
            let (paths, names) = groups
                .entry(edit.alternate)
                .or_insert_with(|| (BTreeMap::new(), BTreeMap::new()));
            ensure!(
                !edit.name.trim().is_empty()
                    && !paths.contains_key(&edit.name)
                    && !names.contains_key(&edit.name),
                "Empty or duplicate embedded texture name"
            );
            if let Some(path) = edit.path {
                paths.insert(edit.name.clone(), path);
            }
            if let Some(name) = edit.new_name {
                names.insert(edit.name, name);
            }
        }
        embedded_dir = tempfile::tempdir()?;
        for (n, (alternate, (replacements, renames))) in groups.into_iter().enumerate() {
            let model = match alternate {
                None => &mut item.model,
                Some(index) => item
                    .alternates
                    .get_mut(index)
                    .context("Alternate index out of range")?,
            };
            let source = Path::new(model);
            let folder = embedded_dir.path().join(n.to_string());
            std::fs::create_dir(&folder)?;
            let output = folder.join(source.file_name().context("Missing model name")?);
            crate::texture::edit_embedded_copy(source, &output, &replacements, &renames)?;
            *model = output.to_string_lossy().into_owned();
            crate::texture::remap_settings(item, alternate, &renames);
        }
    }
    if let Some(lens) = e.lens {
        ensure!(
            lens.name.is_some() == lens.intensity.is_some(),
            "Supply both name and intensity or neither"
        );
        ensure!(
            p.addon || lens.name.is_none(),
            "First-person effects require an add-on project"
        );
        item.apply_lens(lens.texture, lens.name.as_deref().zip(lens.intensity))?;
    }
    if let Some(rule) = e.conditional_switch {
        ensure!(
            p.addon || rule.alternate == 0,
            "Conditional switches require add-on mode"
        );
        pack::set_conditional_switch(
            &mut p.items,
            rule.source,
            e.item,
            rule.alternate,
            rule.alternate != 0,
        )?;
    }
    pack::conditional_switches(&p.items)?;
    if let Some(to) = e.move_to {
        ensure!(to < p.items.len(), "Move index out of range");
        let moved = p.items.remove(e.item);
        p.items.insert(to, moved);
    }
    create_directory(&e.destination, |stage| {
        project::stage_revision(stage, p, &source_file)
    })?;
    drop(generated);
    drop(scratch);
    Ok(json!({"project":e.destination.join("pack.vcloth"),"item":e.move_to.unwrap_or(e.item)}))
}

fn migration_selection<'a>(
    args: &Value,
    indices: Option<&'a [usize]>,
) -> Result<Option<crate::durty_picker::Selection<'a>>> {
    let reviewed = if let Some(value) = args.get("expected_revision") {
        let token = value
            .as_str()
            .context("Expected string expected_revision")?;
        ensure!(
            token.len() == 64
                && token
                    .bytes()
                    .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f')),
            "expected_revision must contain 64 lowercase hexadecimal digits"
        );
        let mut digest = [0; 32];
        for (i, byte) in digest.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&token[i * 2..i * 2 + 2], 16)?;
        }
        Some(digest)
    } else {
        None
    };
    Ok((indices.is_some() || reviewed.is_some())
        .then_some(crate::durty_picker::Selection { indices, reviewed }))
}

fn migration_page(
    args: &Value,
    read: impl FnOnce(Option<&mut [u8; 32]>) -> Result<Value>,
) -> Result<Value> {
    let selection = migration_selection(args, None)?;
    let include = args
        .get("include_revision")
        .map_or(Some(false), Value::as_bool)
        .context("Expected boolean include_revision")?;
    if !include && selection.is_none() {
        return read(None);
    }
    let mut digest = [0; 32];
    let mut page = read(Some(&mut digest))?;
    if let Some(selection) = selection {
        selection.verify(|| Ok(digest))?;
    }
    let hex = sha2::digest::Output::<sha2::Sha256>::from(digest);
    page["source_revision"] = Value::String(format!("{hex:x}"));
    Ok(page)
}

fn read_durty(
    scratch: &Path,
    source: &Path,
    args: &Value,
    defer: bool,
) -> Result<(project::Project, usize, crate::dct::Report)> {
    let allow = match args.get("allow_original_names") {
        None => false,
        Some(value) => value
            .as_bool()
            .context("Expected boolean allow_original_names")?,
    };
    let folder_save = crate::dct::folder_save(source)?;
    let resolved = folder_save.as_deref().unwrap_or(source);
    let folder_root = if args.get("root").is_none() {
        if folder_save.is_some() {
            Some(crate::dct::asset_root(source)?)
        } else {
            crate::dct::backup_root(source)?
        }
    } else {
        None
    };
    let root = if crate::dct::archived(resolved) {
        scratch
    } else if let Some(root) = folder_root.as_deref() {
        root
    } else {
        Path::new(
            args["root"]
                .as_str()
                .context("Choose an asset root for the loose project")?,
        )
    };
    let reserve_locked = args
        .get("reserve_locked")
        .map(|v| v.as_bool().context("Expected boolean reserve_locked"))
        .transpose()?
        .unwrap_or(false);
    let indices: Option<Vec<usize>> = args
        .get(if defer { "items" } else { "durty_items" })
        .cloned()
        .map(serde_json::from_value)
        .transpose()?;
    let (project, matched, report) = crate::dct::read_for_import(
        resolved,
        root,
        scratch,
        allow,
        defer,
        reserve_locked,
        migration_selection(args, indices.as_deref())?,
    )?;
    ensure!(
        allow || matched == 0,
        "{matched} files require original filename matching. Verify the asset folder and enable allow_original_names."
    );
    Ok((project, matched, report))
}

fn enhanced_folder(args: &Value) -> Result<Option<&Path>> {
    args.get("enhanced_folder")
        .map(|v| {
            let path = Path::new(
                v.as_str()
                    .filter(|s| !s.trim().is_empty())
                    .context("Expected an Enhanced folder path")?,
            );
            ensure!(
                path.is_dir(),
                "Choose a folder containing matching Enhanced assets."
            );
            Ok(path)
        })
        .transpose()
}

fn selected_project(
    p: project::Project,
    args: &Value,
) -> Result<(project::Project, Option<Vec<usize>>)> {
    Ok(if let Some(value) = args.get("items") {
        let indices: Vec<usize> = serde_json::from_value(value.clone())?;
        let marked = indices
            .iter()
            .copied()
            .collect::<std::collections::BTreeSet<_>>();
        ensure!(marked.len() == indices.len(), "Repeated garment index");
        let (subset, selected) = p.build_selection(&marked)?;
        (subset, Some(selected))
    } else {
        (p, None)
    })
}

fn project_file(input: &str) -> Result<std::path::PathBuf> {
    let path = Path::new(input);
    if path.is_dir() {
        project::in_folder(path)?.context("No .vcloth project in this folder")
    } else {
        Ok(path.to_owned())
    }
}

fn page_args(args: &Value, default: u64, max: u64) -> Result<(u64, u64)> {
    ensure!(
        args.get("output").is_none(),
        "Previews do not take an output folder"
    );
    let number = |key: &str, fallback| match args.get(key) {
        None => Ok(fallback),
        Some(value) => value
            .as_u64()
            .with_context(|| format!("Expected a nonnegative integer for {key}")),
    };
    let limit = number("limit", default)?;
    ensure!(
        (1..=max).contains(&limit),
        "Choose a limit from 1 to {max}."
    );
    Ok((number("offset", 0)?, limit))
}

fn render_model<'a>(item: &'a pack::Item, args: &Value) -> Result<&'a Path> {
    let Some(value) = args.get("alternate") else {
        return Ok(Path::new(&item.model));
    };
    let index = value
        .as_u64()
        .and_then(|v| usize::try_from(v).ok())
        .context("Expected nonnegative alternate")?;
    item.alternates
        .get(index)
        .map(Path::new)
        .context("Alternate index out of range")
}

fn background(args: &Value) -> Result<crate::preview::Backdrop> {
    args.get("background")
        .cloned()
        .map(serde_json::from_value)
        .transpose()
        .context("Choose studio, gray, white or black")
        .map(Option::unwrap_or_default)
}

// The viewport already fits the projected garment to 91% of the limiting edge.
const DEFAULT_PREVIEW_CAMERA: [f32; 3] = [0.35, 0.1, 1.0];

fn render_camera(p: &project::Project, args: &Value) -> Result<project::SavedCamera> {
    let Some(slot) = args.get("camera_slot") else {
        return Ok(project::SavedCamera {
            garment_focus: false,
            angles_zoom: DEFAULT_PREVIEW_CAMERA,
            pan: [0.; 2],
        });
    };
    ensure!(
        ["yaw", "pitch", "zoom"]
            .iter()
            .all(|key| args.get(*key).is_none()),
        "Use a saved camera or explicit angles separately"
    );
    let camera = match slot.as_u64() {
        Some(1) => p.camera,
        Some(n @ 2..=3) => p.detail_views[n as usize - 2],
        _ => anyhow::bail!("Expected camera_slot from 1 to 3"),
    }
    .with_context(|| format!("Camera view {slot} is empty"))?;
    camera.validate()?;
    Ok(camera)
}

fn call(params: &Value) -> Result<Value> {
    let args = &params["arguments"];
    let string = |key: &str| {
        args[key]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .with_context(|| format!("Expected nonempty {key}"))
    };
    let text = |value: Value| Ok(json!({"type":"text","text":value.to_string()}));
    let name = params["name"].as_str().context("Missing tool name")?;
    let _snapshot =
        matches!(name, "build_project" | "export_resource_zip").then(crate::snapshot::begin);
    if name == "repair_project" {
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Repair {
            project: String,
            source: std::path::PathBuf,
            #[serde(default)]
            additional_sources: Vec<std::path::PathBuf>,
            destination: Option<std::path::PathBuf>,
        }
        let request: Repair = serde::Deserialize::deserialize(args)?;
        ensure!(
            !request.project.trim().is_empty() && !request.source.as_os_str().is_empty(),
            "Choose a project and replacement folder"
        );
        let file = project_file(&request.project)?;
        let mut roots = vec![request.source];
        roots.extend(request.additional_sources);
        let (repaired, count) = project::relink_folders(&file, &roots)?;
        let audit = crate::audit::page(&repaired, 0, 100, None)?;
        let mut report = json!({"relinked":count,"garments":repaired.items.len(),"tattoos":repaired.tattoos.len(),"audit":audit});
        if let Some(dest) = request.destination {
            ensure!(!dest.as_os_str().is_empty(), "Choose a new folder");
            create_directory(&dest, |stage| {
                project::stage_revision(stage, repaired, &file)
            })?;
            report["project"] = json!(dest.join("pack.vcloth"));
        }
        return text(report);
    }
    if name == "snapshot_project" {
        let source = project_file(string("project")?)?;
        let dest = Path::new(string("destination")?);
        let saved = project::open(&source)?;
        let count = saved.items.len();
        create_directory(dest, |stage| project::stage_revision(stage, saved, &source))?;
        return text(json!({"project":dest.join("pack.vcloth"), "count":count}));
    }
    if name == "list_project_backups" {
        let source = project_file(string("project")?)?;
        return text(json!({"backups":project::backups::inventory(&source)?}));
    }
    if name == "restore_project_backup" {
        let source = project_file(string("project")?)?;
        let depth = usize::try_from(
            args["depth"]
                .as_u64()
                .context("Expected integer backup depth")?,
        )?;
        let digest = string("sha256")?;
        let target = Path::new(string("destination")?);
        let snapshot = project::backups::restore_checked(&source, depth, Some(digest))?;
        create_directory(target, |stage| {
            project::stage_revision(stage, snapshot, &source)
        })?;
        return text(json!({"project":target.join("pack.vcloth"),"depth":depth,"sha256":digest}));
    }
    if name == "list_project_revisions" {
        let revisions = project::revisions(Path::new(string("root")?))?;
        return text(
            json!({"latest":revisions.last().copied().unwrap_or(0),"revisions":revisions}),
        );
    }
    if name == "publish_project_revision" {
        let expected = args["expected"]
            .as_u64()
            .context("Expected nonnegative integer expected")?;
        let source = project_file(string("project")?)?;
        let p = project::open(&source)?;
        let revision =
            project::publish_revision(Path::new(string("root")?), &p, expected, &source)?;
        return text(json!({"revision":revision}));
    }
    if name == "checkout_project_revision" {
        let revision = args
            .get("revision")
            .map(|v| v.as_u64().context("Expected nonnegative integer revision"))
            .transpose()?;
        let (revision, project) = project::checkout(
            Path::new(string("root")?),
            revision,
            Path::new(string("destination")?),
        )?;
        return text(json!({"revision":revision,"project":project}));
    }
    if matches!(
        name,
        "export_project_zip" | "import_project_zip" | "export_resource_zip"
    ) {
        return text(archives::call(name, args)?);
    }
    if name == "set_texture_encoding" {
        return text(encoding::run(args)?);
    }
    if name == "reserve_slots" {
        return text(slots::run(args)?);
    }
    if name == "edit_makeup" {
        return text(makeup::run(args)?);
    }
    if name == "makeup_folder" {
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Request {
            source: std::path::PathBuf,
            destination: std::path::PathBuf,
            action: String,
        }
        let r: Request = serde::Deserialize::deserialize(args)?;
        if r.action == "png_only" {
            let count = crate::extras::makeup_pngs(&r.source, &r.destination)?;
            return text(json!({"count":count,"destination":r.destination}));
        }
        ensure!(
            matches!(r.action.as_str(), "extract" | "build"),
            "Use extract or build"
        );
        let count = crate::extras::makeup_folder(&r.source, &r.destination, r.action == "extract")?;
        return text(json!({"count":count,"destination":r.destination}));
    }
    if name == "edit_tattoo" {
        return text(ink::run(args)?);
    }
    if name == "bulk_edit_project" {
        return text(bulk::run(args)?);
    }
    if name == "resource_report" {
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Resource {
            project: String,
            name: Option<String>,
        }
        let (offset, limit) = page_args(args, 100, 500)?;
        let resources: Vec<Resource> = serde_json::from_value(args["resources"].clone())?;
        ensure!(
            (1..=64).contains(&resources.len()),
            "Choose 1 to 64 projects"
        );
        let mut loaded = Vec::new();
        let mut names = Vec::new();
        let mut seen = std::collections::BTreeSet::new();
        for resource in resources {
            ensure!(!resource.project.trim().is_empty(), "Missing project");
            if let Some(name) = &resource.name {
                pack::validate_name(name)?;
            }
            let path = project_file(&resource.project)?;
            crate::grzy::local(&path)?;
            ensure!(
                seen.insert(path.canonicalize()?),
                "Choose each project only once"
            );
            loaded.push((path.clone(), project::open_for_report(&path)?));
            names.push(resource.name);
        }
        let inputs: Vec<_> = loaded
            .iter()
            .map(|(path, project)| crate::resource_report::ProjectInput { path, project })
            .collect();
        let view = args
            .get("view")
            .cloned()
            .map(serde_json::from_value)
            .transpose()?
            .unwrap_or_default();
        return text(crate::resource_report::page(
            &inputs, &names, view, offset, limit,
        )?);
    }
    if name == "compare_projects" {
        return text(compare::run(args)?);
    }
    let grzy_names = || {
        args.get("grzy_shop_names")
            .map_or(Some(false), Value::as_bool)
            .context("Expected boolean grzy_shop_names")
    };
    if name == "preview_port_file" {
        let scratch = grzy_names()?.then(tempfile::tempdir).transpose()?;
        let (offset, limit) = page_args(args, 16384, 65536)?;
        let path = string("file")?;
        let (root, relative) = pack::port_file_source(
            Path::new(string("source")?),
            string("name")?,
            path,
            scratch.as_ref().map(|d| d.path()),
        )?;
        let mut report = file::preview(&root, &relative, offset, limit)?;
        report["path"] = path.into();
        return text(report);
    }
    if name == "preview_port" {
        let (offset, limit) = page_args(args, 100, 500)?;
        if args
            .get("review")
            .map_or(Some(false), Value::as_bool)
            .context("Expected boolean review")?
        {
            return text(pack::preview_port_checked(
                Path::new(string("source")?),
                string("name")?,
                offset,
                limit,
                grzy_names()?,
                true,
            )?);
        }
        return text(pack::preview_port(
            Path::new(string("source")?),
            string("name")?,
            offset,
            limit,
            grzy_names()?,
        )?);
    }
    if name == "verify_resource" {
        let report = crate::verify::verify_pack(Path::new(string("source")?))?;
        return text(
            json!({"collections":report.collections,"assets":report.assets,"errors":report.errors,"warnings":report.warnings,"valid":report.errors.is_empty()}),
        );
    }
    if name == "edit_project" {
        return text(edit(serde_json::from_value(args.clone())?)?);
    }
    if name == "port_resource" {
        let review = args
            .get("review_id")
            .map(|id| -> Result<&str> {
                let id = id.as_str().context("Expected a port review ID")?;
                ensure!(
                    id.len() == 64 && id.bytes().all(|b| b.is_ascii_hexdigit()),
                    "Invalid port review ID"
                );
                Ok(id)
            })
            .transpose()?;
        let grzy = grzy_names()?;
        let resource = if grzy || review.is_some() {
            pack::publish_port(
                Path::new(string("source")?),
                Path::new(string("output")?),
                string("name")?,
                review,
                grzy,
            )?
        } else {
            pack::port_resource(
                Path::new(string("source")?),
                Path::new(string("output")?),
                string("name")?,
            )?
        };
        return text(json!({"resource":resource}));
    }
    let garment_query = || -> Result<String> {
        Ok(args
            .get("query")
            .map_or(Some(""), Value::as_str)
            .context("Expected search text")?
            .trim()
            .to_lowercase())
    };
    let page_arg = |key: &str, default: usize| -> Result<usize> {
        Ok(args
            .get(key)
            .cloned()
            .map(serde_json::from_value)
            .transpose()?
            .unwrap_or(default))
    };
    if name == "inspect_durty_project" {
        let source = Path::new(string("source")?);
        let save = crate::dct::folder_save(source)?;
        return text(migration_page(args, |revision| {
            crate::dct::inspect(
                save.as_deref().unwrap_or(source),
                page_arg("offset", 0)?,
                page_arg("limit", 50)?,
                &garment_query()?,
                args.get("include_artwork")
                    .map_or(Some(false), Value::as_bool)
                    .context("Expected boolean include_artwork")?,
                revision,
            )
        })?);
    }
    if name == "import_durty_project" {
        let source = Path::new(string("source")?);
        let target = Path::new(string("destination")?);
        let scratch = tempfile::tempdir()?;
        let (project, matched, mut report) = read_durty(scratch.path(), source, args, true)?;
        let reject = args
            .get("reject_changed")
            .map(|v| v.as_bool().context("Expected boolean reject_changed"))
            .transpose()?
            .unwrap_or(false);
        let count = project.items.len();
        create_directory(target, |stage| {
            project::stage_import(stage, "pack", project, Some(&mut report))?;
            ensure!(
                !reject || report.changed_assets == 0,
                "{} changed Durty assets. No project created.",
                report.changed_assets
            );
            Ok(())
        })?;
        return text(
            json!({"project":target.join("pack.vcloth"),"count":count,"original_name_matches":matched,"warnings":report.warnings,"migration":report}),
        );
    }
    if name == "list_durty_backups" {
        let versions = crate::dct::backups(Path::new(string("source")?))?
            .into_iter()
            .map(|path| json!({"path":path}))
            .collect::<Vec<_>>();
        return text(json!({"backups":versions}));
    }
    if name == "list_grzy_backups" {
        let versions = crate::grzy::backups(Path::new(string("source")?))?
            .into_iter()
            .map(|(path, external)| json!({"path":path,"external":external}))
            .collect::<Vec<_>>();
        return text(json!({"backups":versions}));
    }
    if name == "inspect_grzy_project" {
        let offset = page_arg("offset", 0)?;
        let limit = page_arg("limit", 50)?;
        ensure!(
            (1..=500).contains(&limit),
            "limit must be between 1 and 500"
        );
        let source = Path::new(string("source")?);
        let folder_save = crate::grzy::folder_save(source)?;
        return text(migration_page(args, |revision| {
            let crate::grzy::GarmentPage {
                external,
                total,
                matched,
                garments,
            } = crate::grzy::inspect_page(
                folder_save.as_deref().unwrap_or(source),
                &garment_query()?,
                offset,
                limit,
                revision,
            )?;
            let next = offset.saturating_add(garments.len());
            Ok(
                json!({"external":external,"total":total,"matched":matched,"offset":offset,"limit":limit,"garments_page":garments,"next_offset":(next < matched).then_some(next)}),
            )
        })?);
    }
    if name == "import_grzy_project" {
        let source = Path::new(string("source")?);
        let folder_save = crate::grzy::folder_save(source)?;
        let root = if args.get("root").is_some() {
            Path::new(string("root")?)
        } else if folder_save.is_some() {
            source
        } else {
            anyhow::bail!("Missing root for grzy JSON save");
        };
        let source = folder_save.as_deref().unwrap_or(source);
        let target = Path::new(string("destination")?);
        let relocate = match args.get("relocate") {
            None => false,
            Some(value) => value.as_bool().context("Expected boolean relocate")?,
        };
        let scratch = tempfile::tempdir()?;
        let indices: Option<Vec<usize>> = args
            .get("items")
            .cloned()
            .map(serde_json::from_value)
            .transpose()?;
        let linked = args
            .get("link_assets")
            .map(|v| v.as_bool().context("Expected boolean link_assets"))
            .transpose()?
            .unwrap_or(false);
        let p = crate::grzy::read_selected(
            source,
            root,
            scratch.path(),
            relocate,
            migration_selection(args, indices.as_deref())?,
            args.get("reserve_locked")
                .map(|v| v.as_bool().context("Expected boolean reserve_locked"))
                .transpose()?
                .unwrap_or(false),
        )?;
        let count = p.items.len();
        if linked {
            project::create_linked(target, p, Some(scratch.path()))?;
            return text(json!({"project":target,"count":count,"link_assets":true,"warnings":[]}));
        }
        create_directory(target, |stage| project::stage_new(stage, p))?;
        return text(json!({"project":target.join("pack.vcloth"),"count":count,"warnings":[]}));
    }
    if name == "create_project" {
        let destination = Path::new(string("destination")?);
        let mut setup = if args.get("template").is_some() {
            project::open(&project_file(string("template")?)?)?.new_from_settings()
        } else {
            project::Project {
                addon: true,
                ..Default::default()
            }
        };
        for (key, field) in [
            ("addon", &mut setup.addon),
            ("category_folders", &mut setup.category_folders),
            ("clothes_dump", &mut setup.clothes_dump),
            ("tattoos_dump", &mut setup.tattoos_dump),
            ("group_folders", &mut setup.group_folders),
            ("review_duplicates", &mut setup.review_duplicates),
            ("auto_compress_imports", &mut setup.auto_compress_imports),
            ("disable_draft_autosave", &mut setup.disable_draft_autosave),
            ("fill_reserved_ids", &mut setup.fill_reserved_ids),
            ("keep_ids_on_remove", &mut setup.keep_ids_on_remove),
        ] {
            if let Some(value) = args.get(key) {
                *field = value
                    .as_bool()
                    .with_context(|| format!("Expected boolean {key}"))?;
            }
        }
        if let Some(value) = args.get("tattoo_outputs") {
            setup.tattoo_outputs = serde_json::from_value(value.clone())?;
        }
        if args.get("gender").is_some() {
            setup.female = match string("gender")? {
                "male" => false,
                "female" => true,
                _ => anyhow::bail!("Choose male or female"),
            };
        }
        for (key, field) in [
            ("author", &mut setup.details.author),
            ("title", &mut setup.details.title),
        ] {
            if let Some(value) = args.get(key) {
                *field = value.as_str().context("Expected text")?.to_owned();
            }
        }
        setup.details.validate()?;
        create_directory(destination, |stage| project::stage_new(stage, setup))?;
        return text(json!({"project":destination.join("pack.vcloth"),"count":0}));
    }
    if name == "import_project" {
        let source = Path::new(string("source")?);
        ensure!(source.is_dir(), "Select a source directory");
        let target = Path::new(string("destination")?);
        let linked = args
            .get("link_assets")
            .map(|value| value.as_bool().context("Expected boolean link_assets"))
            .transpose()?
            .unwrap_or(false);
        let source = std::path::absolute(source)?;
        if linked {
            let absolute = std::path::absolute(target)?;
            let base = absolute.parent().context("Missing project folder")?;
            ensure!(
                source.starts_with(base)
                    && source
                        .strip_prefix(base)?
                        .components()
                        .all(|c| matches!(c, std::path::Component::Normal(_))),
                "Place the linked .vcloth file in the source folder or a parent folder"
            );
        }
        let source = source.as_path();
        let gender = string("gender")?;
        let mode = args
            .get("addon")
            .map(|value| value.as_bool().context("Expected boolean addon"))
            .transpose()?;
        let addon = mode.unwrap_or(true);
        let scratch = tempfile::tempdir()?;
        if let Some((legacy, modern)) = project::paired_roots(source)? {
            ensure!(
                !linked,
                "Paired folders require a managed project. Select one edition to link files."
            );
            project::ensure_import_destination(source, target)?;
            let (p, assets, warnings) =
                project::load_pair(&legacy, &modern, gender, mode, scratch.path())?;
            let count = p.items.len();
            let tattoo_count = p.tattoos.len();
            let makeup_count = p.makeup.len();
            create_directory(target, |stage| {
                project::stage_new(stage, p)?;
                assets.copy_into(stage)
            })?;
            return text(
                json!({"project":target.join("pack.vcloth"),"count":count,"tattoo_count":tattoo_count,"makeup_count":makeup_count,"warnings":warnings,"enhanced_folder":target.join("Enhanced"),"enhanced_complete":true}),
            );
        }
        let mut makeup = Default::default();
        let mut tattoos = crate::tattoo::Recovered::default();
        let (items, mut warnings) = pack::scan_import(
            &[source.to_owned()],
            gender,
            addon.then_some((scratch.path(), &mut tattoos)),
            Some((&mut makeup, Some(scratch.path()))),
            (mode == Some(false)).then_some(scratch.path()),
        )?;
        let tattoo_count = tattoos.designs.len();
        let makeup_count = makeup.len();
        let mut p = project::Project {
            items,
            tattoos: tattoos.designs,
            tattoo_outputs: tattoos.outputs,
            tattoos_dump: tattoos.dump,
            makeup,
            addon,
            female: gender == "female",
            ..Default::default()
        };
        if source.join("stream").is_dir()
            && (source.join("fxmanifest.lua").is_file() || source.join("__resource.lua").is_file())
        {
            p.recover_resource_settings(source, mode, &mut warnings);
        } else if addon {
            p.recover_group_folders();
        }
        let count = p.items.len();
        if linked {
            project::create_linked(target, p, Some(scratch.path()))?;
            return text(
                json!({"project":target,"count":count,"tattoo_count":tattoo_count,"makeup_count":makeup_count,"link_assets":true,"warnings":warnings}),
            );
        }
        create_directory(target, |stage| project::stage_new(stage, p))?;
        return text(
            json!({"project":target.join("pack.vcloth"),"count":count,"tattoo_count":tattoo_count,"makeup_count":makeup_count,"warnings":warnings}),
        );
    }
    let file = project_file(string("project")?)?;
    if name == "list_outfits" {
        let (offset, limit) = page_args(args, 100, 500)?;
        ensure!(file.is_file(), "Choose an existing project");
        let file = std::path::absolute(file)?;
        let names = crate::outfit::library::names(&file)?;
        let inspect = args
            .get("include_gaps")
            .map_or(Some(false), Value::as_bool)
            .context("Expected boolean include_gaps")?;
        let project = inspect.then(|| project::open(&file)).transpose()?;
        let total = names.len();
        let start = offset.min(total as u64) as usize;
        let end = (start + limit as usize).min(total);
        let mut outfits = Vec::with_capacity(end - start);
        for name in &names[start..end] {
            let path = crate::outfit::library::path(&file, name)?;
            let mut row = json!({"name": name, "path": path});
            if let Some(p) = &project {
                let (count, gaps) = crate::outfit::library::summary(&file, name, &p.items)?;
                row["garment_count"] = json!(count);
                row["missing"] = json!(gaps.into_iter().map(|gap| gap.label).collect::<Vec<_>>());
            }
            outfits.push(row);
        }
        return text(
            json!({"total":total, "outfits":outfits, "next_offset":(end < total).then_some(end)}),
        );
    }
    if name == "inspect_project" && args.get("shader_alternate").is_some() {
        ensure!(
            args.get("shader_item").is_some(),
            "shader_alternate requires shader_item"
        );
    }
    if name == "inspect_project"
        && let Some(index) = args.get("shader_item")
    {
        ensure!(
            args.get("offset").is_none() && args.get("limit").is_none(),
            "Inspect shaders separately from pages"
        );
        let idx = usize::try_from(index.as_u64().context("Invalid shader_item")?)?;
        let project = project::open(&file)?;
        let item = project.items.get(idx).context("Item out of range")?;
        let alternate = args
            .get("shader_alternate")
            .map(|n| serde_json::from_value::<usize>(n.clone()))
            .transpose()?;
        let model = match alternate {
            Some(index) => item
                .alternates
                .get(index)
                .context("Alternate index out of range")?,
            None => &item.model,
        };
        let material = crate::preview::material::Material::open(Path::new(model))?;
        let shaders:Vec<_>=material.values.iter().enumerate().map(|(index,[intensity,falloff])|json!({"index":index,"intensity":intensity,"falloff":falloff})).collect();
        let mut result = json!({"item":idx,"shaders":shaders});
        if let Some(index) = alternate {
            result["shader_alternate"] = json!(index);
        }
        return text(result);
    }
    let index = |key: &str| {
        args[key]
            .as_u64()
            .and_then(|v| usize::try_from(v).ok())
            .with_context(|| format!("Expected nonnegative {key}"))
    };
    if matches!(name, "preview_item" | "inspect_drawable" | "uv_template") {
        let p = project::open_single_item(&file, index("item")?)?;
        let item = &p.items[0];
        let texture = if args.get("texture").is_some() {
            Some(
                item.textures
                    .get(index("texture")?)
                    .context("Texture out of range")?,
            )
        } else {
            item.preview_texture()
        };
        let model = render_model(item, args)?;
        let lod = args.get("lod").map(|_| index("lod")).transpose()?;
        let entry = args
            .get("entry")
            .map(|_| index("entry"))
            .transpose()?
            .unwrap_or_default();
        let tex = if name == "preview_item" {
            texture.map(Path::new)
        } else {
            None
        };
        let preview = Preview::load_at(model, tex, lod, entry)?;
        if name == "inspect_drawable" {
            let entries = texture
                .map(|p| crate::texture::TextureEditor::entries(Path::new(p)))
                .transpose()?
                .unwrap_or_default();
            let embedded = crate::texture::TextureEditor::entries(model).ok();
            let texture_labels: Vec<_> = (0..item.textures.len())
                .map(|index| item.texture_label(index))
                .collect();
            let m = preview.mesh_stats();
            let levels = Preview::lod_stats(model)?;
            return text(
                json!({"lods":levels.iter().map(|s| s.level).collect::<Vec<_>>(),"lod_stats":levels,"entries":entries,"embedded":embedded,"texture_labels":texture_labels,"vertices":m.vertices,"triangles":m.triangles,"bounds":m.bounds,"uvBounds":m.uv_bounds,"missingUV":m.missing_uv_triangles,"collapsedUV":m.degenerate_uv_triangles,"outsideUV":m.out_of_bounds_uv_triangles}),
            );
        }
        let tmp = tempfile::tempdir()?;
        let file = tmp.path().join("preview.png");
        if name == "uv_template" {
            preview.save_uv_template(&file, 2048, 2048)?
        } else {
            let saved = render_camera(&p, args)?;
            let edge = |key: &str| -> Result<u32> {
                let n = args
                    .get(key)
                    .map_or(Some(512), Value::as_u64)
                    .filter(|v| (128..=2048).contains(v))
                    .with_context(|| format!("Expected {key} from 128 to 2048"))?;
                Ok(n as u32)
            };
            let transparent = args
                .get("transparent")
                .map_or(Some(true), Value::as_bool)
                .context("Expected boolean transparent")?;
            preview.save_with_background(
                &file,
                crate::preview::ViewportCamera::new(saved.angles_zoom, saved.pan),
                [edge("width")?, edge("height")?],
                transparent,
                background(args)?,
            )?
        }
        return Ok(
            json!({"type":"image","mimeType":"image/png","data":STANDARD.encode(std::fs::read(file)?)}),
        );
    }
    if name == "inspect_project" && (args.get("offset").is_some() || args.get("limit").is_some()) {
        let (offset, limit) = page_args(args, 100, 500)?;
        let (p, count, start) = project::open_page(&file, offset, limit)?;
        let end = start + p.items.len();
        let mut page = json!(p);
        page["item_count"] = json!(count);
        page["offset"] = json!(start);
        page["next_offset"] = json!((end < count).then_some(end));
        return text(page);
    }
    if name == "check_project" {
        let (offset, limit) = page_args(args, 500, 500)?;
        let fatal = match args.get("severity") {
            None => None,
            Some(v) if v == "all" => None,
            Some(v) if v == "error" => Some(true),
            Some(v) if v == "warning" => Some(false),
            _ => anyhow::bail!("Choose all, error or warning."),
        };
        let refresh = args
            .get("refresh")
            .map(|v| v.as_bool().context("Expected boolean refresh"))
            .transpose()?
            .unwrap_or(false);
        let report_id = args
            .get("report_id")
            .map(|v| v.as_str().context("Expected string report_id"))
            .transpose()?;
        let scope_key = serde_json::to_string(&json!({
            "items": args.get("items"),
            "target": args.get("target"),
        }))?;
        let revision = audit::revision_key(&file, &scope_key)?;
        if !refresh {
            let cached = if let Some(id) = report_id {
                let hit = audit::load_cached_page(id, &revision, offset, limit, fatal)?;
                ensure!(
                    hit.is_some(),
                    "Audit report_id expired or no longer matches this project revision. Re-run check_project without report_id."
                );
                hit
            } else if offset > 0 {
                audit::load_latest_cached_page(&revision, offset, limit, fatal)?
            } else {
                None
            };
            if let Some((page, included)) = cached {
                let mut report = serde_json::to_value(page)?;
                if let Some(indices) = included {
                    report["included_items"] = json!(indices);
                }
                return text(report);
            }
        }
    }
    let preview_revision = || {
        let scope_key = serde_json::to_string(&json!({
            "name": args.get("name"),
            "target": args.get("target"),
            "items": args.get("items"),
            "resource_size_cap_bytes": args.get("resource_size_cap_bytes"),
            "split_collections": args.get("split_collections"),
            "single_player_order": args.get("single_player_order"),
            "collection_name": args.get("collection_name"),
            "female_collection_name": args.get("female_collection_name"),
            "inspector": args.get("inspector"),
            "group_folders": args.get("group_folders"),
            "clothes_dump": args.get("clothes_dump"),
            "tattoo_outputs": args.get("tattoo_outputs"),
            "tattoos_dump": args.get("tattoos_dump"),
            "category_folders": args.get("category_folders"),
            "enhanced_folder": args.get("enhanced_folder"),
        }))?;
        audit::revision_key(&file, &scope_key)
    };
    let preview_report = |staged: &file::StagedExport, offset, limit| -> Result<Value> {
        let mut report = if name == "preview_file" {
            file::preview_staged_file(staged, string("file")?, offset, limit)?
        } else {
            file::list_staged_files(staged, offset, limit)?
        };
        report["target"] = json!(staged.meta.target);
        report["warnings"] = json!(staged.meta.warnings);
        report["warning_count"] = json!(staged.meta.warning_count);
        report["next_warning_offset"] = json!(staged.meta.next_warning_offset);
        if let Some(exp) = &staged.meta.expansion {
            report["expansion"] = json!(exp);
        }
        Ok(report)
    };
    if matches!(name, "preview_build" | "preview_file") {
        let refresh = args
            .get("refresh")
            .map(|v| v.as_bool().context("Expected boolean refresh"))
            .transpose()?
            .unwrap_or(false);
        let preview_id = args
            .get("preview_id")
            .map(|v| v.as_str().context("Expected string preview_id"))
            .transpose()?;
        let (offset, limit) = if name == "preview_file" {
            string("file")?;
            page_args(args, 16384, 65536)?
        } else {
            page_args(args, 100, 500)?
        };
        if !refresh {
            let staged = if let Some(id) = preview_id {
                let hit = file::open_staged_preview(id)?;
                ensure!(
                    hit.is_some(),
                    "Preview handle expired or unknown. Re-run preview_build without preview_id."
                );
                hit
            } else if offset > 0 || name == "preview_file" {
                file::open_latest_preview(&preview_revision()?)?
            } else {
                None
            };
            if let Some(staged) = staged {
                let mut report = preview_report(&staged, offset, limit)?;
                if let Some(indices) = &staged.meta.included_items {
                    report["included_items"] = json!(indices);
                }
                return text(report);
            }
        }
    }
    let full_fivem_build = args.get("items").is_none()
        && args.get("target").is_none_or(|target| target == "fivem")
        && matches!(
            name,
            "check_project" | "build_project" | "preview_build" | "preview_file" | "check_server"
        );
    let build_scratch = full_fivem_build.then(tempfile::tempdir).transpose()?;
    let (p, build_indices) = if let Some(scratch) = &build_scratch {
        project::open_fivem_build(&file, scratch.path())?
    } else {
        (project::open(&file)?, None)
    };
    match name {
        "inspect_project" => text(json!(p)),
        "check_server" => {
            let source = Path::new(string("source")?);
            crate::grzy::local(source)?;
            let folder = args
                .get("enhanced_folder")
                .map(|_| string("enhanced_folder").map(Path::new))
                .transpose()?;
            if let Some(folder) = folder {
                crate::grzy::local(folder)?;
            }
            let flag = |key: &str, default| {
                args.get(key)
                    .map_or(Some(default), Value::as_bool)
                    .with_context(|| format!("Expected boolean {key}"))
            };
            let result = audit::server(
                source,
                &p,
                flag("enhanced", folder.is_some())?,
                string("name")?,
                folder,
                flag("split_collections", false)?,
            )?;
            text(serde_json::to_value(result)?)
        }
        "list_switches" => {
            let (offset, limit) = page_args(args, 100, 500)?;
            let rules = pack::conditional_switches(&p.items)?;
            let total = rules.len();
            let start = usize::try_from(offset)?.min(total);
            let end = (start + limit as usize).min(total);
            let switches = rules[start..end]
                .iter()
                .map(|rule| {
                    json!({
                        "source":rule.source,"target":rule.target,"alternate":rule.alternate
                    })
                })
                .collect::<Vec<_>>();
            text(
                json!({"switches":switches,"total":total,"offset":start,"next_offset":(end<total).then_some(end)}),
            )
        }
        "recover_durty_shop" => {
            anyhow::ensure!(p.addon, "Shop recovery requires an add-on project.");
            let plan = crate::audit::shop_recovery::plan(&p.items, Path::new(string("source")?))?;
            let destination = args
                .get("destination")
                .map(|_| string("destination"))
                .transpose()?;
            if let Some(destination) = destination.filter(|_| plan.matched > 0) {
                let dest = Path::new(destination);
                let mut revised = p;
                plan.apply(&mut revised.items)?;
                create_directory(dest, |stage| project::stage_revision(stage, revised, &file))?;
                text(json!({"report":plan,"project":dest.join("pack.vcloth")}))
            } else {
                text(json!({"report":plan}))
            }
        }
        "recover_durty_audio" | "recover_durty_flags" => {
            let plan = crate::audit::recovery_plan(
                &p.items,
                Path::new(string("source")?),
                if name == "recover_durty_flags" {
                    crate::audit::Recovery::Flags
                } else {
                    crate::audit::Recovery::Audio
                },
            )?;
            let destination = args
                .get("destination")
                .map(|_| string("destination"))
                .transpose()?;
            if let Some(destination) = destination.filter(|_| plan.matched > 0) {
                let dest = Path::new(destination);
                let mut revised = p;
                plan.apply(&mut revised.items);
                create_directory(dest, |stage| project::stage_revision(stage, revised, &file))?;
                text(json!({"report":plan,"project":dest.join("pack.vcloth")}))
            } else {
                text(json!({"report":plan}))
            }
        }
        "list_garment_groups" | "list_garment_tags" => {
            let is_groups = name == "list_garment_groups";
            let groups: Vec<_> = p
                .name_catalog(is_groups)
                .into_iter()
                .map(|(name, count)| {
                    if is_groups {
                        json!({"name":name,"count":count})
                    } else {
                        let mut row = json!({"name":name,"count":count,"remove_from_build":p.removes_tag_from_build(&name)});
                        if p.keeps_tag_as_empty_slot(&name) {
                            row["keep_as_empty_slot"] = json!(true);
                        }
                        for rule in project::MetadataRule::ALL {
                            if p.omits_metadata_for_tag(rule, &name) { row[rule.key()] = json!(true); }
                        }
                        row
                    }
                })
                .collect();
            text(if is_groups {
                json!({"groups":groups})
            } else {
                json!({"tags":groups})
            })
        }
        "set_tag_build_rule" => {
            let dest = Path::new(string("destination")?);
            let tag = string("tag")?;
            let mut revised = p;
            ensure!(revised.addon, "Choose an add-on project");
            let mut result = json!({"project":dest.join("pack.vcloth"),"tag":tag.trim()});
            let mut changed = false;
            for (key, setter) in [
                (
                    "remove_from_build",
                    project::Project::set_remove_from_build
                        as fn(&mut project::Project, &str, bool) -> Result<()>,
                ),
                ("keep_as_empty_slot", project::Project::set_keep_empty_slot),
            ] {
                if let Some(value) = args.get(key) {
                    let enabled = value
                        .as_bool()
                        .with_context(|| format!("Expected boolean {key}"))?;
                    setter(&mut revised, tag, enabled)?;
                    result[key] = json!(enabled);
                    changed = true;
                }
            }
            for rule in project::MetadataRule::ALL {
                let key = rule.key();
                if let Some(value) = args.get(key) {
                    let enabled = value
                        .as_bool()
                        .with_context(|| format!("Expected boolean {key}"))?;
                    revised.set_metadata_tag_rule(rule, tag, enabled)?;
                    result[key] = json!(enabled);
                    changed = true;
                }
            }
            ensure!(changed, "Provide at least one build rule");
            create_directory(dest, |stage| project::stage_revision(stage, revised, &file))?;
            text(result)
        }
        "create_garment_tag"
        | "create_garment_group"
        | "rename_garment_tag"
        | "rename_garment_group" => {
            let dest = Path::new(string("destination")?);
            let groups = name.ends_with("_group");
            let old = string(if groups { "group" } else { "tag" })?;
            let mut revised = p;
            let count = if name.starts_with("create_") {
                revised.validate_new_name(groups, old)?;
                let catalog = if groups {
                    &mut revised.catalog_groups
                } else {
                    &mut revised.catalog_tags
                };
                catalog.push(old.trim().to_owned());
                0
            } else {
                let new = args["new_name"].as_str().context("Expected new_name")?;
                let count = if groups {
                    crate::bulk::rename_group(&mut revised.items, old, new)?
                } else {
                    ensure!(
                        !old.chars().chain(new.chars()).any(char::is_control),
                        "Invalid tag name"
                    );
                    ensure!(
                        revised
                            .name_catalog(false)
                            .iter()
                            .any(|(tag, _)| tag.eq_ignore_ascii_case(old.trim())),
                        "Unknown garment tag"
                    );
                    if new.is_empty() {
                        crate::bulk::check_tag_names(old, old)?;
                        let mut changed = 0;
                        for item in &mut revised.items {
                            let before = item.tags.len();
                            item.tags
                                .retain(|tag| !tag.trim().eq_ignore_ascii_case(old.trim()));
                            changed += usize::from(before != item.tags.len());
                        }
                        changed
                    } else {
                        crate::bulk::rename_tag(&mut revised.items, old, new)?
                    }
                };
                revised.rename_catalog_entry(groups, old, new);
                count
            };
            create_directory(dest, |stage| project::stage_revision(stage, revised, &file))?;
            text(json!({"project":dest.join("pack.vcloth"),"count":count}))
        }
        "merge_duplicate_models" | "preview_duplicate_merge" => {
            let rows: Vec<usize> = serde_json::from_value(args["items"].clone())?;
            let keep: usize = serde_json::from_value(args["keep"].clone())?;
            let marked = rows.iter().copied().collect::<std::collections::BTreeSet<_>>();
            ensure!(marked.len() == rows.len(), "Repeated model index");
            let mut plan = crate::advanced_duplicates::merge::plan(&p, Some(&file), &marked, keep)?;
            let kept = plan.index;
            let textures = plan.items[kept].textures.len();
            let report = plan.report(keep, &plan.changes);
            if name == "preview_duplicate_merge" {
                ensure!(args.get("destination").is_none(), "Previews do not take a destination");
                let (offset, limit) = page_args(args, 100, 500)?;
                let start = usize::try_from(offset)?;
                let end = start.saturating_add(limit as usize);
                let range = |n: usize| start.min(n)..end.min(n);
                let mut page = report;
                let sizes = [page.mappings.len(), page.drawables.len(), page.outfits.len()];
                page.mappings = &page.mappings[range(sizes[0])];
                page.drawables = &page.drawables[range(sizes[1])];
                page.outfits = &page.outfits[range(sizes[2])];
                return text(json!({"impact":page,"textures":textures,"mapping_count":sizes[0],
                    "drawable_count":sizes[1],"outfit_count":sizes[2],
                    "next_offset":sizes.iter().any(|&n| n>end).then_some(end)}));
            }
            let dest = Path::new(string("destination")?);
            let count = plan.items.len();
            let reserved = plan.items.len()==p.items.len();
            let impact = serde_json::to_vec_pretty(&report)?;
            let revised = project::Project { items: std::mem::take(&mut plan.items), ..p.clone() };
            create_directory(dest, |stage| {
                project::stage_revision(stage, revised, &file)?;
                let staged_file = stage.join("pack.vcloth");
                let staged = project::open(&staged_file)?;
                plan.verify_outfits(&p, Some(&staged_file), &staged.items)?;
                std::fs::write(stage.join("merge-impact.json"), impact)?;
                Ok(())
            })?;
            // Staging copies generated blank drawables out of the plan's temp directory.
            drop(plan);
            text(json!({"project":dest.join("pack.vcloth"),"impact":dest.join("merge-impact.json"),
                "keep":kept,"count":count,"textures":textures,
                "removed":if reserved {0} else {rows.len()-1},
                "reserved":if reserved {rows.len()-1} else {0}}))
        }
        "merge_projects" => {
            let other_path = Path::new(string("other")?);
            let durty_save = crate::dct::folder_save(other_path)?;
            let folder_save = if durty_save.is_none() {
                crate::grzy::folder_save(other_path)?
            } else {
                None
            };
            let other = match durty_save.as_ref().or(folder_save.as_ref()) {
                Some(save) => save.clone(),
                None => project_file(string("other")?)?,
            };
            let dest = Path::new(string("destination")?);
            let ext = other
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            let (incoming, mut warnings, scratch) = match ext.as_str() {
                "dctproj" | "dctexport" | "dctpackage" => {
                    let scratch = tempfile::tempdir()?;
                    let (incoming, matched, report) = read_durty(
                        scratch.path(),
                        if durty_save.is_some() {
                            other_path
                        } else {
                            &other
                        },
                        args,
                        false,
                    )?;
                    let mut warnings = report.warnings;
                    if matched > 0 {
                        warnings.push(format!(
                            "{matched} files matched by original filename only."
                        ));
                    }
                    (incoming, warnings, Some(scratch))
                }
                "json" => {
                    let scratch = tempfile::tempdir()?;
                    let relocate = args
                        .get("relocate")
                        .map(|v| v.as_bool().context("Expected boolean relocate"))
                        .transpose()?
                        .unwrap_or(false);
                    let indices: Option<Vec<usize>> = args
                        .get("grzy_items")
                        .cloned()
                        .map(serde_json::from_value)
                        .transpose()?;
                    let incoming = crate::grzy::read_selected(
                        &other,
                        if args.get("root").is_some() {
                            Path::new(string("root")?)
                        } else if folder_save.is_some() {
                            other_path
                        } else {
                            anyhow::bail!("Missing root for grzy JSON save");
                        },
                        scratch.path(),
                        relocate,
                        migration_selection(args, indices.as_deref())?,
                        args.get("reserve_locked")
                            .map(|v| v.as_bool().context("Expected boolean reserve_locked"))
                            .transpose()?
                            .unwrap_or(false),
                    )?;
                    (incoming, Vec::new(), Some(scratch))
                }
                _ if args.get("expected_revision").is_some() => {
                    anyhow::bail!("expected_revision requires a Durty or grzy source")
                }
                _ => crate::package::merge_source(&other, dest)?,
            };
            let split = p.items.len();
            let mut merged = p.merge(incoming)?;
            let assets =
                project::MergeAssets::collect(&mut merged, split, &file, &other, scratch.as_ref())?;
            assets.report(&mut warnings);
            let count = merged.items.len();
            create_directory(dest, |stage| {
                project::stage_new(stage, merged)?;
                assets.copy_into(stage)
            })?;
            let mut response =
                json!({"project":dest.join("pack.vcloth"),"count":count,"warnings":warnings});
            if assets.available() {
                response["enhanced_folder"] = json!(dest.join("Enhanced"));
                response["enhanced_complete"] = json!(assets.complete());
            }
            text(response)
        }
        "set_project_details" => {
            let mut revised = p;
            let mut changed = false;
            let fields = &mut revised.details;
            for (key, field) in [
                ("title", &mut fields.title),
                ("author", &mut fields.author),
                ("version", &mut fields.version),
                ("notes", &mut fields.notes),
            ] {
                if let Some(value) = args.get(key) {
                    let value = value
                        .as_str()
                        .with_context(|| format!("Expected text for {key}"))?;
                    *field = if key == "notes" {
                        value.replace("\r\n", "\n").replace('\r', "\n")
                    } else {
                        value.to_owned()
                    };
                    changed = true;
                }
            }
            fields.validate()?;
            changed |= apply_project_limits(&mut revised, args)?;
            ensure!(changed, "Supply at least one project detail or limit");
            let dest = Path::new(string("destination")?);
            create_directory(dest, |stage| project::stage_revision(stage, revised, &file))?;
            text(json!({"project":dest.join("pack.vcloth")}))
        }
        "export_catalog" => {
            let dest = Path::new(string("destination")?);
            let count = crate::catalog::export(&p, string("name")?, dest)?;
            text(json!({"directory":dest,"count":count}))
        }
        "import_translations" => {
            let dest = Path::new(string("destination")?);
            let result = crate::catalog::translated(
                &p,
                string("name")?,
                Path::new(string("translations")?),
            )?;
            create_directory(dest, |stage| project::stage_revision(stage, result, &file))?;
            text(json!({"project":dest.join("pack.vcloth")}))
        }
        "repack_uv" => {
            let limit = match args.get("texture_limit") {
                None => None,
                Some(value) => match value.as_u64() {
                    Some(n @ (512 | 1024 | 2048)) => Some(n as u32),
                    _ => anyhow::bail!("Choose 512, 1024 or 2048 for texture_limit"),
                },
            };
            let index = args["item"]
                .as_u64()
                .and_then(|n| usize::try_from(n).ok())
                .context("Expected a garment index")?;
            let target = Path::new(string("destination")?);
            ensure!(
                !project::enhanced_folder(&file).try_exists()?,
                "Repack a Legacy-only project"
            );
            let mut snapshot = p;
            ensure!(index < snapshot.items.len(), "Item out of range");
            create_directory(target, |stage| {
                let scratch = tempfile::tempdir()?;
                let dest = scratch.path().join("uv");
                let item = &snapshot.items[index];
                snapshot.items[index] = match limit {
                    Some(size) => crate::uv_repack::repack_optimized(
                        item,
                        &dest,
                        size,
                        pack::Compression::AutoAlpha,
                    )?,
                    None => crate::uv_repack::repack(item, &dest)?,
                };
                project::stage_revision(stage, snapshot, &file)
            })?;
            let mut response = json!({"project":target.join("pack.vcloth"),"item":index});
            if let Some(size) = limit {
                response["texture_limit"] = json!(size);
            }
            text(response)
        }
        "export_textures" | "export_models" => {
            use crate::texture_export::Format;
            let format = if name == "export_models" {
                if args
                    .get("include_related")
                    .map_or(Some(false), Value::as_bool)
                    .context("Expected boolean include_related")?
                {
                    Format::All
                } else {
                    Format::Ydd
                }
            } else {
                match string("format")? {
                    "dds" => Format::Dds,
                    "png" => Format::Png,
                    "ytd" => Format::Ytd,
                    _ => anyhow::bail!("Choose png, dds or ytd"),
                }
            };
            let index = format.index_name();
            let target = Path::new(string("destination")?);
            let indices = args["items"]
                .as_array()
                .context("Expected an array of item indices")?;
            let selected = indices
                .iter()
                .map(|v| {
                    v.as_u64()
                        .and_then(|n| usize::try_from(n).ok())
                        .context("Invalid item index")
                })
                .collect::<Result<std::collections::BTreeSet<_>>>()?;
            ensure!(selected.len() == indices.len(), "Repeated item index");
            let count = crate::texture_export::export(&p.items, &selected, target, format)?;
            text(json!({"directory":target,"count":count,"index":target.join(index)}))
        }
        "export_thumbnails" => {
            let include_alternates = args
                .get("include_alternates")
                .map_or(Some(false), Value::as_bool)
                .context("Expected boolean include_alternates")?;
            let saved = render_camera(&p, args)?;
            let camera = crate::preview::ViewportCamera::new(saved.angles_zoom, saved.pan);
            let target = Path::new(string("destination")?);
            ensure!(!p.items.is_empty(), "Project is empty");
            let mut selected = std::collections::BTreeSet::new();
            if let Some(value) = args.get("items") {
                let indices: Vec<usize> = serde_json::from_value(value.clone())?;
                ensure!(!indices.is_empty(), "Select at least one garment");
                for i in indices {
                    ensure!(i < p.items.len(), "Item out of range");
                    ensure!(selected.insert(i), "Repeated item index");
                }
            }
            if args
                .get("all_variations")
                .map_or(Some(false), Value::as_bool)
                .context("Expected boolean all_variations")?
            {
                let count = crate::tools::export_variations(
                    &p,
                    &file,
                    &selected,
                    &Default::default(),
                    include_alternates,
                    target,
                    |view, path| view.save_viewport_png(path, camera, [512; 2], true),
                )?;
                return text(
                    json!({"directory":target,"count":count,"index":target.join("thumbnails.jsonl")}),
                );
            }
            let count = crate::tools::export_first_textures(
                &p,
                &selected,
                include_alternates,
                target,
                |view, path| view.save_viewport_png(path, camera, [256; 2], true),
            )?;
            text(json!({"directory":target,"count":count}))
        }
        "check_project" | "build_project" | "preview_build" | "preview_file" => {
            let (mut p, selected) = selected_project(p, args)?;
            apply_resource_cap(&mut p, args)?;
            if let Some(value) = args.get("single_player_order") {
                ensure!(
                    args["target"] == "single_player",
                    "Load order requires the single_player target"
                );
                p.single_player_order = Some(
                    serde_json::from_value(value.clone())
                        .context("Invalid single-player load order")?,
                );
            }
            for (key, field) in [
                ("collection_name", &mut p.collection_name),
                ("female_collection_name", &mut p.female_collection_name),
            ] {
                if let Some(value) = args.get(key) {
                    ensure!(
                        p.addon && args.get("target").is_none_or(|t| t == "fivem"),
                        "Collection names require FiveM add-on mode"
                    );
                    *field = value
                        .as_str()
                        .context("Expected a collection name")?
                        .to_ascii_lowercase();
                }
            }
            p.layout().validate()?;
            if let Some(value) = args.get("group_folders") {
                p.group_folders = value.as_bool().context("Expected boolean group_folders")?;
            }
            if let Some(value) = args.get("clothes_dump") {
                p.clothes_dump = value.as_bool().context("Expected boolean clothes_dump")?;
            }
            if let Some(value) = args.get("tattoo_outputs") {
                p.tattoo_outputs = serde_json::from_value(value.clone())?;
            }
            if let Some(value) = args.get("tattoos_dump") {
                p.tattoos_dump = value.as_bool().context("Expected boolean tattoos_dump")?;
            }
            if let Some(value) = args.get("category_folders") {
                p.category_folders = value
                    .as_bool()
                    .context("Expected boolean category_folders")?;
            }
            let included = build_indices.or(selected);
            let inspect = |offset, limit, fatal| -> Result<audit::FindingPage> {
                let mut page = audit::page(&p, offset, limit, fatal)?;
                if let Some(indices) = &included {
                    for finding in &mut page.findings {
                        finding.remap(indices);
                    }
                }
                Ok(page)
            };
            let finish = |mut report: Value| {
                if let Some(indices) = &included {
                    report["included_items"] = json!(indices);
                }
                text(report)
            };
            if name == "check_project" {
                let (offset, limit) = page_args(args, 500, 500)?;
                let fatal = match args.get("severity") {
                    None => None,
                    Some(v) if v == "all" => None,
                    Some(v) if v == "error" => Some(true),
                    Some(v) if v == "warning" => Some(false),
                    _ => anyhow::bail!("Choose all, error or warning."),
                };
                let scope_key = serde_json::to_string(&json!({
                    "items": args.get("items"),
                    "target": args.get("target"),
                }))?;
                let revision = audit::revision_key(&file, &scope_key)?;
                let page = audit::page_and_cache(
                    &p,
                    &revision,
                    included.as_deref(),
                    offset,
                    limit,
                    fatal,
                )?;
                return finish(serde_json::to_value(page)?);
            }
            let expansion = pack::estimate_expansion(&p);
            let audit = inspect(0, 500, None)?;
            ensure!(
                audit.valid,
                "Build blocked. Run check_project for findings or import items into an empty project."
            );
            let page = match name {
                "preview_file" => Some(page_args(args, 16384, 65536)?),
                "preview_build" => Some(page_args(args, 100, 500)?),
                _ => None,
            };
            let resource_name = string("name")?;
            let target = if args.get("target").is_some() {
                string("target")?
            } else {
                "fivem"
            };
            let inspector = args
                .get("inspector")
                .map(|v| v.as_bool().context("Expected boolean inspector"))
                .transpose()?
                .unwrap_or(false);
            ensure!(
                p.resource_size_cap_bytes.is_none() || target == "fivem",
                "Resource size splitting requires FiveM"
            );
            ensure!(!inspector || target == "fivem", "Inspector requires FiveM");
            let enhanced = enhanced_folder(args)?;
            if target != "fivem" {
                ensure!(
                    enhanced.is_none(),
                    "Paired builds require the FiveM target."
                );
                ensure!(
                    if p.items.is_empty() {
                        !p.makeup.is_empty() || !p.tattoos.is_empty()
                    } else {
                        p.addon
                    },
                    "Choose Legacy clothing add-ons, tattoos or makeup replacements."
                );
            }
            let split = args
                .get("split_collections")
                .map(|v| v.as_bool().context("Expected boolean split_collections"))
                .transpose()?
                .unwrap_or(false);
            ensure!(
                !split || target == "fivem",
                "Split collections requires FiveM"
            );
            let do_export = |output: &Path| -> Result<std::path::PathBuf> {
                match target {
                    "fivem" if split => crate::publish::export_collections(
                        output,
                        resource_name,
                        &p,
                        inspector,
                        enhanced,
                    ),
                    "fivem" => crate::publish::export_editions(
                        output,
                        resource_name,
                        &p,
                        inspector,
                        enhanced,
                    ),
                    "altv" => crate::altv::export(output, resource_name, &p),
                    "ragemp" => crate::dlc::export_project(
                        output,
                        resource_name,
                        &p,
                        crate::dlc::Target::RageMp,
                        None,
                    ),
                    "single_player" => crate::dlc::export_project(
                        output,
                        resource_name,
                        &p,
                        crate::dlc::Target::SinglePlayer,
                        p.single_player_order,
                    ),
                    _ => anyhow::bail!("Unknown export target"),
                }
            };
            if let Some((offset, limit)) = page {
                let staged = file::create_staged_preview(
                    preview_revision()?,
                    target.to_string(),
                    audit,
                    included.clone(),
                    (expansion.extra_drawables > 0).then_some(expansion),
                    do_export,
                )?;
                return finish(preview_report(&staged, offset, limit)?);
            }
            let resource = do_export(Path::new(string("output")?))?;
            let mut report = json!({"resource":resource,"warnings":audit.findings,"warning_count":audit.warnings,"next_warning_offset":audit.next_offset});
            if expansion.extra_drawables > 0 {
                report["expansion"] = json!(expansion);
            }
            finish(report)
        }
        "export_turntable" => {
            let item = p.items.get(index("item")?).context("Item out of range")?;
            let texture = if args.get("variation").is_some() {
                Some(
                    item.textures
                        .get(index("variation")?)
                        .context("Variation out of range")?,
                )
            } else {
                item.preview_texture()
            };
            let camera = |key: &str, default: f32, min: f64, max: f64| -> Result<f32> {
                let Some(value) = args.get(key) else {
                    return Ok(default);
                };
                let value = value
                    .as_f64()
                    .with_context(|| format!("Expected number {key}"))?;
                ensure!(
                    value.is_finite() && (min..=max).contains(&value),
                    "{key} out of range"
                );
                Ok(value as f32)
            };
            let saved = render_camera(&p, args)?;
            let yaw = camera(
                "yaw",
                saved.angles_zoom[0],
                -std::f64::consts::TAU,
                std::f64::consts::TAU,
            )?;
            let pitch = camera("pitch", saved.angles_zoom[1], -1.57, 1.57)?;
            let zoom = camera("zoom", saved.angles_zoom[2], 0.1, 8.)?;
            let transparent = args
                .get("transparent")
                .map(|value| value.as_bool().context("Expected boolean transparent"))
                .transpose()?
                .unwrap_or(false);
            let destination = Path::new(string("destination")?);
            let model = render_model(item, args)?;
            let lod = args.get("lod").map(|_| index("lod")).transpose()?;
            let entry = args
                .get("entry")
                .map(|_| index("entry"))
                .transpose()?
                .unwrap_or_default();
            let preview = Preview::load_at(model, texture.map(Path::new), lod, entry)?;
            crate::DesktopRenderer {
                backdrop: background(args)?,
                ..Default::default()
            }
            .turntable_gif(
                &preview,
                crate::preview::ViewportCamera::new([yaw, pitch, zoom], saved.pan),
                transparent,
                destination,
            )?;
            text(json!({"destination":destination,"frames":60,"width":512,"height":512}))
        }
        "save_outfit" => text(outfit::save(args, &p.items)?),
        "preview_outfit" | "export_outfit_turntable" => {
            let path = Path::new(string("outfit")?);
            crate::grzy::local(path)?;
            ensure!(
                path.extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("voutfit"))
                    && project::store::unlinked(path)?.is_some_and(|m| m.is_file()),
                "Choose a local .voutfit file"
            );
            let size =
                args.get("size")
                    .map_or(Some(512), Value::as_u64)
                    .filter(|s| (128..=2048).contains(s))
                    .context("Expected an integer size from 128 to 2048")? as u32;
            let transparent = args
                .get("transparent")
                .map_or(Some(false), Value::as_bool)
                .context("Expected boolean transparent")?;
            let (view, camera) = if args
                .get("available_only")
                .map_or(Some(false), Value::as_bool)
                .context("Expected boolean available_only")?
            {
                crate::tools::State::available_outfit(&p.items, path)?
            } else {
                crate::tools::State::saved_outfit(&p.items, path)?
            };
            if name == "export_outfit_turntable" {
                let destination = Path::new(string("destination")?);
                crate::grzy::local(destination)?;
                crate::DesktopRenderer {
                    backdrop: background(args)?,
                    ..Default::default()
                }
                .turntable_gif(&view, camera, transparent, destination)?;
                return text(
                    json!({"destination":destination,"frames":60,"width":512,"height":512}),
                );
            }
            let tmp = tempfile::tempdir()?;
            let file = tmp.path().join("outfit.png");
            view.save_with_background(&file, camera, [size; 2], transparent, background(args)?)?;
            Ok(
                json!({"type":"image","mimeType":"image/png","data":STANDARD.encode(std::fs::read(file)?)}),
            )
        }
        _ => anyhow::bail!("Unknown tool"),
    }
}

fn apply_project_limits(p: &mut project::Project, args: &Value) -> Result<bool> {
    fn limit(value: &Value, allowed: &[u32]) -> Result<Option<u32>> {
        let value: Option<u32> = serde_json::from_value(value.clone())?;
        ensure!(
            value.is_none_or(|v| allowed.contains(&v)),
            "Unsupported texture size limit"
        );
        Ok(value)
    }
    let mut changed = false;
    if let Some(value) = args.get("texture_limit") {
        p.texture_limit = limit(value, &[512, 1024, 2048])?;
        changed = true;
    }
    for (key, setting) in [
        ("mute_ytd_advice", &mut p.mute_ytd_advice),
        ("mute_embedded_advice", &mut p.mute_embedded_advice),
    ] {
        if let Some(value) = args.get(key) {
            *setting = value
                .as_bool()
                .with_context(|| format!("Expected boolean for {key}"))?;
            changed = true;
        }
    }
    if let Some(value) = args.get("map_limits") {
        let values = value.as_array().context("Expected three map limits")?;
        ensure!(values.len() == 3, "Expected three map limits");
        let mut limits = [None; 3];
        for (field, value) in limits.iter_mut().zip(values) {
            *field = limit(value, &[512, 1024, 2048, 4096])?;
        }
        p.map_limits = limits;
        changed = true;
    }
    Ok(changed)
}

fn apply_resource_cap(project: &mut project::Project, args: &Value) -> Result<()> {
    if let Some(value) = args.get("resource_size_cap_bytes") {
        project.resource_size_cap_bytes = Some(
            value
                .as_u64()
                .filter(|&cap| cap > 0)
                .context("Expected a positive integer resource_size_cap_bytes")?,
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn project_limits_keep_reset_and_validate() -> Result<()> {
        let mut p = project::Project {
            texture_limit: Some(1024),
            map_limits: [Some(512); 3],
            ..Default::default()
        };
        assert!(!apply_project_limits(&mut p, &json!({}))?);
        assert_eq!(p.texture_limit, Some(1024));
        assert_eq!(p.map_limits, [Some(512); 3]);
        assert!(apply_project_limits(
            &mut p,
            &json!({"texture_limit":null,"map_limits":[4096,null,2048]})
        )?);
        assert_eq!(p.texture_limit, None);
        assert_eq!(p.map_limits, [Some(4096), None, Some(2048)]);
        assert!(apply_project_limits(
            &mut p,
            &json!({"mute_ytd_advice":true})
        )?);
        assert!(p.mute_ytd_advice && !p.mute_embedded_advice);
        assert!(apply_project_limits(
            &mut p,
            &json!({"mute_embedded_advice":true})
        )?);
        assert!(p.mute_ytd_advice && p.mute_embedded_advice);
        assert!(apply_project_limits(&mut p, &json!({"mute_ytd_advice":"true"})).is_err());
        for args in [
            json!({"texture_limit":4096}),
            json!({"texture_limit":0}),
            json!({"map_limits":[512]}),
            json!({"map_limits":[512,123,512]}),
            json!({"map_limits":null}),
        ] {
            assert!(apply_project_limits(&mut p, &args).is_err());
        }
        Ok(())
    }
    #[test]
    fn staged_failure_leaves_no_partial_project() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let source = dir.path().join("body.ydd");
        std::fs::write(&source, b"source")?;
        let mut p = project::Project::default();
        for path in [&source, &dir.path().join("missing/body.ydd")] {
            p.items.push(crate::pack::Item {
                model: path.to_string_lossy().into_owned(),
                ..Default::default()
            });
        }
        let target = dir.path().join("destination");
        assert!(create_directory(&target, |stage| project::stage_new(stage, p)).is_err());
        assert!(!target.exists());
        assert_eq!(std::fs::read_dir(dir.path())?.count(), 1);
        assert_eq!(std::fs::read(source)?, b"source");
        Ok(())
    }

    #[test]
    fn paged_inspection_checks_only_returned_rows() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("pack.vcloth");
        let mut p = project::Project::default();
        for model in ["missing.ydd", "present.ydd"] {
            p.items.push(crate::pack::Item {
                model: model.into(),
                ..Default::default()
            });
        }
        std::fs::write(dir.path().join("present.ydd"), b"model")?;
        std::fs::write(&file, serde_json::to_vec(&p)?)?;
        let (page, total, start) = project::open_page(&file, 1, 20)?;
        assert_eq!((page.items.len(), total, start), (1, 2, 1));
        assert!(page.items[0].model.ends_with("present.ydd"));
        assert!(project::open_page(&file, 0, 1).is_err());
        assert!(project::open(&file).is_err());
        let (page, _, start) = project::open_page(&file, u64::MAX, 20)?;
        assert!(page.items.is_empty());
        assert_eq!(start, 2);
        Ok(())
    }

    #[test]
    #[ignore = "Compares two publication strategies using identical local files"]
    fn compare_staged_writes() -> Result<()> {
        let dir = tempfile::tempdir_in("target")?;
        let mut p = project::Project::default();
        for i in 0..512u32 {
            let src = dir.path().join(i.to_string());
            std::fs::create_dir(&src)?;
            let asset = |ext: &str| -> Result<String> {
                let path = src.join(format!("body_{}.{ext}", i % 64));
                std::fs::write(&path, i.to_le_bytes())?;
                Ok(path.to_string_lossy().into_owned())
            };
            p.items.push(crate::pack::Item {
                model: asset("ydd")?,
                textures: vec![asset("ytd")?],
                ..Default::default()
            });
        }
        let mut expected = None;
        for (run, direct) in [false, true, true, false].into_iter().enumerate() {
            let dest = dir.path().join(format!("result{run}"));
            let copy = p.clone();
            let start = std::time::Instant::now();
            create_directory(&dest, |stage| {
                if direct {
                    project::stage_new(stage, copy)
                } else {
                    project::save(&stage.join("pack.vcloth"), &copy)
                }
            })?;
            eprintln!("Direct staging {direct}, 1024 files {:?}", start.elapsed());
            let manifest = dest.join("pack.vcloth");
            let bytes = std::fs::read(&manifest)?;
            assert_eq!(expected.get_or_insert_with(|| bytes.clone()), &bytes);
            for (idx, item) in project::open(&manifest)?.items.iter().enumerate() {
                for path in [&item.model, &item.textures[0]] {
                    assert_eq!(std::fs::read(path)?, (idx as u32).to_le_bytes());
                }
            }
        }
        Ok(())
    }
    #[test]
    fn grzy_import_requires_an_explicit_asset_root_and_valid_save() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let source = dir.path().join("input.json");
        let target = dir.path().join("result");
        std::fs::write(&source, br#"{"Addons":"invalid"}"#)?;
        let mut request = json!({"name":"import_grzy_project","arguments":{"source":source,"destination":target}});
        assert!(call(&request).unwrap_err().to_string().contains("root"));
        request["arguments"]["root"] = json!(dir.path());
        assert!(call(&request).is_err());
        assert!(!target.exists());
        Ok(())
    }
    #[test]
    fn linked_import_never_replaces_a_project_or_draft() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let source = dir.path().join("clothes");
        std::fs::create_dir(&source)?;
        let model = source.join("jbib_000_u.ydd");
        std::fs::write(&model, b"original")?;
        let path = dir.path().join("local.vcloth");
        let mut request = json!({"name":"import_project","arguments":{"source":source,"destination":path,"gender":"male","addon":true,"link_assets":true}});
        let draft = project::draft_path(&path);
        std::fs::write(&draft, b"recover me")?;
        assert!(call(&request).is_err());
        assert_eq!(std::fs::read(&draft)?, b"recover me");
        std::fs::remove_file(draft)?;
        call(&request)?;
        let saved = std::fs::read(&path)?;
        assert!(call(&request).is_err());
        assert_eq!(saved, std::fs::read(&path)?);
        assert!(!path.with_extension("vcloth.assets").exists());
        std::fs::write(&model, b"changed")?;
        let reopened = project::open(&path)?;
        assert!(reopened.link_assets);
        assert_eq!(std::fs::read(&reopened.items[0].model)?, b"changed");
        request["arguments"]["destination"] = json!(dir.path().join("other/pack.vcloth"));
        assert!(call(&request).is_err());
        Ok(())
    }
    #[test]
    fn linked_replacement_import_keeps_generated_gaps_after_scratch_cleanup() -> Result<()> {
        // A manifest beside the source tempdir also has the importer's
        // scratch directory beneath its linking base.
        let source = tempfile::tempdir()?;
        let manifest = source.path().with_added_extension("vcloth");
        let stream = source.path().join("stream");
        std::fs::create_dir(&stream)?;
        std::fs::write(source.path().join("fxmanifest.lua"), "game 'gta5'")?;
        std::fs::write(stream.join("jbib_000_u.ydd"), b"model")?;
        let png = source.path().join("color.png");
        image::RgbaImage::from_pixel(4, 4, image::Rgba([32, 64, 128, 255])).save(&png)?;
        for letter in ["b", "d"] {
            let name = format!("jbib_diff_000_{letter}_uni");
            crate::texture::write_clothing_ytd(&png, &name, &stream.join(format!("{name}.ytd")))?;
        }
        call(&json!({"name":"import_project","arguments":{
            "source":source.path(),"destination":manifest,"gender":"male",
            "addon":false,"link_assets":true
        }}))?;

        // Move the complete linked project together, leaving no sidecars in temp.
        let moved = tempfile::tempdir()?;
        for path in [
            source.keep(),
            manifest.clone(),
            manifest.with_added_extension("lock"),
            manifest.with_added_extension("assets"),
        ] {
            std::fs::rename(&path, moved.path().join(path.file_name().unwrap()))?;
        }
        let manifest = moved.path().join(manifest.file_name().unwrap());
        let saved = project::open(&manifest)?;
        assert!(saved.link_assets && !saved.addon);
        let item = &saved.items[0];
        assert_eq!(item.texture_gaps, [0, 2].into());
        assert_eq!(item.textures.len(), 4);
        let managed = manifest.with_added_extension("assets");
        for n in [0, 2] {
            assert!(Path::new(&item.textures[n]).starts_with(&managed));
            assert!(Path::new(&item.textures[n]).is_file());
        }
        for (n, letter) in [(1, "b"), (3, "d")] {
            let relative = format!("stream/jbib_diff_000_{letter}_uni.ytd");
            assert!(Path::new(&item.textures[n]).ends_with(relative));
        }
        Ok(())
    }

    #[test]
    fn paired_import_rejects_destination_inside_the_source() -> Result<()> {
        let source = tempfile::tempdir()?;
        for edition in ["Legacy", "Enhanced"] {
            let resource = source.path().join(edition).join("demo");
            std::fs::create_dir_all(resource.join("stream"))?;
            std::fs::write(resource.join("fxmanifest.lua"), "fx_version 'cerulean'")?;
        }
        let target = source.path().join("Legacy").join("copy");
        let err = call(&json!({"name":"import_project","arguments":{
            "source":source.path(),"destination":target,"gender":"male"
        }}))
        .unwrap_err();
        assert!(err.to_string().contains("outside the original resource"));
        assert!(!target.exists());
        Ok(())
    }

    #[test]
    fn revision_is_independent_and_preserves_order() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let source = dir.path();
        for file in ["jbib_000_u.ydd", "jbib_001_u.ydd"] {
            std::fs::write(source.join(file), [1])?;
        }
        let original = source.join("original");
        call(
            &json!({"name":"import_project","arguments":{"source":source,"destination":original,"gender":"male","addon":true}}),
        )?;
        let project = original.join("pack.vcloth");
        let destination = source.join("revision");
        let mut edit = json!({"name":"edit_project","arguments":{"project":project,"destination":destination,"item":0,"tags":["first"],"move_to":2}});
        assert!(call(&edit).is_err());
        assert!(!destination.exists());
        edit["arguments"]["move_to"] = json!(1);
        call(&edit)?;
        assert!(call(&edit).is_err());
        let before = project::open(&project)?;
        let after = project::open(&destination.join("pack.vcloth"))?;
        assert_eq!(before.items[0].index, after.items[1].index);
        assert_eq!(before.items[1].index, after.items[0].index);
        assert!(before.items[0].tags.is_empty());
        assert_eq!(after.items[1].tags, ["first"]);
        assert!(Path::new(&after.items[1].model).starts_with(destination));
        let thumbs = source.join("thumbnails");
        assert!(call(&json!({"name":"export_thumbnails","arguments":{"project":project,"destination":thumbs}})).is_err());
        assert!(!thumbs.exists());
        Ok(())
    }
    #[test]
    fn project_folder_requires_one_document() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let folder = dir.path().to_str().unwrap();
        assert!(project_file(folder).is_err());
        let path = dir.path().join("work.vcloth");
        project::save(&path, &Default::default())?;
        assert_eq!(project_file(folder)?, path);
        project::save(&dir.path().join("copy.vcloth"), &Default::default())?;
        assert!(project_file(folder).is_err());
        assert_eq!(project_file(path.to_str().unwrap())?, path);
        Ok(())
    }
    #[test]
    #[cfg(windows)]
    fn import_waits_for_a_transient_windows_folder_handle() -> Result<()> {
        use std::os::windows::fs::OpenOptionsExt;
        let root = tempfile::tempdir()?;
        for lock_file in [true, false] {
            let dest = root.path().join(if lock_file { "file" } else { "folder" });
            std::thread::scope(|scope| {
                create_directory(&dest, |stage| {
                    std::fs::write(stage.join("pack.vcloth"), b"created once")?;
                    // FILE_FLAG_BACKUP_SEMANTICS opens the directory. Omit
                    // FILE_SHARE_DELETE to reproduce a reader blocking rename.
                    let target = if lock_file {
                        stage.join("pack.vcloth")
                    } else {
                        stage.to_owned()
                    };
                    let reader = std::fs::OpenOptions::new()
                        .read(true)
                        .share_mode(3)
                        .custom_flags(0x02000000)
                        .open(target)?;
                    scope.spawn(move || {
                        std::thread::sleep(std::time::Duration::from_millis(80));
                        drop(reader);
                    });
                    Ok(())
                })
            })?;
            assert_eq!(std::fs::read(dest.join("pack.vcloth"))?, b"created once");
        }
        Ok(())
    }
    #[test]
    fn import_resource_rules_into_managed_project() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let source = crate::pack::recover::fixture(dir.path())?;
        let dest = dir.path().join("work");
        let imported = call(
            &json!({"name":"import_project","arguments":{"source":source,"destination":dest,"gender":"male","addon":true}}),
        )?;
        let report: Value = serde_json::from_str(imported["text"].as_str().unwrap())?;
        assert_eq!(report["warnings"], json!([]));
        let saved = project::open(&dest.join("pack.vcloth"))?;
        assert_eq!(
            crate::pack::conditional_switches(&saved.items)?[0].alternate,
            2
        );
        assert!(saved.items.iter().any(|i| i.hair_scale() == Some(0.75)));
        assert!(saved.items.iter().any(|i| i.first_person_mask.is_some()));
        Ok(())
    }
    #[test]
    fn protocol() {
        assert!(respond(&json!({"method":"notifications/initialized"})).is_none());
        let init = respond(
            &json!({"id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}),
        )
        .unwrap();
        assert_eq!(init["result"]["protocolVersion"], "2025-06-18");
        let response = respond(&json!({"id":2,"method":"tools/list"})).unwrap();
        let tools = response["result"]["tools"].as_array().unwrap();
        assert!(tools.iter().any(|t| t["name"] == "edit_tattoo"));
        assert_eq!(
            tools
                .iter()
                .map(|t| t["name"].as_str().unwrap())
                .collect::<std::collections::HashSet<_>>()
                .len(),
            tools.len()
        );
        assert_eq!(response["id"], 2);
        assert_eq!(
            respond(&json!({"method":"tools/call","id":1})).unwrap()["result"]["isError"],
            true
        );
    }
    #[test]
    fn saved_empty_slot_rule_stages_drawable_and_skips_missing_texture() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let source = root.join("source.ydd");
        let mut header = [0; 16];
        header[..4].copy_from_slice(b"RSC7");
        header[4..8].copy_from_slice(&165u32.to_le_bytes());
        header[8..12].copy_from_slice(&(1u32 << 27).to_le_bytes());
        let mut data = vec![0; 512];
        for (at, target) in [
            (0x30, 0x40),
            (0x40, 0x80),
            (0xd0, 0x100),
            (0x100, 0x110),
            (0x110, 0x120),
            (0x128, 0x138),
            (0x138, 0x140),
            (0x158, 0x188),
            (0x178, 0x1b0),
            (0x1c0, 0x1d0),
        ] {
            data[at..at + 8].copy_from_slice(&(0x5000_0000u64 | target).to_le_bytes());
        }
        for at in [0x38, 0x108, 0x130] {
            data[at] = 1;
        }
        data[0x1a0] = 3;
        data[0x1b8] = 3;
        data[0x1d2] = 1;
        data[0x1d4] = 2;
        crate::texture::write_resource(&source, &header, &data)?;
        let before = std::fs::read(&source)?;
        let mut project = project::Project {
            addon: true,
            items: vec![pack::Item {
                model: source.to_string_lossy().into_owned(),
                slot: "jbib".into(),
                gender: "male".into(),
                suffix: "u".into(),
                tags: vec!["Draft".into()],
                ..Default::default()
            }],
            ..Default::default()
        };
        let mut later = project.items[0].clone();
        later.tags.clear();
        later.index = 1;
        project.items.push(later);
        let manifest = root.join("source.vcloth");
        project::save(&manifest, &project)?;
        let destination = root.join("revision");
        call(&json!({"name":"set_tag_build_rule","arguments":{
            "project":manifest,"destination":destination,"tag":"draft",
            "remove_from_build":true,"keep_as_empty_slot":true
        }}))?;
        let revision = destination.join("pack.vcloth");
        let mut saved: project::Project = serde_json::from_slice(&std::fs::read(&revision)?)?;
        assert!(saved.keeps_tag_as_empty_slot("DRAFT"));
        saved.items[0].textures.push("missing.ytd".into());
        std::fs::write(&revision, serde_json::to_vec(&saved)?)?;
        let staged = tempfile::tempdir()?;
        let (build, indices) = project::open_fivem_build(&revision, staged.path())?;
        assert_eq!(indices, Some(vec![0, 1]));
        assert!(build.items[0].reserved_drawable);
        assert!(build.items[0].textures.is_empty());
        assert_eq!(build.items[1].index, 1);
        assert_eq!(
            &crate::preview::Resource::open(Path::new(&build.items[0].model))?.0[0x1d0..0x1d6],
            &[0; 6]
        );
        let output = call(&json!({"name":"build_project","arguments":{
            "project":revision,"output":root,"name":"reserved_demo"
        }}))?;
        let report: Value = serde_json::from_str(output["text"].as_str().unwrap())?;
        assert_eq!(report["included_items"], json!([0, 1]));
        let names: Vec<_> = walkdir::WalkDir::new(root.join("reserved_demo").join("stream"))
            .into_iter()
            .collect::<std::result::Result<Vec<_>, _>>()?
            .into_iter()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        assert!(names.iter().any(|name| name.ends_with("^jbib_000_u.ydd")));
        assert!(names.iter().any(|name| name.ends_with("^jbib_001_u.ydd")));
        assert_eq!(std::fs::read(&source)?, before);

        let enhanced = root.join("enhanced_counterparts");
        std::fs::create_dir(&enhanced)?;
        let original_name = Path::new(build.items[0].keep_slot_source.as_ref().unwrap())
            .file_name()
            .unwrap();
        let blank_name = Path::new(original_name).with_extension("keep-slot.ydd");
        let filled_name = Path::new(&build.items[1].model).file_name().unwrap();
        let enhanced_filled = [0x42; 32];
        let enhanced_blank = [0x24; 32];
        std::fs::write(enhanced.join(original_name), enhanced_filled)?;
        std::fs::write(enhanced.join(filled_name), enhanced_filled)?;
        let args = json!({
            "project": revision, "output": root, "name": "paired_reserved",
            "enhanced_folder": enhanced
        });
        let paired = || call(&json!({"name": "build_project", "arguments": args}));
        assert!(
            format!("{:#}", paired().unwrap_err())
                .contains("Missing explicit Enhanced Keep slot blank")
        );
        assert!(!root.join("paired_reserved").exists());

        std::fs::write(enhanced.join(&blank_name), enhanced_blank)?;
        let duplicates = enhanced.join("duplicates");
        std::fs::create_dir(&duplicates)?;
        std::fs::write(duplicates.join(&blank_name), [0x99; 32])?;
        assert!(format!("{:#}", paired().unwrap_err()).contains("Multiple Enhanced files named"));
        assert!(!root.join("paired_reserved").exists());
        std::fs::remove_file(duplicates.join(&blank_name))?;
        std::fs::remove_dir(&duplicates)?;

        let mut preview_args = args.clone();
        preview_args.as_object_mut().unwrap().remove("output");
        let preview = call(&json!({"name":"preview_build","arguments":preview_args}))?;
        paired()?;
        let paired_root = root.join("paired_reserved");
        let preview: Value = serde_json::from_str(preview["text"].as_str().unwrap())?;
        assert_eq!(
            preview["files"],
            pack::preview_files(&paired_root, 0, 100)?["files"]
        );

        let split_root = crate::publish::export_collections(
            root,
            "paired_split",
            &build,
            false,
            Some(&enhanced),
        )?;
        for output in [paired_root, split_root] {
            let mut drawables = 0;
            for entry in walkdir::WalkDir::new(&output) {
                let entry = entry?;
                if entry.path().extension().is_none_or(|ext| ext != "ydd") {
                    continue;
                }
                let name = entry.file_name().to_string_lossy();
                let bytes = std::fs::read(entry.path())?;
                let modern = entry
                    .path()
                    .components()
                    .any(|part| part.as_os_str() == "Enhanced");
                if name.ends_with("^jbib_000_u.ydd") {
                    if modern {
                        assert_eq!(bytes, enhanced_blank);
                    } else {
                        assert_eq!(
                            &crate::preview::Resource::open(entry.path())?.0[0x1d0..0x1d6],
                            &[0; 6],
                        );
                    }
                } else {
                    assert!(name.ends_with("^jbib_001_u.ydd"), "{name}");
                    assert_eq!(
                        bytes,
                        if modern {
                            enhanced_filled.as_slice()
                        } else {
                            &before
                        }
                    );
                }
                drawables += 1;
            }
            assert_eq!(drawables, 4);
        }
        assert_eq!(
            std::fs::read(enhanced.join(original_name))?,
            enhanced_filled
        );
        let zip_path = root.join("paired.zip");
        crate::package::export_resource_zip(
            &zip_path,
            "paired_zip",
            &build,
            false,
            Some(&enhanced),
        )?;
        let mut zip = zip::ZipArchive::new(std::fs::File::open(zip_path)?)?;
        let blank_entry = zip
            .file_names()
            .find(|name| name.starts_with("Enhanced/") && name.ends_with("^jbib_000_u.ydd"))
            .context("Missing reserved Enhanced drawable in ZIP")?
            .to_owned();
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(&mut zip.by_name(&blank_entry)?, &mut bytes)?;
        assert_eq!(bytes, enhanced_blank);
        assert_eq!(std::fs::read(enhanced.join(&blank_name))?, enhanced_blank);
        assert_eq!(std::fs::read(&source)?, before);

        let mut linked = project.clone();
        linked.set_keep_empty_slot("draft", true)?;
        linked.items[0].slot = "uppr".into();
        linked.items[1]
            .alternates
            .push(source.to_string_lossy().into_owned());
        pack::set_conditional_switch(&mut linked.items, 0, 1, 1, true)?;
        assert!(
            linked
                .fivem_build(staged.path())
                .err()
                .unwrap()
                .to_string()
                .contains("linked garments 1 and 2")
        );
        assert!(linked.keeps_tag_as_empty_slot("draft"));
        let (selection, indices) = linked.build_selection(&[0].into_iter().collect())?;
        assert_eq!(indices, [0, 1]);
        assert!(selection.keep_empty_slot_tags.is_empty());
        assert!(!selection.items[0].reserved_drawable);
        Ok(())
    }

    #[test]
    fn metadata_tag_rules_filter_built_rows_without_renumbering() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let model = root.join("fixture.ydd");
        std::fs::write(&model, b"RSC7abcdefghijklm")?;
        let texture = root.join("fixture.ytd");
        std::fs::write(&texture, b"RSC7abcdefghijklm")?;
        let item = |slot: &str, index, tagged| pack::Item {
            model: model.to_string_lossy().into_owned(),
            slot: slot.into(),
            textures: vec![texture.to_string_lossy().into_owned()],
            gender: "male".into(),
            index,
            tags: if tagged {
                vec!["Private".into()]
            } else {
                vec![]
            },
            ..Default::default()
        };
        let mut source = project::Project {
            addon: true,
            clothes_dump: true,
            items: vec![
                item("feet", 0, true),
                item("feet", 1, false),
                item("p_head", 0, true),
                item("p_head", 1, false),
                item("uppr", 0, true),
                item("uppr", 1, false),
                item("hair", 0, false),
                item("hair", 1, true),
            ],
            ..Default::default()
        };
        for row in &mut source.items {
            row.set_shop_price(0, 100)?;
        }
        for row in &mut source.items[..2] {
            row.set_heel_height(Some(1.0))?;
        }
        for row in &mut source.items[2..4] {
            row.set_hair_scale(Some(0.5))?;
            row.equip_blink = true;
        }
        for row in &mut source.items[4..] {
            row.alternates.push(row.model.clone());
        }
        pack::set_conditional_switch(&mut source.items, 4, 6, 1, true)?;
        pack::set_conditional_switch(&mut source.items, 5, 6, 1, true)?;
        pack::set_conditional_switch(&mut source.items, 5, 7, 1, true)?;
        let manifest = root.join("source.vcloth");
        project::save(&manifest, &source)?;
        let before = std::fs::read(&manifest)?;
        let revision = root.join("revision");
        call(&json!({"name":"set_tag_build_rule","arguments":{
            "project":manifest,"destination":revision,"tag":"private",
            "omit_shop":true,"omit_alternate_variations":true,"omit_creature":true,
            "omit_first_person":true,"omit_clothes_dump":true
        }}))?;
        let saved = revision.join("pack.vcloth");
        let preview =
            call(&json!({"name":"preview_build","arguments":{"project":saved,"name":"demo"}}))?;
        let built = call(
            &json!({"name":"build_project","arguments":{"project":saved,"output":root,"name":"demo"}}),
        )?;
        let report =
            |response: Value| serde_json::from_str::<Value>(response["text"].as_str().unwrap());
        let built = report(built)?;
        let output = std::path::PathBuf::from(built["resource"].as_str().unwrap());
        assert_eq!(
            report(preview)?["files"],
            pack::preview_files(&output, 0, 100)?["files"]
        );
        let read = |name: &str| std::fs::read_to_string(output.join(name));
        let shop = read("mp_m_freemode_01_demo.meta")?;
        let doc = roxmltree::Document::parse(&shop)?;
        for field in ["pedComponents", "pedProps"] {
            let rows = doc
                .descendants()
                .find(|node| node.has_tag_name(field))
                .unwrap();
            assert_eq!(
                rows.children().filter(|node| node.is_element()).count(),
                if field == "pedProps" { 1 } else { 3 }
            );
        }
        let dump: Value = serde_json::from_str(&read("clothes_dump.json")?)?;
        assert_eq!(dump[0]["Props"][0]["RelativeCollectionDrawableId"], 1);
        assert_eq!(dump[0]["Props"][0]["DrawableId"], 215);
        let fps = read("first_person_alternates_demo.meta")?;
        assert!(!fps.contains("uppr_000"));
        assert!(fps.contains("uppr_001"));
        let effects = read("first_person_demo.meta")?;
        assert!(!effects.contains(r#"<localIndex value="0"/>"#));
        assert!(effects.contains(r#"<localIndex value="1"/>"#));
        let alternate = read("pedalternativevariations_demo.meta")?;
        assert_eq!(alternate.matches("<index value=\"1\"").count(), 1);
        assert_eq!(alternate.matches("<sourceAssets>").count(), 1);
        let creature = output.join("stream/mp_creaturemetadata_m_demo.ymt");
        let mut expected = project::open(&saved)?;
        expected.metadata_tag_rules.clear();
        expected.items[0].set_heel_height(None)?;
        expected.items[2].set_hair_scale(None)?;
        let expected_dir = tempfile::tempdir()?;
        let expected_output =
            crate::publish::export_project(expected_dir.path(), "demo", &expected, false)?;
        assert_eq!(
            std::fs::read(creature)?,
            std::fs::read(expected_output.join("stream/mp_creaturemetadata_m_demo.ymt"))?
        );
        assert_eq!(
            std::fs::read(output.join("stream/mp_m_freemode_01_demo.ymt"))?,
            std::fs::read(expected_output.join("stream/mp_m_freemode_01_demo.ymt"))?
        );
        for suffix in ["uppr_000_u", "uppr_000_u_1", "uppr_001_u_1"] {
            assert_eq!(
                std::fs::read(output.join(format!("stream/mp_m_freemode_01_demo^{suffix}.ydd")))?,
                b"RSC7abcdefghijklm"
            );
        }
        assert_eq!(std::fs::read(manifest)?, before);
        assert_eq!(
            pack::conditional_switches(&project::open(&saved)?.items)?.len(),
            3
        );
        Ok(())
    }

    #[test]
    fn saved_remove_from_build_roundtrip() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let item = |name: &str, slot: &str, tags: Vec<String>| -> Result<pack::Item> {
            let model = root.join(name);
            std::fs::write(&model, b"RSC7abcdefghijklm")?;
            Ok(pack::Item {
                model: model.to_string_lossy().into_owned(),
                slot: slot.into(),
                gender: "male".into(),
                tags,
                ..Default::default()
            })
        };
        let mut project = project::Project {
            addon: true,
            items: vec![
                item("omit.ydd", "jbib", vec![" Off ".into()])?,
                item("keep.ydd", "jbib", vec![])?,
                item("prop.ydd", "p_head", vec!["off".into()])?,
            ],
            ..Default::default()
        };
        project.set_remove_from_build("OFF", true)?;
        let project_file = root.join("test.vcloth");
        project::save(&project_file, &project)?;
        let saved = project::open(&project_file)?;
        assert_eq!(saved.remove_from_build_tags, ["OFF"]);
        assert_eq!(saved.items.len(), 3);
        let mut linked = saved.clone();
        linked.items[0].slot = "uppr".into();
        let alternate = linked.items[1].model.clone();
        linked.items[1].alternates.push(alternate);
        pack::set_conditional_switch(&mut linked.items, 0, 1, 1, true)?;
        assert!(
            linked
                .fivem_build(dir.path())
                .err()
                .unwrap()
                .to_string()
                .contains("linked garments 1 and 2")
        );
        let (marked, _) = saved.build_selection(&[0].into_iter().collect())?;
        assert!(marked.remove_from_build_tags.is_empty());

        std::fs::remove_file(&saved.items[0].model)?;
        std::fs::remove_file(&saved.items[2].model)?;
        let manifest = std::fs::read(&project_file)?;
        let preview = call(
            &json!({"name":"preview_build","arguments":{"project":project_file,"name":"demo"}}),
        )?;
        let report: Value = serde_json::from_str(preview["text"].as_str().unwrap())?;
        assert_eq!(report["included_items"], json!([1]));
        let build = call(
            &json!({"name":"build_project","arguments":{"project":project_file,"output":root,"name":"demo"}}),
        )?;
        let report: Value = serde_json::from_str(build["text"].as_str().unwrap())?;
        assert_eq!(report["included_items"], json!([1]));
        let models = walkdir::WalkDir::new(root.join("demo/stream"))
            .into_iter()
            .collect::<std::result::Result<Vec<_>, _>>()?
            .into_iter()
            .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "ydd"))
            .count();
        assert_eq!(models, 1);
        assert_eq!(std::fs::read(&project_file)?, manifest);
        Ok(())
    }

    #[test]
    fn check_project_keeps_expansion_on_cached_pages() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let model = dir.path().join("hat.ydd");
        let texture = dir.path().join("hat.ytd");
        std::fs::write(&model, b"RSC7abcdefghijklmnop")?;
        std::fs::write(&texture, b"RSC7abcdefghijklmnop")?;
        let project = project::Project {
            addon: true,
            items: vec![pack::Item {
                gender: "female".into(),
                slot: "p_head".into(),
                model: model.display().to_string(),
                textures: vec![texture.display().to_string(); 28],
                ..Default::default()
            }],
            ..Default::default()
        };
        let file = dir.path().join("check.vcloth");
        project::create_linked(&file, project, None)?;
        let mut request = json!({"name":"check_project","arguments":{
            "project":file,"items":[0],"limit":1
        }});
        let check = |request: &Value| -> Result<Value> {
            let response = call(request)?;
            Ok(serde_json::from_str(response["text"].as_str().unwrap())?)
        };
        let first = check(&request)?;
        assert_eq!(first["expansion"]["extra_drawables"], 1);
        assert_eq!(first["expansion"]["extra_model_bytes"], 20);
        assert_eq!(first["next_offset"], 1);
        assert!(first["report_id"].is_string());
        std::fs::remove_file(model)?;
        request["arguments"]["offset"] = first["next_offset"].clone();
        let latest = check(&request)?;
        request["arguments"]["report_id"] = first["report_id"].clone();
        let explicit = check(&request)?;
        assert_eq!(latest, explicit);
        assert_eq!(explicit["offset"], 1);
        assert_eq!(explicit["included_items"], json!([0]));
        assert_eq!(explicit["expansion"], first["expansion"]);
        Ok(())
    }

    #[test]
    fn import_and_block_invalid_build() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let source = dir.path();
        std::fs::write(source.join("jbib_000_u.ydd"), [1])?;
        let destination = source.join("new");
        let import = json!({"name":"import_project","arguments":{"source":source,"destination":destination,"gender":"male","addon":true}});
        call(&import)?;
        assert!(call(&import).is_err());
        let project = destination.join("pack.vcloth");
        let check = call(&json!({"name":"check_project","arguments":{"project":project}}))?;
        let report: Value = serde_json::from_str(check["text"].as_str().unwrap())?;
        assert_eq!(report["valid"], false);
        assert!(report.get("expansion").is_none());
        assert!(call(&json!({"name":"build_project","arguments":{"project":project,"output":source,"name":"demo"}})).is_err());
        assert!(!source.join("demo").exists());
        Ok(())
    }
}
