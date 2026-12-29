use super::{PortPlan, parse_static};
use anyhow::{Context, Result, ensure};
use std::{collections::BTreeSet, fs, path::Path};

// Only change registered shop filenames. Keep quoted descriptions, comments,
// whitespace and other registrations byte-for-byte.
pub(super) fn apply(plan: &mut PortPlan) -> Result<()> {
    let mut registered = Vec::new();
    let mut references = Vec::new();
    parse_static(
        &plan.manifest,
        false,
        |kind, path| registered.push((kind, path)),
        |kind, text| {
            if matches!(kind, "file" | "files") {
                references.push(text);
            }
        },
    )?;
    let mut targets = BTreeSet::new();
    for &(kind, path) in &registered {
        references.push(path);
        if !kind.eq_ignore_ascii_case("SHOP_PED_APPAREL_META_FILE") {
            continue;
        }
        ensure!(
            !path.contains('*'),
            "Port for grzy needs explicit shop metadata paths"
        );
        let relative = Path::new(path);
        let leaf = relative
            .file_name()
            .and_then(|n| n.to_str())
            .context("Missing shop filename")?;
        let Some(stem) = leaf.strip_suffix("_shop.meta") else {
            continue;
        };
        if plan.renames.contains_key(relative) {
            continue;
        }
        let xml = fs::read_to_string(plan.source.join(relative))?;
        let doc = roxmltree::Document::parse(&xml).with_context(|| format!("Reading {path}"))?;
        let root = doc.root_element();
        let mut names = root
            .children()
            .filter(|node| node.has_tag_name("fullDlcName"));
        let full = names.next().and_then(|node| node.text()).map(str::trim);
        if full == relative.file_stem().and_then(|s| s.to_str()) {
            continue;
        }
        ensure!(
            root.has_tag_name("ShopPedApparel")
                && names.next().is_none()
                && full == Some(stem)
                && !stem.is_empty(),
            "Cannot confirm the collection name in {path}"
        );
        let dest = relative.with_file_name(format!("{stem}.meta"));
        ensure!(
            !plan.source.join(&dest).try_exists()?
                && targets.insert(dest.to_string_lossy().to_lowercase()),
            "Shop filename collision at {}",
            dest.display()
        );
        plan.renames.insert(relative.to_owned(), dest);
    }
    if plan.renames.is_empty() {
        return Ok(());
    }
    let mut edits = Vec::new();
    for path in references {
        if path.contains('*') {
            let pattern = super::super::recover::registration_pattern(path)?;
            let options = super::super::recover::registration_options();
            for (old, new) in &plan.renames {
                ensure!(
                    pattern.matches_path_with(old, options)
                        == pattern.matches_path_with(new, options),
                    "Shop rename would change wildcard coverage for {path}. Use explicit paths."
                );
            }
        } else if let Some(dest) = plan.renames.get(Path::new(path)) {
            // Parser returns borrowed slices of the original manifest.
            let start = path.as_ptr() as usize - plan.manifest.as_ptr() as usize;
            edits.push((
                start..start + path.len(),
                dest.to_string_lossy().replace('\\', "/"),
            ));
        }
    }
    edits.sort_unstable_by_key(|(range, _)| range.start);
    // Each token occupies a distinct range. Copy each intervening span once
    // instead of shifting the remaining manifest for every shortened path.
    let mut rewritten = String::with_capacity(plan.manifest.len());
    let mut cursor = 0;
    for (range, value) in edits {
        rewritten.push_str(&plan.manifest[cursor..range.start]);
        rewritten.push_str(&value);
        cursor = range.end;
    }
    rewritten.push_str(&plan.manifest[cursor..]);
    plan.manifest = rewritten;
    Ok(())
}

#[test]
fn rewrites_only_asset_references() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let source = dir.path();
    fs::create_dir(source.join("stream"))?;
    fs::write(source.join("stream/model.ydd"), "model")?;
    fs::write(
        source.join("pack_shop.meta"),
        "<ShopPedApparel><fullDlcName>pack</fullDlcName></ShopPedApparel>",
    )?;
    fs::write(
        source.join("fxmanifest.lua"),
        "description 'pack_shop.meta'\n-- pack_shop.meta\nfiles { 'pack_shop.meta' }\ndata_file('SHOP_PED_APPAREL_META_FILE',[[pack_shop.meta]])",
    )?;
    let plans = super::port_plan(source, "dest", true)?;
    assert_eq!(
        plans[0].manifest,
        "description 'pack_shop.meta'\n-- pack_shop.meta\nfiles { 'pack.meta' }\ndata_file('SHOP_PED_APPAREL_META_FILE',[[pack.meta]])"
    );
    fs::write(
        source.join("pack_shop.meta"),
        "<ShopPedApparel><fullDlcName>other</fullDlcName></ShopPedApparel>",
    )?;
    assert!(super::port_plan(source, "dest", true).is_err());
    Ok(())
}
