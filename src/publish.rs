pub(crate) mod split;

use crate::{pack, project::Project};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
};
use uuid::Uuid;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Profile {
    pub target: PathBuf,
    pub addon: bool,
    pub inspector: bool,
    pub enhanced: Option<PathBuf>,
    pub(crate) digest: String,
    previous: Vec<(String, String)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    newer: Vec<(String, String)>,
}

#[derive(Clone, Copy)]
enum HistoryStep {
    Update,
    Back,
    Forward,
}

fn profiles_file(project: &Path) -> Result<PathBuf> {
    let project = fs::canonicalize(project)?;
    let key = Sha256::digest(project.as_os_str().as_encoded_bytes());
    Ok(crate::session_file()
        .context("Missing local app data")?
        .with_file_name(format!("{key:x}.profiles.json")))
}
pub fn recent(project: &Path) -> Result<Vec<Profile>> {
    let file = profiles_file(project)?;
    if !file.try_exists()? {
        return Ok(vec![]);
    }
    let reader = std::io::BufReader::new(fs::File::open(file)?);
    Ok(serde_json::from_reader(reader)?)
}
pub fn remember(project: &Path, profile: Profile) -> Result<()> {
    let file = profiles_file(project)?;
    let dir = file.parent().context("Profile directory")?;
    fs::create_dir_all(dir)?;
    // Desktop and MCP can finish builds for different targets of the same project together.
    let lock = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(file.with_extension("lock"))?;
    lock.lock().context("Locking build profiles")?;
    let mut list = recent(project)?;
    list.retain(|p| p.target != profile.target);
    list.insert(0, profile);
    list.truncate(5);
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    serde_json::to_writer_pretty(&mut tmp, &list)?;
    tmp.as_file().sync_all()?;
    tmp.persist(file)?;
    Ok(())
}
fn fingerprint(root: &Path) -> Result<String> {
    Ok(fingerprints(root, None)?.0)
}

// Keep the existing on-disk digest format. Walk both generations in relative path
// order so a hard-linked file can feed both hashes from a single open read stream.
fn fingerprints(root: &Path, next: Option<&Path>) -> Result<(String, String)> {
    use std::io::Read;
    fn entries(
        root: &Path,
    ) -> Result<impl Iterator<Item = Result<(PathBuf, Option<fs::File>)>> + '_> {
        ensure!(
            root.is_dir() && !root.is_symlink(),
            "Expected a regular resource folder"
        );
        Ok(walkdir::WalkDir::new(root)
            .sort_by_file_name()
            .into_iter()
            .map(move |entry| {
                crate::progress::checkpoint()?;
                let entry = entry?;
                crate::project::store::unlinked(entry.path())?.context("Missing output entry")?;
                let path = entry.path().strip_prefix(root)?.to_owned();
                let file = entry
                    .file_type()
                    .is_file()
                    .then(|| fs::File::open(entry.path()))
                    .transpose()?;
                Ok((path, file))
            }))
    }
    fn header(hash: &mut Sha256, path: &Path, file: Option<&fs::File>) -> Result<()> {
        let rel = path.as_os_str().as_encoded_bytes();
        hash.update(rel.len().to_le_bytes());
        hash.update(rel);
        if let Some(file) = file {
            hash.update(file.metadata()?.len().to_le_bytes());
        }
        Ok(())
    }
    // Preserve the historical digest byte-for-byte. Prefetch small files in
    // parallel, but feed SHA-256 strictly in traversal order. Large files stream.
    if next.is_none() {
        use rayon::prelude::*;
        let _t = crate::profile::span("fingerprint");
        ensure!(
            root.is_dir() && !root.is_symlink(),
            "Expected a regular resource folder"
        );
        let mut walk = walkdir::WalkDir::new(root).sort_by_file_name().into_iter();
        let mut hash = Sha256::new();
        let mut pool = None;
        loop {
            let batch = walk
                .by_ref()
                .take(64)
                .collect::<std::result::Result<Vec<_>, _>>()?;
            if batch.is_empty() {
                break;
            }
            let read = |entry: &walkdir::DirEntry| -> Result<_> {
                crate::progress::checkpoint()?;
                crate::project::store::unlinked(entry.path())?.context("Missing output entry")?;
                if !entry.file_type().is_file() {
                    return Ok((None, Vec::new()));
                }
                let mut file = fs::File::open(entry.path())?;
                let size = file.metadata()?.len();
                let mut bytes = Vec::new();
                if size <= 512 * 1024 {
                    bytes.resize(size as usize, 0);
                    file.read_exact(&mut bytes)?;
                    ensure!(
                        file.read(&mut [0])? == 0,
                        "Output changed during fingerprint"
                    );
                }
                Ok((Some(file), bytes))
            };
            let rows = if batch.len() < 16 {
                batch.iter().map(read).collect::<Result<Vec<_>>>()?
            } else {
                if pool.is_none() {
                    pool = Some(crate::progress::pool(12)?);
                }
                pool.as_ref()
                    .unwrap()
                    .install(|| batch.par_iter().map(read).collect::<Result<Vec<_>>>())?
            };
            for (entry, (file, bytes)) in batch.iter().zip(rows) {
                header(&mut hash, entry.path().strip_prefix(root)?, file.as_ref())?;
                if let Some(file) = file {
                    if bytes.is_empty() {
                        crate::progress::copy(file, &mut hash)?;
                    } else {
                        hash.update(&bytes);
                    }
                }
            }
        }
        return Ok((
            format!("{:x}", hash.finalize()),
            format!("{:x}", Sha256::digest([])),
        ));
    }
    let mut left = entries(root)?;
    let mut right = next.map(entries).transpose()?.into_iter().flatten();
    let mut a = left.next().transpose()?;
    let mut b = right.next().transpose()?;
    let (mut old, mut new) = (Sha256::new(), Sha256::new());
    let mut buf = [0u8; 65536];
    while a.is_some() || b.is_some() {
        let order = match (&a, &b) {
            (Some((x, _)), Some((y, _))) => x.cmp(y),
            (Some(_), None) => std::cmp::Ordering::Less,
            _ => std::cmp::Ordering::Greater,
        };
        let take = |entry: &mut Option<(PathBuf, Option<fs::File>)>,
                    hash: &mut Sha256|
         -> Result<Option<fs::File>> {
            let (path, file) = entry.take().context("Missing fingerprint entry")?;
            header(hash, &path, file.as_ref())?;
            Ok(file)
        };
        let x = if !order.is_gt() {
            take(&mut a, &mut old)?
        } else {
            None
        };
        let y = if !order.is_lt() {
            take(&mut b, &mut new)?
        } else {
            None
        };
        match (x, y) {
            (Some(x), Some(y)) => {
                let mut x = same_file::Handle::from_file(x)?;
                let mut y = same_file::Handle::from_file(y)?;
                if x == y {
                    loop {
                        crate::progress::checkpoint()?;
                        let n = x.as_file_mut().read(&mut buf)?;
                        if n == 0 {
                            break;
                        }
                        old.update(&buf[..n]);
                        new.update(&buf[..n]);
                    }
                } else {
                    crate::progress::copy(x.as_file_mut(), &mut old)?;
                    crate::progress::copy(y.as_file_mut(), &mut new)?;
                }
            }
            (Some(mut x), None) => {
                crate::progress::copy(&mut x, &mut old)?;
            }
            (None, Some(mut y)) => {
                crate::progress::copy(&mut y, &mut new)?;
            }
            _ => {}
        }
        if !order.is_gt() {
            a = left.next().transpose()?;
        }
        if !order.is_lt() {
            b = right.next().transpose()?;
        }
    }
    Ok((
        format!("{:x}", old.finalize()),
        format!("{:x}", new.finalize()),
    ))
}
/// Write inside staging so previews, ZIPs and incremental updates agree.
pub(crate) fn install_guide(folder: &Path, name: &str, addon: bool, paired: bool) -> Result<()> {
    pack::validate_name(name)?;
    let base = if paired {
        folder.join("Legacy").join(name)
    } else {
        folder.to_owned()
    };
    let mut guide = format!("# Install `{name}` on FiveM\n\n");
    if paired {
        guide.push_str(&format!("Choose **one** edition. Copy `Legacy/{name}` or `Enhanced/{name}` to your server's `resources` directory. Do not start both copies or install the enclosing folder.\n\n"));
    } else {
        guide.push_str(&format!("Copy this resource folder to your server's `resources` directory. If you received a ZIP, extract its contents into a folder named `{name}`.\n\n"));
    }
    guide.push_str(&format!("Check that `resources/{name}/fxmanifest.lua` exists. Add this line to `server.cfg` before resources that depend on this pack.\n\n```cfg\nensure {name}\n```\n\n"));
    guide.push_str("Restart the server or run `refresh` followed by the same `ensure` command in the server console. Check the console for missing files.\n");
    if !addon {
        guide.push_str("\nThis pack replaces existing clothing. Disable other resources that replace the same drawable or texture IDs.\n");
    }
    if base.join("inspect.lua").is_file() {
        guide.push_str(&format!("\nWith a matching freemode character, open F8 and run `vcloth_{name}` to check drawable and texture counts.\n"));
    }
    let mut shops = String::new();
    for (file, instruction) in [
        (
            "AllTattoos.json",
            "For xnTattoos or qb-tattooshop, merge `AllTattoos.json` into the shop list.",
        ),
        (
            "illenium-tattoos.lua.txt",
            "For illenium-appearance, use `illenium-tattoos.lua.txt` and follow the first line.",
        ),
        (
            "esx-tattooshop.lua.txt",
            "For ESX, use `esx-tattooshop.lua.txt` and follow the first line.",
        ),
        (
            "PedDecalOverlays.xml",
            "For Menyoo, use `PedDecalOverlays.xml`.",
        ),
    ] {
        if base.join(file).is_file() {
            shops.push_str(&format!("- {instruction}\n"));
        }
    }
    if base.join("rcoreAddonTattoos_vcloth.json").is_file()
        && base.join("rcore-tattooNames.lua.txt").is_file()
    {
        shops.push_str("- For rcore, copy `rcoreAddonTattoos_vcloth.json` into `rcore_tattoos/assets/tattooLists/` under a unique filename. Register that filename in `Config.TattooLists` and merge `rcore-tattooNames.lua.txt` into `locales/tattooNames.lua`. Entries allow all players by default.\n");
    }
    if !shops.is_empty() {
        guide.push_str("\n## Tattoo shops\n\nUse only the files for your shop. Back up existing lists and merge the entries. Leave the snippets out of fxmanifest.lua.\n\n");
        guide.push_str(&shops);
    }
    fs::write(folder.join("INSTALL.md"), guide)?;
    Ok(())
}

