//! Restore editable clothing settings only from registered, static data files.
mod fps;
mod ink;
mod masks;
pub(crate) use masks::Assets as MaskAssets;
mod switches;
mod tints;
use super::{Item, SLOTS};
use anyhow::{Context, Result, ensure};
use roxmltree::Document;
use std::{collections::BTreeSet, fs, path::Path};
pub(crate) use tints::read_effects;

use std::collections::HashMap;
use std::path::PathBuf;

// Metadata changes tags and masks only. Model identity is stable throughout recovery.
struct Drawables(HashMap<(String, String, u32), Option<usize>>);
impl Drawables {
    fn new(items: &[Item]) -> Self {
        let mut entries = HashMap::with_capacity(items.len());
        for (row, item) in items.iter().enumerate() {
            let path = Path::new(&item.model);
            let Some(name) = path.file_name().and_then(|v| v.to_str()) else {
                continue;
            };
            let mut add = |prefix: &str| {
                let key = (prefix.to_ascii_lowercase(), item.slot.clone(), item.index);
                let found = entries.entry(key).or_insert(Some(row));
                if *found != Some(row) {
                    *found = None;
                }
            };
            if let Some((prefix, _)) = name.rsplit_once('^') {
                add(prefix);
            } else {
                for ancestor in path
                    .ancestors()
                    .skip(1)
                    .filter_map(|p| p.file_name()?.to_str())
                {
                    if ancestor.contains('_') {
                        add(ancestor);
                    }
                }
            }
        }
        Self(entries)
    }
    fn lookup(&self, ped: &str, collection: &str, slot: &str, index: u32) -> Result<usize> {
        let prop = if slot.starts_with("p_") { "_p" } else { "" };
        let prefix = format!("{ped}{prop}_{collection}");
        self.0
            .get(&(prefix.to_ascii_lowercase(), slot.to_owned(), index))
            .with_context(|| format!("Missing {prefix} {slot} {index}"))?
            .with_context(|| format!("Ambiguous {prefix} {slot} {index}"))
    }
}

type Dictionaries = HashMap<String, Option<PathBuf>>;
fn recover_shop_entries(
    doc: &Document<'_>,
    xml: &str,
    items: &mut [Item],
    lookup: &Drawables,
    warnings: &mut Vec<String>,
) {
    use super::shop::{number, slot, text};
    let root = doc.root_element();
    let mut skipped = 0;
    let mut first = None;
    for (section, prop, local, global) in [
        (
            "pedComponents",
            false,
            "localDrawableIndex",
            "drawableIndex",
        ),
        ("pedProps", true, "localPropIndex", "propIndex"),
    ] {
        for node in root
            .children()
            .filter(|c| c.has_tag_name(section))
            .flat_map(|n| n.children())
            .filter(|n| n.has_tag_name("Item"))
        {
            let apply = || -> Result<(usize, usize)> {
                let row = lookup.lookup(
                    text(root, "pedName")?,
                    text(root, "dlcName")?,
                    &slot(node, prop)?,
                    number(node, local)?,
                )?;
                let index = number(node, "textureIndex")? as usize;
                number(node, global)?;
                ensure!(
                    index < items[row].textures.len().max(1),
                    "Missing shop texture"
                );
                ensure!(
                    !items[row].shop_entries.contains_key(&index),
                    "Duplicate shop variation"
                );
                Document::parse(&xml[node.range()])?;
                Ok((row, index))
            };
            match apply() {
                Ok((row, index)) => {
                    items[row]
                        .shop_entries
                        .insert(index, xml[node.range()].to_owned());
                }
                Err(e) => {
                    skipped += 1;
                    first.get_or_insert(e);
                }
            }
        }
    }
    if let Some(e) = first {
        warnings.push(format!("Skipped {skipped} shop entries. {e}"));
    }
}

