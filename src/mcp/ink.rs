use super::*;
use crate::tattoo::{Design, TattooSpec, TattooZone};

pub(super) fn schema() -> Value {
    let path = json!({"type":"string","minLength":1});
    let index = json!({"type":"integer","minimum":0});
    let pair = json!({"type":"array","minItems":2,"maxItems":2,"items":{"type":"number","minimum":0,"maximum":1}});
    json!({
        "project":path,"destination":path,"tattoo":index,"remove":{"type":"boolean"},
        "name":{"type":"string","pattern":"^[A-Za-z0-9_]{1,48}$"},
        "folder":{"type":"string","minLength":1,"description":"Append PNGs recursively with optional gender and zone folders. Auto YTD only."},"png":path,
        "template":{"type":"string","description":"Legacy YTD path. Empty regenerates Auto YTD from the PNG and resets the entry to zero."},"entry":index,
        "zone":{"type":"string","enum":TattooZone::ALL},
        "female":{"type":"boolean"},"position":pair,"scale":{"type":"array","minItems":2,"maxItems":2,"items":{"type":"number","exclusiveMinimum":0,"maximum":1}},"rotation":{"type":"number"},
        "cost":{"type":"integer","minimum":0,"maximum":u32::MAX},"shop":{"type":"boolean"},
        "configs_only":{"type":"boolean","description":"Include this tattoo in selected companion files without a native shop entry."},
        "companion_formats":{"type":"array","uniqueItems":true,"items":{"type":"string","enum":["xn_qb","illenium","esx","rcore","menyoo"]},"description":"Selected companion formats, filtered by project outputs. Empty excludes all companions."},
        "inherit_formats":{"type":"boolean","description":"Reset companion formats to inherit project outputs."},
        "collection":{"type":"string","pattern":"^[A-Za-z0-9_-]{1,128}$"},
        "badge":{"type":"boolean","description":"Export a badge without a tattoo shop entry"},
        "uses_tint_color":{"type":"boolean"},
        "facing":{"type":["string","null"],"pattern":"^TATTOO_[A-Za-z0-9_]+$","description":"Null restores the zone default."},
        "update_group":{"type":["string","null"],"pattern":"^[A-Za-z0-9_]*$","description":"Null restores the zone default."},
        "apply_matching_facing":{"type":"boolean","description":"Copy the selected tattoo explicit facing to unresolved tattoos with the same Durty facing code"},
        "apply_matching_update_group":{"type":"boolean","description":"Copy the selected tattoo explicit update group to unresolved tattoos with the same Durty update code"},
        "shop_id":{"type":"integer","minimum":0,"maximum":u32::MAX},
        "labels":{"type":"object","additionalProperties":{"type":"string"}}
    })
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Edit {
    project: Option<String>,
    destination: std::path::PathBuf,
    tattoo: Option<usize>,
    #[serde(default)]
    remove: bool,
    folder: Option<String>,
    png: Option<String>,
    template: Option<String>,
    entry: Option<usize>,
    collection: Option<String>,
    companion_formats: Option<crate::tattoo::Outputs>,
    inherit_formats: Option<bool>,
    shop_id: Option<u32>,
    #[serde(default)]
    apply_matching_facing: bool,
    #[serde(default)]
    apply_matching_update_group: bool,
    facing: Option<String>,
    update_group: Option<String>,
    name: Option<String>,
    zone: Option<TattooZone>,
    female: Option<bool>,
    position: Option<[f32; 2]>,
    scale: Option<[f32; 2]>,
    rotation: Option<f32>,
    cost: Option<u32>,
    shop: Option<bool>,
    configs_only: Option<bool>,
    uses_tint_color: Option<bool>,
    badge: Option<bool>,
    labels: Option<crate::catalog::Labels>,
}
pub(super) fn run(args: &Value) -> Result<Value> {
    let e: Edit = serde_json::from_value(args.clone())?;
    ensure!(
        e.configs_only != Some(true) || (e.shop != Some(true) && e.badge != Some(true)),
        "Configs only requires a tattoo without a native shop entry"
    );
    ensure!(
        e.inherit_formats != Some(true) || e.companion_formats.is_none(),
        "Choose companion_formats or inherit_formats, not both"
    );
    let source_file = e
        .project
        .as_ref()
        .map(|path| project_file(path))
        .transpose()?;
    let mut p = if let Some(path) = &source_file {
        project::open(path)?
    } else {
        project::Project {
            addon: true,
            ..Default::default()
        }
    };
    ensure!(p.addon, "Tattoos require an add-on project");
    let idx = e.tattoo.unwrap_or(p.tattoos.len());
    ensure!(
        e.tattoo.is_none() || idx < p.tattoos.len(),
        "Tattoo index out of range"
    );
    ensure!(
        !(e.apply_matching_facing || e.apply_matching_update_group)
            || (e.tattoo.is_some() && !e.remove && e.folder.is_none()),
        "Matching placement requires selecting an existing tattoo"
    );
    let mut applied_facing = 0;
    let mut applied_update_group = 0;
    let mut generated = None;
    if let Some(folder) = e.folder {
        ensure!(
            !e.remove
                && e.tattoo.is_none()
                && e.png.is_none()
                && e.template.is_none()
                && e.entry.is_none()
                && e.name.is_none()
                && e.shop_id.is_none()
                && args.get("facing").is_none()
                && args.get("update_group").is_none()
                && e.labels.is_none(),
            "Folder import creates new designs from PNG names. Omit individual artwork settings."
        );
        if ["fxmanifest.lua", "__resource.lua"]
            .iter()
            .any(|name| Path::new(&folder).join(name).is_file())
        {
            ensure!(
                e.collection.is_none()
                    && e.companion_formats.is_none()
                    && e.inherit_formats.is_none()
                    && e.zone.is_none()
                    && e.female.is_none()
                    && e.position.is_none()
                    && e.scale.is_none()
                    && e.rotation.is_none()
                    && e.cost.is_none()
                    && e.shop.is_none()
                    && e.configs_only.is_none()
                    && e.badge.is_none()
                    && e.uses_tint_color.is_none(),
                "Resource imports preserve registered tattoo settings. Omit PNG defaults."
            );
        }
        let mut defaults = TattooSpec::default();
        defaults.collection = e.collection;
        defaults.companion_formats = e.companion_formats;
        defaults.badge = e.badge.unwrap_or(false);
        defaults.configs_only = e.configs_only.unwrap_or(false);
        defaults.shop = !defaults.badge && !defaults.configs_only;
        macro_rules! apply {($($field:ident),*)=>{$(if let Some(v)=e.$field{defaults.$field=v;})*}}
        apply!(
            zone,
            female,
            position,
            scale,
            rotation,
            cost,
            shop,
            uses_tint_color
        );
        let (designs, temp) =
            crate::tattoo::import_folder(Path::new(&folder), &defaults, &p.tattoos)?;
        let added = designs.append_to(&mut p);
        let count = p.tattoos.len();
        create_directory(&e.destination, |stage| {
            if let Some(source_file) = &source_file {
                project::stage_revision(stage, p, source_file)
            } else {
                project::stage_new(stage, p)
            }
        })?;
        drop(temp);
        return Ok(
            json!({"project":e.destination.join("pack.vcloth"),"added":added,"tattoo_count":count}),
        );
    }
    if e.remove {
        ensure!(
            e.tattoo.is_some() && args.as_object().unwrap().len() == 4,
            "Removal needs only project, destination, tattoo and remove"
        );
        p.tattoos.remove(idx);
    } else {
        let mut d = p.tattoos.get(idx).cloned().unwrap_or_else(|| Design {
            png: String::new(),
            template: String::new(),
            entry: 0,
            spec: TattooSpec::default(),
        });
        if let Some(v) = e.png {
            d.png = v;
        }
        if let Some(v) = e.template {
            if v.is_empty() {
                d.entry = 0;
            }
            d.template = v;
        }
        if let Some(v) = e.entry {
            d.entry = v;
        }
        macro_rules! update{($($field:ident),*)=>{$(if let Some(v)=e.$field{d.spec.$field=v;})*}}
        if e.inherit_formats == Some(true) {
            d.spec.companion_formats = None;
        } else if let Some(formats) = e.companion_formats {
            d.spec.companion_formats = Some(formats);
        }
        if let Some(collection) = e.collection {
            d.spec.collection = Some(collection);
        }
        if let Some(id) = e.shop_id {
            d.spec.shop_id = Some(id);
        }
        if let Some(zone) = e.zone {
            d.spec.set_zone(zone);
        }
        if let Some(facing) = e.facing {
            ensure!(
                facing.starts_with("TATTOO_") && facing.len() > 7,
                "Expected a TATTOO_ facing"
            );
            d.spec.facing = Some(facing);
        } else if args.get("facing").is_some() {
            d.spec.facing = None;
        }
        if args.get("update_group").is_some() {
            d.spec.update_group = e.update_group;
        }
        if e.shop.is_some() || e.badge == Some(true) {
            d.spec.configs_only = false;
        }
        if let Some(only) = e.configs_only {
            d.spec.configs_only = only;
            if only {
                d.spec.shop = false;
            }
        }
        if let Some(badge) = e.badge {
            d.spec.badge = badge;
            if badge {
                d.spec.shop = false;
            }
        }
        update!(
            name,
            female,
            position,
            scale,
            rotation,
            cost,
            shop,
            uses_tint_color,
            labels
        );
        ensure!(
            !d.png.is_empty() && !d.spec.name.is_empty(),
            "Provide a name and PNG artwork"
        );
        generated = d.prepare_template()?;
        crate::tattoo::validate(&d)?;
        if e.apply_matching_facing {
            ensure!(
                d.spec.facing.is_some(),
                "Selected tattoo requires an explicit facing"
            );
            applied_facing = crate::tattoo::apply_matching(&mut p.tattoos, &d.spec, true);
        }
        if e.apply_matching_update_group {
            ensure!(
                d.spec.update_group.is_some(),
                "Selected tattoo requires an explicit update group"
            );
            applied_update_group = crate::tattoo::apply_matching(&mut p.tattoos, &d.spec, false);
        }
        if idx == p.tattoos.len() {
            p.tattoos.push(d)
        } else {
            p.tattoos[idx] = d;
        }
    }
    crate::tattoo::validate_identities(&p.tattoos)?;
    let count = p.tattoos.len();
    create_directory(&e.destination, |stage| {
        if let Some(source_file) = &source_file {
            project::stage_revision(stage, p, source_file)
        } else {
            project::stage_new(stage, p)
        }
    })?;
    drop(generated);
    Ok(
        json!({"project":e.destination.join("pack.vcloth"),"tattoo":idx,"removed":e.remove,"tattoo_count":count,"applied_facing":applied_facing,"applied_update_group":applied_update_group}),
    )
}