pub(crate) fn empty_overlay_resource(parent: &Path, name: &str) -> Result<PathBuf> {
    let resource = parent.join(name);
    fs::create_dir_all(resource.join("stream"))?;
    fs::write(
        resource.join("fxmanifest.lua"),
        "fx_version 'cerulean'\ngame 'gta5'\n",
    )?;
    Ok(resource)
}

pub(crate) fn copy_makeup(
    resource: &Path,
    files: &std::collections::BTreeMap<String, String>,
) -> Result<()> {
    if files.is_empty() {
        return Ok(());
    }
    let stream = resource.join("stream");
    fs::create_dir_all(&stream)?;
    // Index the requested overlays, not every garment in the stream tree.
    let requested = files
        .keys()
        .map(String::as_str)
        .collect::<std::collections::HashSet<_>>();
    let mut leaf = String::new();
    for entry in walkdir::WalkDir::new(&stream) {
        crate::progress::checkpoint()?;
        let entry = entry?;
        leaf.clear();
        leaf.push_str(&entry.file_name().to_string_lossy());
        leaf.make_ascii_lowercase();
        ensure!(
            !requested.contains(leaf.as_str()),
            "Duplicate output {leaf}"
        );
    }
    for (filename, source) in files {
        crate::progress::checkpoint()?;
        crate::extras::validate_makeup_name(filename)?;
        fs::copy(source, stream.join(filename))?;
    }
    Ok(())
}

#[cfg(test)]
pub fn export_project(parent: &Path, name: &str, p: &Project, inspector: bool) -> Result<PathBuf> {
    export_editions(parent, name, p, inspector, None)
}
pub(crate) fn build_tattoos(p: &Project, tattoos: &Path, inspector: bool) -> Result<()> {
    crate::tattoo::build_selected(&p.tattoos, tattoos, &p.tattoo_outputs)?;
    if p.tattoos_dump {
        crate::tattoo::write_dump(&p.tattoos, tattoos)?;
    }
    if inspector {
        let mut rows = Vec::new();
        for (design, asset) in p
            .tattoos
            .iter()
            .zip(crate::tattoo::asset_names(&p.tattoos)?)
        {
            let spec = &design.spec;
            rows.push(serde_json::json!({
                "collection":spec.checked_collection()?,"preset":spec.name.trim().to_ascii_lowercase(),
                "zone":spec.zone.game_name(),"gender":if spec.female {"female"} else {"male"},
                "label":crate::catalog::tattoo_key(&asset),"labels":spec.labels,
                "badge":spec.badge,"price":spec.cost,"shop":spec.shop,"shopId":spec.shop_id,
                "dictionary":format!("stream/{asset}.ytd"),"position":spec.position,
                "rotation":spec.rotation,"scale":spec.scale
            }));
        }
        fs::write(
            tattoos.join("tattoos-info.json"),
            serde_json::to_vec_pretty(&rows)?,
        )?;
    }
    Ok(())
}

