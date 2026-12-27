use super::*;
use std::collections::BTreeSet;
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Slots {
    project: String,
    destination: std::path::PathBuf,
    fill_missing_from: Option<usize>,
    resolve_ids_from: Option<usize>,
    keep_ids_on_remove: Option<bool>,
    fill_reserved_ids: Option<bool>,
    #[serde(default)]
    clear_drawables: BTreeSet<usize>,
    #[serde(default)]
    append_drawables: Vec<usize>,
    #[serde(default)]
    textures: Vec<Slot>,
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Slot {
    item: usize,
    texture: usize,
    #[serde(default)]
    append: bool,
}

pub(super) fn run(args: &Value) -> Result<Value> {
    let e: Slots = serde_json::from_value(args.clone())?;
    ensure!(
        e.resolve_ids_from.is_some()
            || e.fill_missing_from.is_some()
            || e.keep_ids_on_remove.is_some()
            || e.fill_reserved_ids.is_some()
            || !e.clear_drawables.is_empty()
            || !e.append_drawables.is_empty()
            || !e.textures.is_empty(),
        "Choose settings or reservations."
    );
    let source_file = project_file(&e.project)?;
    let mut p = project::open(&source_file)?;
    if let Some(value) = e.keep_ids_on_remove {
        p.keep_ids_on_remove = value;
    }
    if let Some(value) = e.fill_reserved_ids {
        p.fill_reserved_ids = value;
    }
    ensure!(
        !p.fill_reserved_ids || p.addon,
        "Automatic filling requires an add-on project."
    );
    if let Some(idx) = e.resolve_ids_from {
        ensure!(
            p.addon && args.as_object().is_some_and(|v| v.len() == 3),
            "Use resolve_ids_from alone in an add-on project"
        );
        let plan = pack::impact::resolve_ids(&p.items, idx)?;
        p.items = plan.items;
        create_directory(&e.destination, |stage| {
            project::stage_revision(stage, p, &source_file)
        })?;
        return Ok(
            json!({"project":e.destination.join("pack.vcloth"),"item":plan.selected,"changes":plan.changes,"gaps":plan.gaps,"moved":plan.moved}),
        );
    }
    let dir = tempfile::tempdir()?;
    if let Some(template) = e.fill_missing_from {
        ensure!(
            p.addon && args.as_object().is_some_and(|obj| obj.len() == 3),
            "Use fill_missing_from alone on an add-on project"
        );
        let plan = pack::impact::gap_plan(&p.items, template)?;
        let count = plan.len();
        let (items, selected) = plan.apply(&p.items, dir.path())?;
        p.items = items;
        create_directory(&e.destination, |stage| {
            project::stage_revision(stage, p, &source_file)
        })?;
        return Ok(
            json!({"project":e.destination.join("pack.vcloth"),"inserted":count,"item":selected}),
        );
    }
    let original = p.items.len();
    for &idx in &e.append_drawables {
        ensure!(idx < original, "Unknown template garment");
        let next = crate::bulk::duplicate(&p.items, idx)?.index;
        p.items.push(p.items[idx].reservation(dir.path(), next)?);
    }
    for slot in &e.textures {
        ensure!(
            slot.item < original && !e.clear_drawables.contains(&slot.item),
            "Choose a garment that is not being cleared."
        );
        p.items[slot.item].reserve_texture(slot.texture, slot.append, dir.path(), p.addon)?;
    }
    let cleared = if e.clear_drawables.is_empty() {
        0
    } else {
        crate::bulk::clear_drawables(&mut p.items, &e.clear_drawables, dir.path())?
    };
    let report = json!({"project":e.destination.join("pack.vcloth"),"cleared":cleared,"appended":p.items.len()-original,"texture_edits":e.textures.len(),"keep_ids_on_remove":p.keep_ids_on_remove,"fill_reserved_ids":p.fill_reserved_ids});
    create_directory(&e.destination, |stage| {
        project::stage_revision(stage, p, &source_file)
    })?;
    Ok(report)
}