fn shop(
    doc: &Document<'_>,
    items: &mut [Item],
    lookup: &Drawables,
    files: &Dictionaries,
    warnings: &mut Vec<String>,
) -> Result<()> {
    let field = |name: &str| {
        doc.root_element()
            .children()
            .find(|n| n.has_tag_name(name))
            .and_then(|n| n.text())
            .unwrap_or("")
            .trim()
    };
    let has_expressions = !field("creatureMetaData").is_empty();
    let ped = field("pedName");
    let dlc = field("dlcName");
    let name = format!("{ped}_{dlc}.ymt");
    let path = files
        .get(&name.to_ascii_lowercase())
        .with_context(|| format!("Missing {name}"))?
        .as_ref()
        .with_context(|| format!("Ambiguous {name}"))?;
    // Validate the entire dictionary before editing. Individual model references
    // can be absent or ambiguous when only part of a resource is available.
    let variations = crate::verify::variations(path, dlc)?;
    let mut skipped = 0;
    let mut first = None;
    for v in variations {
        let expression = v.expression.filter(|_| has_expressions);
        if expression.is_none() && v.behavior == Default::default() {
            continue;
        }
        let restore = || -> Result<()> {
            let i = lookup.lookup(ped, dlc, SLOTS[v.slot], v.index as u32)?;
            let item = &mut items[i];
            item.behavior = v.behavior;
            if let Some(value) = expression {
                match v.slot {
                    6 => item.set_heel_height(Some(value))?,
                    12 => item.set_hair_scale(Some(value))?,
                    _ => anyhow::bail!("Unexpected expression slot {}", v.slot),
                }
            }
            Ok(())
        };
        if let Err(e) = restore() {
            skipped += 1;
            first.get_or_insert(e);
        }
    }
    if let Some(e) = first {
        warnings.push(format!(
            "Skipped YMT settings for {skipped} drawables in {name}. {e}"
        ));
    }
    Ok(())
}

pub(super) fn registration_pattern(pattern: &str) -> Result<glob::Pattern> {
    Ok(glob::Pattern::new(&pattern.replace('[', "[[]"))?)
}

pub(super) fn registration_options() -> glob::MatchOptions {
    glob::MatchOptions {
        case_sensitive: false,
        require_literal_separator: true,
        require_literal_leading_dot: false,
    }
}

pub(crate) fn match_files(
    root: &Path,
    registrations: &[(&str, &str)],
    mut visit: impl FnMut(&walkdir::DirEntry),
) -> Result<Vec<Vec<PathBuf>>> {
    let mut literal = HashMap::<String, Vec<usize>>::new();
    let mut wildcard = Vec::new();
    let mut matched = vec![Vec::new(); registrations.len()];
    for (i, (_, pattern)) in registrations.iter().enumerate() {
        if pattern.contains('*') {
            wildcard.push((i, registration_pattern(pattern)?));
        } else {
            literal
                .entry(pattern.to_ascii_lowercase())
                .or_default()
                .push(i);
        }
    }
    let options = registration_options();
    // Keep registered XML paths and dictionary names only, never a copy of the whole stream.
    for entry in walkdir::WalkDir::new(root)
        .sort_by_file_name()
        .into_iter()
        .filter_entry(|e| {
            crate::project::source_entry(e)
                && !(e.depth() > 0
                    && e.file_type().is_dir()
                    && e.path().join("stream").is_dir()
                    && (e.path().join("fxmanifest.lua").is_file()
                        || e.path().join("__resource.lua").is_file()))
        })
    {
        crate::progress::checkpoint()?;
        let entry = entry?;
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        visit(&entry);
        let relative = path
            .strip_prefix(root)?
            .to_string_lossy()
            .replace('\\', "/");
        if let Some(indices) = literal.get(&relative.to_ascii_lowercase()) {
            for &i in indices {
                matched[i].push(path.to_owned());
            }
        }
        for (i, matcher) in &wildcard {
            if matcher.matches_with(&relative, options) {
                matched[*i].push(path.to_owned());
            }
        }
    }
    Ok(matched)
}

struct Artwork<'a> {
    dir: &'a Path,
    designs: &'a mut Vec<crate::tattoo::Design>,
    tattoos_only: bool,
}