// Copy the shared metadata for Enhanced first, then move the generated Legacy files.
pub(crate) fn append_tattoos(
    resource: &Path,
    tattoos: &Path,
    enhanced: Option<&std::collections::BTreeMap<String, PathBuf>>,
) -> Result<()> {
    for entry in walkdir::WalkDir::new(tattoos) {
        let entry = entry?;
        if !entry.file_type().is_file() {
            continue;
        }
        let relative = entry.path().strip_prefix(tattoos)?;
        if relative == Path::new("fxmanifest.lua") {
            continue;
        }
        let output = resource.join(relative);
        ensure!(
            !output.try_exists()?,
            "Duplicate output {}",
            relative.display()
        );
        if let Some(files) = enhanced
            && relative.starts_with("stream")
        {
            let name = entry
                .file_name()
                .to_str()
                .context("Invalid tattoo filename")?;
            let path = files
                .get(name)
                .with_context(|| format!("Missing Enhanced counterpart for {name}"))?;
            fs::copy(path, output)?;
        } else if enhanced.is_some() {
            fs::copy(entry.path(), output)?;
        } else {
            fs::rename(entry.path(), output)?;
        }
    }
    let manifest = resource.join("fxmanifest.lua");
    let mut content = fs::read_to_string(&manifest)?;
    for line in fs::read_to_string(tattoos.join("fxmanifest.lua"))?.lines() {
        if line.starts_with("file ") || line.starts_with("data_file ") {
            content.push_str(line);
            content.push('\n')
        }
    }
    fs::write(manifest, content)?;
    Ok(())
}

fn export_layout(
    parent: &Path,
    name: &str,
    p: &Project,
    inspector: bool,
    layout: pack::Layout<'_>,
) -> Result<PathBuf> {
    if !p.makeup.is_empty() {
        pack::validate_name(name)?;
        fs::create_dir_all(parent)?;
        let dest = parent.join(name);
        ensure!(
            !dest.try_exists()? && !dest.is_symlink(),
            "Choose a new resource folder"
        );
        let stage = tempfile::tempdir_in(parent)?;
        let resource = if p.items.is_empty() && p.tattoos.is_empty() {
            empty_overlay_resource(stage.path(), name)?
        } else {
            let mut clothing = p.clone();
            clothing.makeup.clear();
            export_layout(stage.path(), name, &clothing, inspector, layout)?
        };
        for (slot, path) in &p.makeup {
            crate::extras::validate_makeup_file(slot, Path::new(path))?;
        }
        copy_makeup(&resource, &p.makeup)?;
        install_guide(
            &resource,
            name,
            p.addon && (!p.items.is_empty() || !p.tattoos.is_empty()),
            false,
        )?;
        crate::project::publish_directory(&resource, &dest)?;
        return Ok(dest);
    }
    if p.tattoos.is_empty() {
        return pack::export_with_inspector(parent, name, p.addon, &p.items, inspector, layout);
    }
    ensure!(pack::validate_name(name).is_ok(), "Invalid resource name");
    fs::create_dir_all(parent)?;
    let dest = parent.join(name);
    ensure!(!dest.try_exists()?, "Choose a new resource folder");
    let stage = tempfile::tempdir_in(parent)?;
    let tattoos = stage.path().join("overlays");
    build_tattoos(p, &tattoos, inspector)?;
    if p.items.is_empty() {
        install_guide(&tattoos, name, p.addon, false)?;
        crate::project::publish_directory(&tattoos, &dest)?;
        return Ok(dest);
    }
    let clothing = stage.path().join("clothing");
    fs::create_dir(&clothing)?;
    let resource =
        pack::export_with_inspector(&clothing, name, p.addon, &p.items, inspector, layout)?;
    append_tattoos(&resource, &tattoos, None)?;
    install_guide(&resource, name, p.addon, false)?;
    crate::project::publish_directory(&resource, &dest)?;
    Ok(dest)
}

/// Use the same expanded order and collection boundaries as a combined build.
pub fn export_collections(
    parent: &Path,
    name: &str,
    p: &Project,
    inspector: bool,
    enhanced: Option<&Path>,
) -> Result<PathBuf> {
    stage_collections(parent, name, p, inspector, enhanced, true)
}

pub(crate) fn stage_collections(
    parent: &Path,
    name: &str,
    p: &Project,
    inspector: bool,
    enhanced: Option<&Path>,
    publish: bool,
) -> Result<PathBuf> {
    ensure!(
        p.resource_size_cap_bytes.is_none(),
        "Resource size splitting cannot be combined with split_collections"
    );
    use std::collections::{BTreeMap, HashMap};
    let scratch = tempfile::tempdir()?;
    let (build, _) = p.fivem_build(scratch.path())?;
    let p = build.as_ref();
    pack::validate_name(name)?;
    ensure!(
        if p.items.is_empty() {
            !p.tattoos.is_empty() || !p.makeup.is_empty()
        } else {
            p.addon
        },
        "Choose clothing add-ons or overlays"
    );
    let dest = parent.join(name);
    ensure!(
        !dest.try_exists()? && !dest.is_symlink(),
        "Choose a new output folder"
    );
    let items = pack::export_items(&p.items, true)?;
    let candidates = enhanced.map(pack::enhanced_candidates).transpose()?;
    let enhanced = candidates.as_ref();
    if let Some(folder) = enhanced
        && items.iter().any(|item| item.keep_slot_source.is_some())
    {
        // Check filename bindings across collections before building individual resources.
        pack::enhanced_items(&items, p.addon, folder)?;
    }
    let mut groups = BTreeMap::new();
    let mut indices = HashMap::new();
    for (n, item) in items.iter().map(AsRef::as_ref).enumerate() {
        indices.insert(std::ptr::from_ref(item), n);
        groups
            .entry(item.gender.as_str())
            .or_insert_with(BTreeMap::new)
            .entry(item.slot.as_str())
            .or_insert_with(Vec::new)
            .push(item);
    }
    let mut pages = BTreeMap::<String, Vec<usize>>::new();
    let mut membership = vec![String::new(); items.len()];
    let mut seen = std::collections::BTreeSet::new();
    for (gender, slots) in groups {
        for (collection, slots) in p.layout().pages(name, gender, slots, true) {
            pack::validate_name(&collection)?;
            ensure!(
                crate::package::safe_component(&collection)
                    && seen.insert((gender, collection.clone())),
                "Invalid or duplicate collection {collection}"
            );
            let list = pages.entry(collection.clone()).or_default();
            for item in slots.into_values().flatten() {
                let index = indices[&std::ptr::from_ref(item)];
                membership[index].clone_from(&collection);
                list.push(index);
            }
        }
    }
    // Switch metadata belongs to the resource containing both endpoints.
    // Connect collections, including implicit mask-to-hair rules, before
    // publishing any directories. A star suffices for all hair per gender.
    let mut links = BTreeMap::<&str, std::collections::BTreeSet<&str>>::new();
    pack::visit_build_links(&items, |a, b| {
        let (a, b) = (membership[a].as_str(), membership[b].as_str());
        if a != b {
            links.entry(a).or_default().insert(b);
            links.entry(b).or_default().insert(a);
        }
    })?;
    fs::create_dir_all(parent)?;
    let stage = tempfile::tempdir_in(parent)?;
    let export_part = |name: &str, part: &Project, inspector| {
        stage_editions(stage.path(), name, part, inspector, enhanced, None)
    };
    while let Some((collection, mut rows)) = pages.pop_first() {
        crate::progress::checkpoint()?;
        let mut queue = vec![collection.as_str()];
        while let Some(key) = queue.pop() {
            for &other in links.get(key).into_iter().flatten() {
                if let Some(linked) = pages.remove(other) {
                    rows.extend(linked);
                    queue.push(other);
                }
            }
        }
        rows.sort_unstable();
        let mut part = Project {
            addon: true,
            category_folders: p.category_folders,
            clothes_dump: p.clothes_dump,
            group_folders: p.group_folders,
            details: p.details.clone(),
            ..Default::default()
        };
        for n in rows {
            let mut item = items[n].as_ref().clone();
            item.collection.clone_from(&membership[n]);
            part.items.push(item);
        }
        export_part(&collection, &part, inspector)?;
    }
    if !p.makeup.is_empty() {
        let overlays = Project {
            makeup: p.makeup.clone(),
            ..Default::default()
        };
        // validate_name guarantees ASCII. Keep the suffix within the resource limit.
        let resource = format!("{}_makeup", &name[..name.len().min(41)]);
        export_part(&resource, &overlays, false)?;
    }
    if !p.tattoos.is_empty() {
        let tattoos = Project {
            addon: true,
            tattoos: p.tattoos.clone(),
            tattoo_outputs: p.tattoo_outputs.clone(),
            tattoos_dump: p.tattoos_dump,
            ..Default::default()
        };
        export_part(
            &format!("{}_tattoos", &name[..name.len().min(40)]),
            &tattoos,
            inspector,
        )?;
    }
    if publish {
        crate::progress::begin_commit()?;
    } else {
        crate::progress::checkpoint()?;
    }
    crate::project::publish_directory(stage.path(), &dest)?;
    Ok(dest)
}

