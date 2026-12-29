use super::*;
use crate::outfit::{self as preset, library};
use std::{collections::BTreeSet, path::PathBuf};

pub(super) fn tools() -> Vec<Value> {
    let path = json!({"type":"string","minLength":1});
    let name = json!({"type":"string","minLength":1,"maxLength":160});
    let index = json!({"type":"integer","minimum":0});
    vec![tool(
        "edit_outfits",
        "Edit named looks in order in one new managed revision. Import or update from outfit (.voutfit), rename with new_name. Repair gaps by index and label from list_outfits(include_gaps=true), highest index first. Replace with item and optional texture.",
        false,
        json!({"project":path,"destination":path,"actions":{"type":"array","minItems":1,"maxItems":64,
            "items":{"type":"object","additionalProperties":false,"required":["op","name"],"properties":{
                "name":name,"op":{"type":"string","enum":["import","update","rename","delete","remove_gap","replace_gap"]},
                "new_name":name,"outfit":path,
                "gap":{"type":"integer","minimum":0,"description":"Zero-based position in the current missing array."},
                "label":{"type":"string","description":"Exact missing label for remove_gap or replace_gap."},
                "item":index,"texture":index
            }}
        }}),
        &["project", "destination", "actions"],
    )]
}

#[derive(serde::Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Action {
    Import {
        name: String,
        outfit: PathBuf,
    },
    Update {
        name: String,
        outfit: PathBuf,
    },
    Rename {
        name: String,
        new_name: String,
    },
    Delete {
        name: String,
    },
    RemoveGap {
        name: String,
        gap: usize,
        label: String,
    },
    ReplaceGap {
        name: String,
        gap: usize,
        label: String,
        item: usize,
        texture: Option<usize>,
    },
}

impl Action {
    fn apply(
        &self,
        file: &Path,
        items: &[pack::Item],
        changed: &mut BTreeSet<String>,
    ) -> Result<()> {
        use Action::*;
        let name = match self {
            Rename { name, new_name } => {
                let expected = preset::digest(&library::path(file, name)?)?;
                library::rename::rename(file, name, new_name, &expected)?;
                changed.remove(name);
                new_name
            }
            Delete { name } => {
                library::delete(file, name, || true)?;
                changed.remove(name);
                return Ok(());
            }
            Import { name, outfit } | Update { name, outfit } => {
                crate::grzy::local(outfit)?;
                ensure!(
                    outfit
                        .extension()
                        .is_some_and(|e| e.eq_ignore_ascii_case("voutfit"))
                        && project::store::unlinked(outfit)?.is_some_and(|m| m.is_file()),
                    "Choose a local .voutfit file"
                );
                let loaded = preset::load(outfit, items)?;
                if matches!(self, Import { .. }) {
                    library::save(file, name, items, &loaded.scene)?;
                } else {
                    library::update_existing(file, name, items, &loaded.scene, || true)?;
                }
                name
            }
            RemoveGap { name, gap, label }
            | ReplaceGap {
                name, gap, label, ..
            } => {
                let missing = library::gaps(file, name, items)?;
                let slot = missing
                    .get(*gap)
                    .filter(|slot| slot.label == *label)
                    .context("Missing slot changed. Refresh list_outfits with include_gaps.")?;
                if let ReplaceGap { item, texture, .. } = self {
                    let garment = items.get(*item).context("Replacement item out of range")?;
                    let texture = texture.unwrap_or_else(|| garment.default_variation());
                    ensure!(
                        texture < garment.textures.len().max(1),
                        "Texture out of range"
                    );
                    library::replace(file, name, items, slot, *item, texture)?;
                } else {
                    library::remove_gap(file, name, items, slot)?;
                }
                name
            }
        };
        changed.insert(name.clone());
        Ok(())
    }
}