pub(crate) fn tattoo_folder(root: &Path, dir: &Path) -> Result<crate::tattoo::Recovered> {
    let mut ink = crate::tattoo::Recovered::default();
    let mut warnings = Vec::new();
    let artwork = Artwork {
        dir,
        designs: &mut ink.designs,
        tattoos_only: true,
    };
    apply_metadata(root, &mut [], &mut warnings, Some(artwork))?;
    ink.finish_resource(0, root, &mut warnings);
    if let Some(problem) = warnings.first() {
        anyhow::bail!("Tattoo import stopped. {problem}");
    }
    ensure!(
        !ink.designs.is_empty(),
        "No registered tattoo presets in this resource"
    );
    Ok(ink)
}

pub(crate) fn apply(
    root: &Path,
    items: &mut [Item],
    warnings: &mut Vec<String>,
    artwork: Option<(&Path, &mut Vec<crate::tattoo::Design>)>,
) -> Result<()> {
    let artwork = artwork.map(|(dir, designs)| Artwork {
        dir,
        designs,
        tattoos_only: false,
    });
    apply_metadata(root, items, warnings, artwork)
}

fn apply_metadata(
    root: &Path,
    items: &mut [Item],
    warnings: &mut Vec<String>,
    mut artwork: Option<Artwork<'_>>,
) -> Result<()> {
    let (_, manifest) = super::read_manifest(root)?;
    let mut registrations = BTreeSet::new();
    super::port::parse_manifest(&manifest, true, |kind, path| {
        if !items.is_empty()
            && matches!(
                kind,
                "SHOP_PED_APPAREL_META_FILE"
                    | "ALTERNATE_VARIATIONS_FILE"
                    | "PED_FIRST_PERSON_ASSET_DATA"
                    | "PED_FIRST_PERSON_ALTERNATE_DATA"
            )
            || artwork.is_some() && matches!(kind, "PED_OVERLAY_FILE" | "TATTOO_SHOP_DLC_FILE")
        {
            registrations.insert((kind, path));
        }
    })?;
    // A static resource opts in via its manifest. Loose files retain Automatic.
    for item in items.iter_mut().filter(|i| !i.alternates.is_empty()) {
        item.first_person_alt = Some(0);
    }
    if registrations.is_empty() {
        return Ok(());
    }
    let mut dictionaries = Dictionaries::new();
    let registrations: Vec<_> = registrations.into_iter().collect();
    let matched = match_files(root, &registrations, |entry| {
        let path = entry.path();
        if path.extension().is_some_and(|e| {
            e.eq_ignore_ascii_case("ymt") || artwork.is_some() && e.eq_ignore_ascii_case("ytd")
        }) {
            dictionaries
                .entry(entry.file_name().to_string_lossy().to_ascii_lowercase())
                .and_modify(|p| *p = None)
                .or_insert_with(|| Some(path.to_owned()));
        }
    })?;
    let lookup = Drawables::new(items);
    let mut seen = BTreeSet::new();
    let mut prices = ink::Prices::new();
    let mask_assets = std::cell::OnceCell::new();
    let mut design_keys = None;
    let mut groups: Vec<_> = registrations.into_iter().zip(matched).collect();
    groups.sort_by_key(|((kind, _), _)| *kind == "PED_OVERLAY_FILE");
    for ((kind, pattern), matches) in groups {
        if matches.is_empty() {
            warnings.push(format!("Missing registered clothing metadata {pattern}"));
        }
        for path in &matches {
            crate::progress::checkpoint()?;
            let relative = path.strip_prefix(root)?.display();
            if !seen.insert((kind, path.clone())) {
                continue;
            }
            let mut restore = |items: &mut [Item], warnings: &mut Vec<String>| -> Result<()> {
                ensure!(
                    path.metadata()?.len() <= 16 << 20,
                    "Clothing XML exceeds 16 MiB"
                );
                let xml = fs::read_to_string(path)?;
                let doc = Document::parse(&xml)?;
                match (kind, doc.root_element().tag_name().name()) {
                    ("TATTOO_SHOP_DLC_FILE", "TattooShopItemArray") => {
                        ink::shop(&doc, &mut prices)?
                    }
                    ("PED_OVERLAY_FILE", "PedDecorationCollection") => {
                        if let Some(target) = artwork.as_mut() {
                            let keys = design_keys.get_or_insert_with(|| {
                                target
                                    .designs
                                    .iter()
                                    .map(|d| {
                                        (
                                            d.spec.collection_name().to_ascii_lowercase(),
                                            d.spec.name.to_ascii_lowercase(),
                                        )
                                    })
                                    .collect()
                            });
                            ink::overlays(
                                &doc,
                                path,
                                &dictionaries,
                                &prices,
                                target,
                                keys,
                                warnings,
                            )?;
                        }
                    }
                    ("SHOP_PED_APPAREL_META_FILE", "ShopPedApparel") => {
                        recover_shop_entries(&doc, &xml, items, &lookup, warnings);
                        shop(&doc, items, &lookup, &dictionaries, warnings)?
                    }
                    ("ALTERNATE_VARIATIONS_FILE", "CAlternateVariations") => {
                        switches::indexed(&doc, items, &lookup, warnings)?;
                    }
                    ("PED_FIRST_PERSON_ALTERNATE_DATA", "FirstPersonAlternateData") => {
                        fps::restore(&doc, items, &lookup, warnings)?;
                    }
                    ("PED_FIRST_PERSON_ASSET_DATA", "FirstPersonAssetDataManager") => {
                        let (edits, _) = tints::prepare(&doc, items, &lookup, warnings)?;
                        masks::indexed(&doc, items, &lookup, root, &mask_assets, warnings)?;
                        for (i, edit) in edits {
                            edit.commit(&mut items[i]);
                        }
                    }
                    _ => anyhow::bail!("Unexpected XML root for {kind}"),
                }
                Ok(())
            };
            if let Err(e) = restore(items, warnings) {
                warnings.push(format!("Skipped {relative}: {e:#}"));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
pub(crate) fn fixture(root: &Path) -> Result<std::path::PathBuf> {
    let model = root.join("fixture.ydd");
    let tex = root.join("fixture.ytd");
    fs::write(&model, b"fixture model")?;
    fs::write(&tex, b"fixture texture")?;
    let item = |slot: &str| Item {
        gender: "female".into(),
        slot: slot.into(),
        model: model.display().to_string(),
        textures: vec![tex.display().to_string()],
        suffix: "u".into(),
        ..Default::default()
    };
    let mut items = vec![item("feet"), item("p_head"), item("uppr"), item("jbib")];
    items[0].set_shop_price(0, 125)?;
    items[1].set_shop_price(0, 275)?;
    items[0].behavior.audio = Some("shoe_high_heels".into());
    items[0].behavior.flags = 513;
    items[1].behavior = super::Behavior::from_ymt(0x89abcdef, None, 4096, 2);
    items[0].set_heel_height(Some(1.25))?;
    items[1].set_hair_scale(Some(0.75))?;
    items[1].set_first_person_mask(Some(super::FirstPersonMask {
        model: "prop_mask_motobike_b".into(),
        offset: [0.1, 0., -0.03],
        custom: None,
    }))?;
    items[1].set_first_person_timecycle(0, Some(("glasses_blue", 0.7)))?;
    items[3].alternates = vec![model.display().to_string(); 2];
    super::set_conditional_switch(&mut items, 2, 3, 2, true)?;
    super::export(root, "editable", true, &items)
}

#[test]
fn mixed_ui_manifest_keeps_clothing_metadata_without_porting_scripts() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = fixture(temp.path())?;
    let manifest = root.join("fxmanifest.lua");
    let original = fs::read_to_string(&manifest)?;
    let mixed = format!(
        r#"name 'Wardrobe'
        ui_page 'web/index.html'
        files {{ 'web/index.html', 'web/*.js', 'web/**/*.png' }}
        client_scripts {{ 'client.lua' }}
        exports {{ 'openWardrobe' }}
        escrow_ignore {{ 'config.lua' }}
        {original}"#
    );
    fs::write(&manifest, &mixed)?;
    let (items, warnings) = super::scan_paths(std::slice::from_ref(&root), "male")?;
    assert!(warnings.is_empty(), "{warnings:?}");
    let feet = items.iter().find(|i| i.slot == "feet").unwrap();
    assert_eq!(feet.heel_height(), Some(1.25));
    assert_eq!(feet.behavior.flags, 513);
    let hat = items.iter().find(|i| i.slot == "p_head").unwrap();
    assert_eq!(hat.hair_scale(), Some(0.75));
    assert!(super::port_resource(&root, temp.path(), "partial").is_err());
    assert!(!temp.path().join("partial").exists());
    assert_eq!(fs::read_to_string(manifest)?, mixed);
    Ok(())
}

#[test]
fn ordinary_shop_recovers_sounds_without_creature_metadata() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let model = temp.path().join("body.ydd");
    fs::write(&model, b"model")?;
    let texture = temp.path().join("body.ytd");
    fs::write(&texture, b"texture")?;
    let item = Item {
        gender: "male".into(),
        slot: "uppr".into(),
        model: model.display().to_string(),
        suffix: "u".into(),
        textures: vec![texture.display().to_string()],
        behavior: super::Behavior::from_ymt(0xdeadbeef, Some(0x12345678), 0x80000001, 0),
        ..Default::default()
    };
    let source = super::export(temp.path(), "sounds", true, std::slice::from_ref(&item))?;
    let (items, warnings) = super::scan_paths(std::slice::from_ref(&source), "male")?;
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(items[0].behavior, item.behavior);
    let rel = "stream/mp_m_freemode_01_sounds.ymt";
    let bytes = fs::read(source.join(rel))?;
    let output = temp.path().join("rebuilt");
    fs::create_dir(&output)?;
    let rebuilt = super::export(&output, "sounds", true, &items)?;
    assert_eq!(fs::read(rebuilt.join(rel))?, bytes);
    Ok(())
}

#[test]
fn partial_resource_restores_other_drawables() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = fixture(tmp.path())?;
    let (items, _) = super::scan_paths(std::slice::from_ref(&root), "female")?;
    for missing in ["p_head", "feet"] {
        let mut partial = items.clone();
        partial.retain(|i| i.slot != missing);
        for item in &mut partial {
            item.behavior = Default::default();
            item.tags.clear();
        }
        let mut warnings = Vec::new();
        apply(&root, &mut partial, &mut warnings, None)?;
        let other = if missing == "feet" { "p_head" } else { "feet" };
        let recovered = partial.iter().find(|i| i.slot == other).unwrap();
        assert_eq!(
            recovered.behavior.flags,
            if other == "feet" { 513 } else { 4096 }
        );
        assert_eq!(
            recovered.hair_scale().or(recovered.heel_height()),
            Some(if other == "feet" { 1.25 } else { 0.75 })
        );
        assert_eq!(
            warnings
                .iter()
                .filter(|w| w.contains("YMT settings") && w.contains(missing))
                .count(),
            1,
            "{warnings:?}"
        );
    }
    Ok(())
}

#[test]
fn editable_import_survives_managed_save_and_rebuild() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let root = fixture(tmp.path())?;
    let (items, warnings) = super::scan_paths(std::slice::from_ref(&root), "male")?;
    assert!(warnings.is_empty(), "{warnings:?}");
    let file = tmp.path().join("work.vcloth");
    crate::project::save(
        &file,
        &crate::project::Project {
            items,
            addon: true,
            ..Default::default()
        },
    )?;
    fs::rename(&root, tmp.path().join("original"))?;
    let project = crate::project::open(&file)?;
    let rebuilt = super::export(tmp.path(), "editable", true, &project.items)?;
    let original = tmp.path().join("original");
    assert_eq!(
        project
            .items
            .iter()
            .find(|i| i.slot == "feet")
            .unwrap()
            .shop_price(0),
        Some(125)
    );
    assert_eq!(
        project
            .items
            .iter()
            .find(|i| i.slot == "p_head")
            .unwrap()
            .shop_price(0),
        Some(275)
    );
    let (recovered, warnings) = super::scan_paths(std::slice::from_ref(&rebuilt), "male")?;
    assert!(warnings.is_empty(), "{warnings:?}");
    for (slot, price) in [("feet", 125), ("p_head", 275)] {
        assert_eq!(
            recovered
                .iter()
                .find(|i| i.slot == slot)
                .unwrap()
                .shop_price(0),
            Some(price)
        );
    }
    for relative in [
        "first_person_editable.meta",
        "pedalternativevariations_editable.meta",
        "stream/mp_f_freemode_01_editable.ymt",
        "stream/mp_creaturemetadata_f_editable.ymt",
    ] {
        assert_eq!(
            fs::read(original.join(relative))?,
            fs::read(rebuilt.join(relative))?,
            "{relative}"
        );
    }
    let prop = project.items.iter().find(|i| i.slot == "p_head").unwrap();
    assert_eq!(prop.hair_scale(), Some(0.75));
    assert_eq!(
        prop.first_person_mask.as_ref().unwrap().offset,
        [0.1, 0., -0.03]
    );
    assert_eq!(
        prop.first_person_timecycle(0)?.unwrap().name,
        "glasses_blue"
    );
    assert_eq!(super::conditional_switches(&project.items)?[0].alternate, 2);
    let manifest = rebuilt.join("fxmanifest.lua");
    let text = fs::read_to_string(&manifest)?;
    fs::write(
        &manifest,
        text.replace("first_person_editable.meta", "first_person_*.meta"),
    )?;
    let (wild, warnings) = super::scan_paths(std::slice::from_ref(&rebuilt), "male")?;
    assert!(
        wild.iter().any(|i| i.first_person_mask.is_some()),
        "{warnings:?}"
    );
    fs::write(rebuilt.join("first_person_editable.meta"), "<broken>")?;
    let (partial, warnings) = super::scan_paths(&[rebuilt], "male")?;
    assert!(
        warnings
            .iter()
            .any(|w| w.contains("first_person_editable.meta"))
    );
    assert!(partial.iter().all(|i| i.first_person_mask.is_none()));
    assert_eq!(super::conditional_switches(&partial)?.len(), 1);
    Ok(())
}