pub fn export_editions(
    parent: &Path,
    name: &str,
    p: &Project,
    inspector: bool,
    enhanced: Option<&Path>,
) -> Result<PathBuf> {
    let candidates = enhanced.map(pack::enhanced_candidates).transpose()?;
    stage_editions(parent, name, p, inspector, candidates.as_ref(), None)
}
fn stage_editions(
    parent: &Path,
    name: &str,
    p: &Project,
    inspector: bool,
    enhanced: Option<&std::collections::BTreeMap<String, Vec<PathBuf>>>,
    previous: Option<&Path>,
) -> Result<PathBuf> {
    let scratch = tempfile::tempdir()?;
    let (build, _) = p.fivem_build(scratch.path())?;
    let p = build.as_ref();
    let inventories = std::cell::RefCell::<Vec<split::Inventory>>::default();
    // Overlays add stream files after clothing verification. Walk those mixed resources in full.
    let collect =
        p.resource_size_cap_bytes.is_some() && p.tattoos.is_empty() && p.makeup.is_empty();
    let layout = pack::Layout {
        inventory: collect.then_some(&inventories),
        previous,
        ..p.layout()
    };
    let export = |output: &Path| {
        if let Some(source) = enhanced {
            pack::export_dual(output, name, p, source, inspector, layout)
        } else {
            export_layout(output, name, p, inspector, layout)
        }
    };
    let Some(cap) = p.resource_size_cap_bytes else {
        return export(parent);
    };
    ensure!(cap > 0, "Resource size cap must be positive");
    ensure!(
        p.addon && !inspector,
        "Resource size splitting requires FiveM add-on mode with the inspector disabled"
    );
    pack::validate_name(name)?;
    let dest = parent.join(name);
    ensure!(
        !dest.try_exists()? && !dest.is_symlink(),
        "Choose a new output folder"
    );
    fs::create_dir_all(parent)?;
    let stage = tempfile::tempdir_in(parent)?;
    let built = export(stage.path())?;
    let mut verified = inventories.into_inner().into_iter();
    let mut guide = String::from(split::GUIDE_HEADER);
    if enhanced.is_some() {
        let mut did_split = false;
        for edition in ["Legacy", "Enhanced"] {
            let names = split::split(&built.join(edition), name, cap, verified.next())?;
            did_split |= names.len() > 1;
            append_split_commands(&mut guide, edition, &names);
        }
        if did_split {
            for edition in ["Legacy", "Enhanced"] {
                point_to_split_guide(&built.join(edition).join(name), "../../INSTALL.md")?;
            }
            let path = built.join("INSTALL.md");
            if let Some((_, shops)) = fs::read_to_string(&path)?.split_once("\n## Tattoo shops\n") {
                guide.push_str("\n## Tattoo shops\n");
                guide.push_str(shops);
            }
            fs::write(path, guide)?;
        }
    } else {
        let names = split::split(stage.path(), name, cap, verified.next())?;
        if names.len() == 1 {
            crate::progress::checkpoint()?;
            crate::project::publish_directory(&built, &dest)?;
            return Ok(dest);
        }
        append_split_commands(&mut guide, "Legacy", &names);
        point_to_split_guide(&built, "../INSTALL.md")?;
        fs::write(stage.path().join("INSTALL.md"), guide)?;
    }
    crate::progress::checkpoint()?;
    let output = if enhanced.is_some() {
        built.as_path()
    } else {
        stage.path()
    };
    crate::project::publish_directory(output, &dest)?;
    Ok(dest)
}

// Keep the commands in one place and keep the base resource under its size cap.
fn point_to_split_guide(base: &Path, relative: &str) -> Result<()> {
    let path = base.join("INSTALL.md");
    let old = fs::read_to_string(&path)?;
    let shops = old
        .find("\n## Tattoo shops\n")
        .map_or("", |start| &old[start..]);
    let guide = format!(
        "# Split FiveM resource\n\nFollow the [top-level installation guide]({relative}) for the complete set of folders and their start order. Keep all resources from the chosen edition together.\n{shops}"
    );
    ensure!(
        guide.len() <= old.len(),
        "Split instructions exceed the original guide size"
    );
    fs::write(path, guide)?;
    Ok(())
}

