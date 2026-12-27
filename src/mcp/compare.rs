use super::{page_args, project_file};
use crate::project;
use crate::project::compare::page;
use anyhow::{Context, Result};
use serde_json::{Value, json};
#[cfg(test)]
use std::fs;
pub(super) fn run(args: &Value) -> Result<Value> {
    let (offset, limit) = page_args(args, 100, 500)?;
    let load = |key: &str| {
        let input = args[key]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .with_context(|| format!("Expected nonempty {key}"))?;
        project::open(&project_file(input)?)
    };
    let (total, entries) = page(&load("project")?, &load("other")?, offset, limit)?;
    let end = offset.saturating_add(entries.len() as u64);
    Ok(
        json!({"change_count": total,"offset":offset,"next_offset":(end < total).then_some(end),"changes":entries}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bytes_and_metadata_survive_relocation_and_page_separately() -> Result<()> {
        let root = tempfile::tempdir()?;
        let model = root.path().join("jbib_000_u.ydd");
        fs::write(&model, b"first")?;
        let mut p = project::Project {
            items: vec![crate::pack::Item {
                model: model.to_str().unwrap().into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let left = root.path().join("one.vcloth");
        let folder = root.path().join("other");
        fs::create_dir(&folder)?;
        let right = folder.join("two.vcloth");
        project::save(&left, &p)?;
        project::save(&right, &p)?;
        let mut args = json!({"project":left,"other":folder,"limit":1});
        assert_eq!(run(&args)?["change_count"], 0);
        p.addon = !p.addon;
        project::save(&right, &p)?;
        fs::write(&project::open(&right)?.items[0].model, b"other")?;
        let first = run(&args)?;
        assert_eq!(first["change_count"], 2);
        assert_eq!(first["changes"][0]["path"], "/addon");
        assert_eq!(first["next_offset"], 1);
        args["offset"] = json!(1);
        let second = run(&args)?;
        assert_eq!(second["changes"][0]["path"], "/items/0/model");
        assert!(second["next_offset"].is_null());
        args["limit"] = json!(501);
        assert!(run(&args).is_err());
        Ok(())
    }
}