pub(super) fn call(_: &str, args: &Value) -> Result<Value> {
    let source = project_file(args["project"].as_str().context("Expected project")?)?;
    let dest = Path::new(
        args["destination"]
            .as_str()
            .context("Expected destination")?,
    );
    let actions: Vec<Action> = args["actions"]
        .as_array()
        .filter(|rows| (1..=64).contains(&rows.len()))
        .context("Choose 1 to 64 outfit actions")?
        .iter()
        .enumerate()
        .map(|(i, row)| {
            serde::Deserialize::deserialize(row).with_context(|| format!("actions[{i}]"))
        })
        .collect::<Result<_>>()?;
    let output = dest.join("pack.vcloth");
    let mut outfits = Vec::new();
    create_directory(dest, |stage| {
        project::stage_revision(stage, project::open(&source)?, &source)?;
        let file = stage.join("pack.vcloth");
        let mut changed = BTreeSet::new();
        let mut saved = None;
        for (i, action) in actions.iter().enumerate() {
            crate::progress::checkpoint()?;
            crate::progress::report(format_args!("Editing outfit {}/{}", i + 1, actions.len()));
            if saved.is_none() && !matches!(action, Action::Delete { .. } | Action::Rename { .. }) {
                saved = Some(project::open(&file)?);
            }
            let items = saved.as_ref().map_or(&[][..], |p| &p.items[..]);
            action
                .apply(&file, items, &mut changed)
                .with_context(|| format!("actions[{i}]"))?;
        }
        for name in changed {
            if library::path(&file, &name)?.try_exists()? {
                outfits.push(json!({"name":name,"path":library::path(&output, &name)?}));
            }
        }
        Ok(())
    })?;
    text_content(&json!({"project":output,"applied":actions.len(),"outfits":outfits}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn run(name: &str, args: Value) -> Result<Value> {
        let content = super::super::call(&json!({"name":name,"arguments":args}))?;
        Ok(serde_json::from_str(content["text"].as_str().unwrap())?)
    }

    #[test]
    fn manage_and_repair_looks_in_a_single_copy() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let file = tmp.path().join("source.vcloth");
        let dest = tmp.path().join("result");
        let mut project = project::Project::default();
        for (i, slot) in ["jbib", "lowr", "jbib"].into_iter().enumerate() {
            let model = tmp.path().join(format!("model{i}.obj"));
            fs::write(
                &model,
                format!("v 0 0 0\nv 1 0 0\nv 0 0 {}\nf 1 2 3\n", i + 1),
            )?;
            project.items.push(pack::Item {
                model: model.display().to_string(),
                gender: "female".into(),
                slot: slot.into(),
                index: i as u32,
                ..Default::default()
            });
        }
        let scene = preset::Scene {
            camera: [0., 0., 1.],
            selected: [0, 1].into(),
            ..Default::default()
        };
        library::directory(&file)?;
        for name in ["A", "B", "C"] {
            preset::save_new(&library::path(&file, name)?, &project.items, &scene)?;
        }
        project.items[0].reserved_drawable = true;
        project::save(&file, &project)?;
        let listed = run("list_outfits", json!({"project":file,"include_gaps":true}))?;
        let label = listed["outfits"][0]["missing"][0].as_str().unwrap();
        let first = tmp.path().join("first.voutfit");
        let next = tmp.path().join("next.voutfit");
        for (index, path) in [(1, &first), (2, &next)] {
            preset::save_new(
                path,
                &project.items,
                &preset::Scene {
                    index,
                    camera: [0., 0., 1.],
                    ..Default::default()
                },
            )?;
        }
        let edit = |actions: Value| {
            run(
                "edit_outfits",
                json!({"project":file,"destination":dest,"actions":actions}),
            )
        };
        for action in [
            json!({"op":"remove_gap","name":"A","gap":0,"label":"stale"}),
            json!({"op":"replace_gap","name":"A","gap":0,"label":label,"item":1}),
            json!({"op":"replace_gap","name":"A","gap":0,"label":label,"item":2,"texture":1}),
            json!({"op":"import","name":"A","outfit":first}),
            json!({"op":"update","name":"Missing","outfit":first}),
            json!({"op":"rename","name":"A","new_name":"B"}),
            json!({"op":"rename","name":"A","new_name":"../escape"}),
            json!({"op":"delete","name":"B","item":0}),
        ] {
            assert!(edit(json!([{"op":"delete","name":"C"},action])).is_err());
            assert!(!dest.exists());
        }
        let actions = json!([
            {"op":"replace_gap","name":"A","gap":0,"label":label,"item":2},
            {"op":"remove_gap","name":"B","gap":0,"label":label},
            {"op":"delete","name":"C"},
            {"op":"import","name":"New","outfit":first},
            {"op":"update","name":"New","outfit":next},
            {"op":"rename","name":"New","new_name":"Final"}
        ]);
        let result = edit(actions.clone())?;
        assert_eq!(result["applied"], 6);
        assert_eq!(result["outfits"].as_array().unwrap().len(), 3);
        let updated = dest.join("pack.vcloth");
        let saved = project::open(&updated)?;
        assert_eq!(library::names(&updated)?, ["A", "B", "Final"]);
        for (name, index, count) in [("A", 2, 2), ("B", 1, 1), ("Final", 2, 1)] {
            assert_eq!(
                library::summary(&updated, name, &saved.items)?,
                (count, vec![])
            );
            assert_eq!(
                preset::load(&library::path(&updated, name)?, &saved.items)?
                    .scene
                    .index,
                index
            );
        }
        assert!(edit(actions).is_err());
        assert_eq!(
            run("list_outfits", json!({"project":file,"include_gaps":true}))?,
            listed
        );
        Ok(())
    }
}