fn append_split_commands(guide: &mut String, edition: &str, names: &[String]) {
    guide.push_str(&format!("\n## {edition}\n\n```cfg\n"));
    for resource in names.iter().skip(1).chain(names.first()) {
        guide.push_str(&format!("ensure {resource}\n"));
    }
    guide.push_str("```\n");
}

pub(crate) fn project_resource_name<'a>(
    project: Option<&'a Path>,
    p: &Project,
    inspector: bool,
) -> Result<&'a str> {
    let name = project
        .and_then(Path::file_stem)
        .and_then(|s| s.to_str())
        .context("Save the project before building.")?;
    pack::validate_name(name).with_context(|| {
        format!("The project filename '{name}' is also the FiveM resource name. Use Save as (Ctrl+Shift+S) with a name like city_clothes.vcloth.")
    })?;
    ensure!(
        p.resource_size_cap_bytes.is_none() || (p.addon && !inspector),
        "The FiveM resource size cap requires add-on mode with Inspector off. Change those build options or clear the cap in Settings."
    );
    Ok(name)
}

pub(crate) fn new_target(parent: &Path, name: &str) -> Result<PathBuf> {
    pack::validate_name(name)?;
    let target = parent.join(name);
    ensure!(
        !target.try_exists()? && !target.is_symlink(),
        "{} already exists. Choose another parent folder or use Build history to update a managed resource.",
        target.display()
    );
    // Resolve directory links before checking for a resource above stream/ or other subfolders.
    let absolute = std::path::absolute(parent)?;
    if let Some(existing) = absolute.ancestors().find(|p| p.is_dir()) {
        for dir in existing.canonicalize()?.ancestors() {
            ensure!(
                !dir.join("fxmanifest.lua").is_file() && !dir.join("__resource.lua").is_file(),
                "Choose a parent folder outside the existing FiveM resource {}.",
                dir.display()
            );
        }
    }
    Ok(target)
}