#[test]
fn indexed_lookup_distinguishes_ambiguous_and_missing_models() -> Result<()> {
    let mut items = vec![Item {
        slot: "p_head".into(),
        model: "folder/MP_F_P_PACK/mp_f_p_pack/nested/p_head_000.ydd".into(),
        ..Default::default()
    }];
    let index = Drawables::new(&items);
    assert_eq!(index.lookup("mp_f", "pack", "p_head", 0)?, 0);
    assert!(
        index
            .lookup("mp_f", "pack", "p_head", 1)
            .unwrap_err()
            .to_string()
            .contains("Missing")
    );
    items.push(Item {
        model: "other/mp_f_p_pack^p_head_000.ydd".into(),
        ..items[0].clone()
    });
    assert!(
        Drawables::new(&items)
            .lookup("mp_f", "pack", "p_head", 0)
            .unwrap_err()
            .to_string()
            .contains("Ambiguous")
    );
    Ok(())
}

#[test]
#[ignore = "100,000 resource model lookups across 1000 collections"]
fn indexed_collection_scale() -> Result<()> {
    let items = (0..100_000)
        .map(|i| Item {
            model: format!("mp_f_freemode_01_set{}^feet_{:03}_u.ydd", i / 100, i % 100),
            slot: "feet".into(),
            index: i % 100,
            ..Default::default()
        })
        .collect::<Vec<_>>();
    let start = std::time::Instant::now();
    let index = Drawables::new(&items);
    for i in 0..100_000 {
        assert_eq!(
            index.lookup(
                "mp_f_freemode_01",
                &format!("set{}", i / 100),
                "feet",
                i % 100
            )?,
            i as usize
        );
    }
    eprintln!(
        "Built and resolved 100000 drawable references in {:?}",
        start.elapsed()
    );
    Ok(())
}

#[test]
fn parent_folder_restores_each_resource_independently() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    for name in ["alpha", "beta"] {
        let source = tempfile::tempdir()?;
        fs::rename(fixture(source.path())?, tmp.path().join(name))?;
    }
    let (items, warnings) = super::scan_paths(&[tmp.path().to_owned()], "male")?;
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(items.len(), 8);
    assert_eq!(
        items
            .iter()
            .filter(|i| i.hair_scale() == Some(0.75))
            .count(),
        2
    );
    assert_eq!(
        items
            .iter()
            .filter(|i| i.heel_height() == Some(1.25))
            .count(),
        2
    );
    assert_eq!(super::conditional_switches(&items)?.len(), 2);
    assert!(items.iter().all(|i| i.collection == "editable"));
    Ok(())
}