pub fn build(
    parent: &Path,
    name: &str,
    p: &Project,
    inspector: bool,
    enhanced: Option<PathBuf>,
) -> Result<Profile> {
    let target = new_target(parent, name)?;
    fs::create_dir_all(parent)?;
    let stage = tempfile::tempdir_in(parent)?;
    let built = export_editions(stage.path(), name, p, inspector, enhanced.as_deref())?;
    let digest = fingerprint(&built)?;
    crate::progress::begin_commit()?;
    crate::project::publish_directory(&built, &target)?;
    Ok(Profile {
        target,
        addon: p.addon,
        inspector,
        enhanced,
        digest,
        previous: vec![],
        newer: vec![],
    })
}
impl Profile {
    pub fn copy_target(&self, parent: &Path, p: &Project) -> Result<PathBuf> {
        ensure!(
            self.addon == p.addon,
            "Switch to the saved profile’s export mode before copying."
        );
        let name = self
            .target
            .file_name()
            .and_then(|s| s.to_str())
            .context("Missing resource name")?;
        let target = new_target(parent, name)?;
        if self.target.try_exists()? {
            ensure!(
                !parent
                    .canonicalize()?
                    .starts_with(self.target.canonicalize()?),
                "Choose a folder outside the managed resource."
            );
        }
        Ok(target)
    }
    pub fn build_copy(&self, parent: &Path, p: &Project) -> Result<Self> {
        let target = self.copy_target(parent, p)?;
        let name = target
            .file_name()
            .and_then(|n| n.to_str())
            .context("Invalid resource name")?;
        build(parent, name, p, self.inspector, self.enhanced.clone())
    }
    pub fn can_rollback(&self) -> bool {
        !self.previous.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.newer.is_empty()
    }
    pub fn update(&self, p: &Project) -> Result<Self> {
        ensure!(
            self.addon == p.addon,
            "Switch to the saved profile's export mode before updating."
        );
        let parent = self.target.parent().context("Missing parent")?;
        let name = self
            .target
            .file_name()
            .and_then(|n| n.to_str())
            .context("Invalid resource name")?;
        let history = self.history()?;
        fs::create_dir_all(&history)?;
        let lock = fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .open(history.join("publish.lock"))?;
        lock.try_lock().context("Another export is in progress")?;
        let stage = tempfile::tempdir_in(parent)?;
        let next = stage_editions(
            stage.path(),
            name,
            p,
            self.inspector,
            self.enhanced
                .as_deref()
                .map(pack::enhanced_candidates)
                .transpose()?
                .as_ref(),
            Some(&self.target),
        )?;
        // Check published drift and compute the staged digest once under the lock.
        let (current, digest) = fingerprints(&self.target, Some(&next))?;
        ensure!(
            current == self.digest,
            "Output changed outside vClothTool. Choose a new destination."
        );
        ensure!(
            self.digest != digest,
            "Already up to date. No changes written."
        );
        self.swap_locked(&history, &next, digest, HistoryStep::Update)
    }
    fn check_output(&self) -> Result<()> {
        ensure!(
            fingerprint(&self.target)? == self.digest,
            "Output changed outside vClothTool. Choose a new destination."
        );
        Ok(())
    }
    pub fn rollback(&self) -> Result<Self> {
        self.restore(self.previous.last(), HistoryStep::Back)
    }
    pub fn redo(&self) -> Result<Self> {
        self.restore(self.newer.last(), HistoryStep::Forward)
    }
    fn restore(&self, entry: Option<&(String, String)>, step: HistoryStep) -> Result<Self> {
        let (id, hash) = entry.context("No saved resource in that direction")?;
        let backup = self.history()?.join(Uuid::parse_str(id)?.to_string());
        self.swap(&backup, hash.clone(), step)
    }
    fn history(&self) -> Result<PathBuf> {
        let root = self
            .target
            .parent()
            .context("Missing output parent")?
            .join(".vcloth-history");
        ensure!(!root.is_symlink(), "Linked history directory");
        Ok(root)
    }
    fn swap(&self, source: &Path, digest: String, step: HistoryStep) -> Result<Self> {
        let history = self.history()?;
        fs::create_dir_all(&history)?;
        let lock = fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .open(history.join("publish.lock"))?;
        lock.try_lock().context("Another export is in progress")?;
        self.check_output()?;
        ensure!(
            fingerprint(source)? == digest,
            "Staged resource was modified. No changes written."
        );
        self.swap_locked(&history, source, digest, step)
    }
    fn swap_locked(
        &self,
        history: &Path,
        source: &Path,
        digest: String,
        step: HistoryStep,
    ) -> Result<Self> {
        let id = Uuid::new_v4().to_string();
        let old = history.join(&id);
        crate::progress::begin_commit()?;
        fs::rename(&self.target, &old)?;
        if let Err(err) = fs::rename(source, &self.target) {
            fs::rename(&old, &self.target).with_context(|| {
                format!(
                    "Could not restore prior resource. Recover it from {}",
                    old.display()
                )
            })?;
            return Err(err.into());
        }
        let mut next = self.clone();
        let displaced = (id, self.digest.clone());
        match step {
            HistoryStep::Back => {
                next.previous.pop();
                next.newer.push(displaced);
            }
            HistoryStep::Forward => {
                next.newer.pop();
                next.previous.push(displaced);
            }
            HistoryStep::Update => {
                next.newer.clear();
                next.previous.push(displaced);
            }
        }
        next.digest = digest;
        Ok(next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_build_checks_name_and_size_cap_before_choosing_output() -> Result<()> {
        let mut project = Project::default();
        let valid = Some(Path::new("summer_pack.vcloth"));
        let error = project_resource_name(Some(Path::new("my pack.vcloth")), &project, false)
            .unwrap_err();
        assert!(error.to_string().contains("Ctrl+Shift+S"));
        assert_eq!(project_resource_name(valid, &project, true)?, "summer_pack");
        project.resource_size_cap_bytes = Some(1_000_000);
        project.addon = false;
        assert!(project_resource_name(valid, &project, false).is_err());
        project.addon = true;
        assert!(project_resource_name(valid, &project, true).is_err());
        assert_eq!(project_resource_name(valid, &project, false)?, "summer_pack");
        Ok(())
    }

    #[test]
    fn new_build_rejects_existing_and_nested_resources_without_writing() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let parent = dir.path();
        let target = new_target(parent, "summer")?;
        assert!(!target.exists());
        fs::create_dir(&target)?;
        let collision = new_target(parent, "summer").unwrap_err().to_string();
        assert!(collision.contains("summer") && collision.contains("Build history"));
        let nested = target.join("stream/models");
        fs::create_dir_all(&nested)?;
        let alias = dir.path().join("alias");
        #[cfg(windows)]
        let linked = std::os::windows::fs::symlink_dir(&nested, &alias).is_ok();
        #[cfg(unix)]
        let linked = std::os::unix::fs::symlink(&nested, &alias).is_ok();
        for manifest in ["fxmanifest.lua", "__resource.lua"] {
            fs::write(target.join(manifest), b"game 'gta5'")?;
            assert!(new_target(&target, "winter").is_err());
            assert!(new_target(&nested, "winter").is_err());
            if linked {
                assert!(new_target(&alias, "winter").is_err());
            }
            assert!(!target.join("winter").exists());
            fs::remove_file(target.join(manifest))?;
        }
        Ok(())
    }

    #[test]
    fn makeup_rejects_nested_case_insensitive_collisions() -> Result<()> {
        let root = tempfile::tempdir()?;
        let nested = root.path().join("stream/collection");
        fs::create_dir_all(&nested)?;
        fs::write(nested.join("MP_FM_FAOV_001.YTD"), b"original")?;
        let source = root.path().join("source.ytd");
        fs::write(&source, b"overlay")?;
        let slot = "mp_fm_faov_001.ytd";
        let overlays = [(slot.to_owned(), source.to_str().unwrap().to_owned())].into();
        let err = copy_makeup(root.path(), &overlays).unwrap_err();
        assert_eq!(err.to_string(), format!("Duplicate output {slot}"));
        assert!(!root.path().join("stream").join(slot).exists());
        Ok(())
    }

    #[test]
    fn split_zip_staging_keeps_cancellation_open() -> Result<()> {
        std::thread::spawn(|| -> Result<()> {
            let token = crate::progress::Cancellation::default();
            token.clone().attach();
            let root = tempfile::tempdir()?;
            let source = root.path().join("source.ydd");
            fs::write(&source, b"model")?;
            let p = Project {
                addon: true,
                items: vec![pack::Item {
                    gender: "male".into(),
                    slot: "jbib".into(),
                    model: source.to_string_lossy().into_owned(),
                    ..Default::default()
                }],
                ..Default::default()
            };
            stage_collections(root.path(), "zipstage", &p, false, None, false)?;
            token.cancel();
            assert!(crate::progress::checkpoint().is_err());
            Ok(())
        })
        .join()
        .unwrap()
    }

    #[test]
    fn paired_fingerprints_match_independent_walks() -> Result<()> {
        let root = tempfile::tempdir()?;
        let a = root.path().join("old");
        let b = root.path().join("new");
        for dir in [&a, &b] {
            fs::create_dir_all(dir.join("stream"))?;
        }
        fs::write(a.join("added"), b"first")?;
        fs::write(b.join("removed"), b"second")?;
        fs::write(a.join("stream/shared"), [1u8; 70000])?;
        fs::hard_link(a.join("stream/shared"), b.join("stream/shared"))?;
        fs::write(a.join("stream/changed"), b"old")?;
        fs::write(b.join("stream/changed"), b"new")?;
        assert_eq!(
            fingerprints(&a, Some(&b))?,
            (fingerprint(&a)?, fingerprint(&b)?)
        );
        Ok(())
    }

    #[test]
    fn unchanged_assets_reuse_output_while_changed_files_rollback() -> Result<()> {
        let root = tempfile::tempdir()?;
        let model = root.path().join("source.ydd");
        let tex = root.path().join("source.ytd");
        fs::write(&model, b"model")?;
        fs::write(&tex, b"green")?;
        let p = Project {
            addon: true,
            category_folders: true,
            items: vec![pack::Item {
                gender: "male".into(),
                slot: "jbib".into(),
                model: model.to_string_lossy().into(),
                textures: vec![tex.to_string_lossy().into()],
                ..Default::default()
            }],
            ..Default::default()
        };
        let initial = build(root.path(), "summer", &p, false, None)?;
        let stream = Path::new("stream/jbib");
        let ydd = stream.join("mp_m_freemode_01_summer^jbib_000_u.ydd");
        let ytd = stream.join("mp_m_freemode_01_summer^jbib_diff_000_a_uni.ytd");
        fs::write(&tex, b"amber")?;
        let updated = initial.update(&p)?;
        let previous = updated.history()?.join(&updated.previous[0].0);
        assert_eq!(fs::read(previous.join(&ytd))?, b"green");
        assert_eq!(fs::read(updated.target.join(&ytd))?, b"amber");
        // On volumes supporting links, changing only the published timestamp
        // also changes the prior file's timestamp, never the project source.
        if fs::hard_link(&model, root.path().join("probe")).is_ok() {
            let time = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000_000);
            fs::File::options()
                .write(true)
                .open(updated.target.join(&ydd))?
                .set_modified(time)?;
            assert_eq!(previous.join(&ydd).metadata()?.modified()?, time);
            assert_ne!(model.metadata()?.modified()?, time);
        }
        let restored = updated.rollback()?;
        assert_eq!(fs::read(restored.target.join(&ytd))?, b"green");
        fs::write(&tex, b"green")?;
        fs::write(restored.target.join(&ydd), b"other")?;
        assert!(
            restored
                .update(&p)
                .unwrap_err()
                .to_string()
                .contains("changed outside")
        );
        Ok(())
    }
    #[test]
    fn export_history_survives_reopen_and_rejects_modified_versions() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let model = dir.path().join("source.ydd");
        let p = Project {
            addon: true,
            items: vec![pack::Item {
                gender: "male".into(),
                slot: "jbib".into(),
                model: model.to_string_lossy().into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        fs::write(&model, b"one")?;
        let first = build(dir.path(), "demo", &p, false, None)?;
        let legacy = serde_json::to_value(&first)?;
        assert!(legacy.get("newer").is_none());
        let first: Profile = serde_json::from_value(legacy)?;
        assert!(!first.can_redo());
        fs::write(&model, b"two")?;
        let second = first.update(&p)?;
        fs::write(&model, b"three")?;
        let third = second.update(&p)?;
        let back = third.rollback()?.rollback()?;
        assert_eq!(fingerprint(&back.target)?, first.digest);
        assert!(!back.can_rollback() && back.can_redo());
        let reopened: Profile = serde_json::from_slice(&serde_json::to_vec(&back)?)?;
        let staged = reopened.history()?.join(&reopened.newer.last().unwrap().0);
        let external = staged.join("changed.txt");
        fs::write(&external, b"outside")?;
        assert!(reopened.redo().is_err());
        assert_eq!(fingerprint(&reopened.target)?, first.digest);
        fs::remove_file(external)?;
        let restored = reopened.redo()?;
        assert_eq!(fingerprint(&restored.target)?, second.digest);
        assert!(restored.can_rollback() && restored.can_redo());
        let latest = restored.redo()?;
        assert_eq!(fingerprint(&latest.target)?, third.digest);
        assert!(!latest.can_redo());
        let middle = latest.rollback()?;
        fs::write(&model, b"new branch")?;
        let branch = middle.update(&p)?;
        assert!(!branch.can_redo());
        assert_eq!(branch.rollback()?.digest, second.digest);
        Ok(())
    }

    #[test]
    fn updates_refuse_drift_and_restore_previous_bytes() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let model = dir.path().join("test.ydd");
        fs::write(&model, b"initial")?;
        let p = Project {
            addon: true,
            items: vec![pack::Item {
                gender: "male".into(),
                slot: "jbib".into(),
                model: model.to_string_lossy().into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let a = build(dir.path(), "demo", &p, false, None)?;
        assert!(a.update(&p).is_err());
        fs::write(&model, b"revision")?;
        let b = a.update(&p)?;
        assert!(b.can_rollback());
        assert!(a.update(&p).is_err());
        let other = tempfile::tempdir()?;
        assert!(b.build_copy(dir.path(), &p).is_err());
        assert!(b.build_copy(&b.target, &p).is_err());
        let copy = b.build_copy(other.path(), &p)?;
        assert_eq!(copy.target, other.path().join("demo"));
        assert_eq!(copy.digest, b.digest);
        assert!(!copy.can_rollback());
        let c = b.rollback()?;
        assert_eq!(fingerprint(&copy.target)?, b.digest);
        assert_eq!(fingerprint(&c.target)?, a.digest);
        assert!(!c.can_rollback());
        fs::write(c.target.join("manual.txt"), b"external")?;
        assert!(c.update(&p).is_err());
        assert_eq!(fs::read(c.target.join("manual.txt"))?, b"external");
        Ok(())
    }
}

#[cfg(test)]
mod texture_split_regression {
    use super::*;

    #[test]
    fn editions_split_addon_textures_without_mutating_source() -> Result<()> {
        let root = tempfile::tempdir()?;
        let model = root.path().join("source.ydd");
        fs::write(&model, b"model")?;
        let mut textures = Vec::new();
        for index in 0..28u8 {
            let path = root.path().join(format!("texture_{index}.ytd"));
            fs::write(&path, [index])?;
            textures.push(path.to_string_lossy().into_owned());
        }
        let mut project = Project {
            addon: true,
            items: vec![pack::Item {
                gender: "male".into(),
                slot: "jbib".into(),
                model: model.to_string_lossy().into_owned(),
                textures,
                ..Default::default()
            }],
            ..Default::default()
        };
        let output = export_editions(root.path(), "split", &project, false, None)?;
        let stream = output.join("stream");
        for drawable in 0..2 {
            assert_eq!(
                fs::read(stream.join(format!("mp_m_freemode_01_split^jbib_{drawable:03}_u.ydd")))?,
                b"model"
            );
            let count = if drawable == 0 { 26 } else { 2 };
            for texture in 0..count {
                let letter = (b'a' + texture as u8) as char;
                assert_eq!(
                    fs::read(stream.join(format!(
                        "mp_m_freemode_01_split^jbib_diff_{drawable:03}_{letter}_uni.ytd"
                    )))?,
                    [((drawable * 26) + texture) as u8]
                );
            }
        }
        assert!(stream.join("mp_m_freemode_01_split.ymt").is_file());
        assert_eq!(fs::read_dir(&stream)?.count(), 31);
        assert_eq!(fs::read(&model)?, b"model");
        for (index, path) in project.items[0].textures.iter().enumerate() {
            assert_eq!(fs::read(path)?, [index as u8]);
        }
        project.addon = false;
        assert!(export_editions(root.path(), "replacement", &project, false, None).is_err());
        assert!(!root.path().join("replacement").exists());
        project.addon = true;
        let mut trigger = project.items[0].clone();
        trigger.slot = "uppr".into();
        project.items.push(trigger);
        project.items[0].alternates = vec![model.display().to_string(); 2];
        pack::set_conditional_switch(&mut project.items, 1, 0, 2, true)?;
        let resource = export_editions(root.path(), "linked", &project, false, None)?;
        let xml = fs::read_to_string(resource.join("pedalternativevariations_linked.meta"))?;
        assert_eq!(xml.matches(r#"<alt value="2"/>"#).count(), 2);
        for index in 0..2 {
            let trigger = format!(r#"<component value="3"/><index value="{index}"/></Item>"#);
            assert_eq!(xml.matches(&trigger).count(), 2);
        }
        Ok(())
    }
}

#[cfg(test)]
mod resource_size_tests {
    use super::*;

    #[test]
    fn resource_size_cap_preserves_metadata_and_drawable_companions() -> Result<()> {
        let root = tempfile::tempdir()?;
        let asset = |name: &str, bytes: usize| -> Result<String> {
            let path = root.path().join(name);
            fs::write(&path, vec![42; bytes])?;
            Ok(path.to_str().context("Invalid fixture path")?.into())
        };
        let item = pack::Item {
            gender: "male".into(),
            slot: "hair".into(),
            model: asset("model.ydd", 7000)?,
            alternates: vec![asset("alternate.ydd", 1000)?],
            physics: Some(asset("physics.yld", 1000)?),
            textures: vec![asset("texture.ytd", 1000)?],
            ..Default::default()
        };
        let mut project = Project {
            addon: true,
            group_folders: true,
            items: vec![item.clone(), item],
            ..Default::default()
        };
        let baseline = export_project(&root.path().join("baseline"), "gear", &project, false)?;
        project.resource_size_cap_bytes = Some(11_000);
        let parent = root.path().join("capped");
        let output = export_project(&parent, "gear", &project, false)?;
        let resources = ["gear", "gear_assets_01", "gear_assets_02"];
        let mut sizes = [0; 3];
        for (i, resource) in resources.iter().enumerate() {
            for entry in walkdir::WalkDir::new(output.join(resource)) {
                let entry = entry?;
                if entry.file_type().is_file() {
                    sizes[i] += entry.metadata()?.len();
                }
            }
        }
        assert!(sizes.into_iter().all(|size| size <= 11_000));
        let commands = "ensure gear_assets_01\nensure gear_assets_02\nensure gear\n";
        assert!(fs::read_to_string(output.join("INSTALL.md"))?.contains(commands));
        for entry in walkdir::WalkDir::new(&baseline) {
            let entry = entry?;
            if !entry.file_type().is_file() {
                continue;
            }
            let relative = entry.path().strip_prefix(&baseline)?;
            if relative == Path::new("INSTALL.md") {
                let nested = fs::read_to_string(output.join("gear/INSTALL.md"))?;
                assert!(nested.contains("](../INSTALL.md)") && !nested.contains("ensure gear"));
                continue;
            }
            let filename = entry.file_name().to_string_lossy();
            let resource = if filename.contains('^') {
                if filename.contains("_000") {
                    resources[1]
                } else {
                    resources[2]
                }
            } else {
                resources[0]
            };
            assert_eq!(
                fs::read(entry.path())?,
                fs::read(output.join(resource).join(relative))?
            );
        }
        assert_eq!(fs::read(root.path().join("model.ydd"))?, vec![42; 7000]);

        let enhanced = root.path().join("counterparts");
        fs::create_dir(&enhanced)?;
        for filename in ["model.ydd", "alternate.ydd", "physics.yld", "texture.ytd"] {
            fs::copy(root.path().join(filename), enhanced.join(filename))?;
        }
        let paired = export_editions(
            &root.path().join("paired"),
            "gear",
            &project,
            false,
            Some(&enhanced),
        )?;
        for folder in [&output, &paired] {
            let report = crate::verify::verify_pack(folder)?;
            assert!(report.errors.is_empty(), "{report:?}");
        }
        let guide = paired.join("INSTALL.md");
        let original = fs::read_to_string(&guide)?;
        fs::write(
            &guide,
            original.replacen("ensure gear_assets_01", "ensure gear_assets_02", 1),
        )?;
        let report = crate::verify::verify_pack(&paired)?;
        assert!(
            report
                .errors
                .iter()
                .any(|e| e.contains("Legacy") && e.contains("order")),
            "{report:?}"
        );
        fs::write(&guide, original)?;
        for edition in ["Legacy", "Enhanced"] {
            let nested = fs::read_to_string(paired.join(edition).join("gear/INSTALL.md"))?;
            assert!(nested.contains("](../../INSTALL.md)") && !nested.contains("ensure gear"));
            for resource in resources {
                assert!(
                    paired
                        .join(edition)
                        .join(resource)
                        .join("fxmanifest.lua")
                        .is_file()
                );
            }
        }
        let zip = root.path().join("gear.zip");
        crate::package::export_resource_zip(&zip, "gear", &project, false, Some(&enhanced))?;
        let mut archive = zip::ZipArchive::new(fs::File::open(zip)?)?;
        assert!(
            archive
                .by_name("Enhanced/gear_assets_01/fxmanifest.lua")
                .is_ok()
        );

        drop(archive);
        for (label, counterpart) in [
            ("legacy_only", None),
            ("both_split", Some(enhanced.as_path())),
            ("legacy_split", Some(enhanced.as_path())),
        ] {
            if label == "legacy_split" {
                for filename in ["model.ydd", "alternate.ydd", "physics.yld", "texture.ytd"] {
                    fs::write(enhanced.join(filename), [24; 64])?;
                }
            }
            let zip = root.path().join(format!("{label}.zip"));
            crate::package::export_resource_zip(&zip, "gear", &project, false, counterpart)?;
            let destination = root.path().join(label);
            let imported =
                crate::project::open(&crate::package::import_project(&zip, &destination)?)?;
            assert!(imported.group_folders);
            assert_eq!(imported.collection_name, "gear");
            assert_eq!(imported.items.len(), 2);
            for item in &imported.items {
                assert_eq!(item.alternates.len(), 1);
                assert_eq!(item.textures.len(), 1);
                assert_eq!(fs::read(&item.model)?, vec![42; 7000]);
                assert_eq!(fs::read(item.physics.as_ref().unwrap())?, vec![42; 1000]);
            }
            if counterpart.is_some() {
                let expected = if label == "legacy_split" {
                    vec![24; 64]
                } else {
                    vec![42; 7000]
                };
                for entry in walkdir::WalkDir::new(&baseline) {
                    let entry = entry?;
                    if entry.file_name().to_string_lossy().ends_with("_u.ydd") {
                        assert_eq!(
                            fs::read(
                                destination
                                    .join("Enhanced")
                                    .join(entry.path().strip_prefix(&baseline)?)
                            )?,
                            expected
                        );
                    }
                }
            }
            let mut original = zip::ZipArchive::new(fs::File::open(zip)?)?;
            if label == "legacy_only" {
                for (case, omit) in [
                    ("partial", "gear_assets_02/fxmanifest.lua"),
                    ("unindexed", "vcloth-split-v2.json"),
                ] {
                    assert!(original.file_names().any(|name| name == omit));
                    let rejected_zip = root.path().join(format!("{case}.zip"));
                    crate::package::write_zip(&rejected_zip, |output| {
                        for i in 0..original.len() {
                            let mut entry = original.by_index(i)?;
                            if entry.name() != omit {
                                output.start_file(
                                    entry.name(),
                                    zip::write::SimpleFileOptions::default(),
                                )?;
                                std::io::copy(&mut entry, output)?;
                            }
                        }
                        Ok(())
                    })?;
                    let failed_dest = root.path().join(case);
                    assert!(crate::package::import_project(&rejected_zip, &failed_dest).is_err());
                    assert!(!failed_dest.exists());
                }
            }
        }

        project.resource_size_cap_bytes = Some(9_000);
        let rejected = root.path().join("rejected");
        let error = export_project(&rejected, "gear", &project, false).unwrap_err();
        assert!(error.to_string().contains("Drawable"), "{error:#}");
        assert!(!rejected.join("gear").exists());
        Ok(())
    }
}
