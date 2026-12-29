use crate::pack::Item;
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fs::File,
    io::{self, Read},
    path::{Path, PathBuf},
};
use tempfile::{NamedTempFile, TempDir};
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

pub(crate) mod impact;
pub(crate) mod library;

/// Named shortcuts shared by both bundled freemode movement dictionaries.
/// Previous/next still browse the full dictionary, including transitions.
pub(crate) const BUNDLED_MOTIONS: &[(&str, &str)] = &[
    ("Idle", "idle"),
    ("Walk", "walk"),
    ("Run", "run"),
    ("Sprint", "sprint"),
    ("Walk uphill", "walk_up"),
    ("Walk downhill", "walk_down"),
    ("Run uphill", "run_up"),
    ("Run downhill", "run_down"),
    ("Walk · turn left 180°", "walk_turn_180_l"),
    ("Walk · turn right 180°", "walk_turn_180_r"),
    ("Sprint · turn left", "sprint_turn_l"),
    ("Sprint · turn right", "sprint_turn_r"),
];

pub(crate) const MOTION_TRANSITIONS: &[(&str, &str)] = &[
    ("Walk start · left", "wstart_l_0"),
    ("Walk start · right", "wstart_r_0"),
    ("Walk stop · left", "wstop_l_0"),
    ("Walk stop · right", "wstop_r_0"),
    ("Walk to run · left", "walktorun_left"),
    ("Walk to run · right", "walktorun_right"),
    ("Run start · left", "rstart_l_0"),
    ("Run start · right", "rstart_r_0"),
    ("Run stop · left", "rstop_l"),
    ("Run stop · right", "rstop_r"),
    ("Quick stop · left", "rstop_quick_l"),
    ("Quick stop · right", "rstop_quick_r"),
    ("Run to walk · left", "runtowalk_left"),
    ("Run to walk · right", "runtowalk_right"),
    ("Run · turn left 180°", "run_turn_180_l"),
    ("Run · turn right 180°", "run_turn_180_r"),
];

const VERSION: u32 = 1;
const MAX_MANIFEST: u64 = 4 << 20;
pub(crate) const MAX_BODY: u64 = 128 << 20;
pub(crate) const MAX_BODIES: usize = 64;
pub(crate) const MAX_BODY_TOTAL: u64 = 512 << 20;

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Appearance {
    pub lighting: crate::preview::lighting::Lighting,
    pub render_mode: crate::preview::RenderMode,
    pub skeleton: bool,
    pub flat_maps: bool,
    pub highlight_missing: bool,
    pub floor: bool,
    pub pinned_floor: Option<f32>,
    pub only_active: bool,
    pub hide_default_ped: bool,
    pub preview_rules: bool,
    pub reduce_clipping: bool,
    pub bulk_only: bool,
}

#[derive(Clone, Default)]
pub struct Scene {
    pub appearance: Appearance,
    pub index: usize,
    pub texture: usize,
    pub selected: BTreeSet<usize>,
    pub variations: BTreeMap<usize, usize>,
    pub base: Vec<PathBuf>,
    pub body_textures: BTreeMap<usize, Vec<PathBuf>>,
    pub body_choices: BTreeMap<usize, usize>,
    pub hidden_bodies: BTreeSet<usize>,
    pub hidden_layers: BTreeSet<usize>,
    pub camera: [f32; 3],
    pub pan: [f32; 2],
    pub wire: bool,
    pub heel: bool,
    pub hair: bool,
    pub tint: bool,
    pub alt: usize,
    pub entry: usize,
    pub lod: Option<usize>,
}

pub struct Loaded {
    pub scene: Scene,
    pub assets: Option<TempDir>,
}

#[derive(Serialize, Deserialize)]
struct Manifest {
    #[serde(default)]
    appearance: Appearance,
    version: u32,
    #[serde(default)]
    entry: usize,
    lod: Option<usize>,
    active: Piece,
    marked: Vec<Piece>,
    alternate: Option<Asset>,
    bodies: Vec<String>,
    body_names: Option<Vec<String>>,
    #[serde(default)]
    hidden_bodies: BTreeSet<usize>,
    #[serde(default)]
    body_textures: BTreeMap<usize, Vec<String>>,
    #[serde(default)]
    body_choices: BTreeMap<usize, usize>,
    camera: [f32; 3],
    #[serde(default)]
    pan: [f32; 2],
    wire: bool,
    heel: bool,
    hair: bool,
    tint: bool,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
struct Piece {
    collection: Option<String>,
    variation: Option<usize>,
    #[serde(default)]
    hidden: bool,
    model: Asset,
    source_group: String,
    gender: String,
    slot: String,
    index: u32,
    suffix: String,
    texture: Option<Asset>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
struct Asset {
    name: String,
    sha256: String,
}

// A cache lives for one resolution pass only. Paths borrow the project rows.
type AssetDigests<'a> = std::collections::HashMap<&'a str, Option<String>>;

// A lookup belongs to exactly one immutable project snapshot. Small looks
// can scan directly, while library-wide checks amortize indexing across layers.
#[derive(Default)]
struct OutfitRows<'a> {
    items: &'a [Item],
    queries: usize,
    by_name: HashMap<String, Vec<usize>>,
    by_slot: HashMap<(&'a str, &'a str, u32, &'a str), Vec<usize>>,
}

impl<'a> OutfitRows<'a> {
    fn new(items: &'a [Item]) -> Self {
        Self {
            items,
            ..Self::default()
        }
    }

    fn candidates<'b>(&'b mut self, piece: &'b Piece) -> impl Iterator<Item = usize> + 'b {
        self.queries += 1;
        let indexed = self.items.len() >= 128 && self.queries >= 8;
        if indexed && self.queries == 8 {
            for (row, item) in self.items.iter().enumerate() {
                if let Ok(name) = filename(Path::new(&item.model)) {
                    self.by_name
                        .entry(name.to_ascii_lowercase())
                        .or_default()
                        .push(row);
                }
                self.by_slot
                    .entry((&item.gender, &item.slot, item.index, &item.suffix))
                    .or_default()
                    .push(row);
            }
        }
        let mut scan = 0..if indexed { 0 } else { self.items.len() };
        let mut named = self
            .by_name
            .get(&piece.model.name.to_ascii_lowercase())
            .into_iter()
            .flatten()
            .copied()
            .peekable();
        let slot = (
            piece.gender.as_str(),
            piece.slot.as_str(),
            piece.index,
            piece.suffix.as_str(),
        );
        let mut slotted = self
            .by_slot
            .get(&slot)
            .into_iter()
            .flatten()
            .copied()
            .peekable();
        // A row can match both keys. Visit it once in the original order,
        // including reserved slots which can invalidate a previous match.
        std::iter::from_fn(move || {
            if let Some(row) = scan.next() {
                return Some(row);
            }
            match (named.peek(), slotted.peek()) {
                (Some(a), Some(b)) if a == b => {
                    named.next();
                    slotted.next()
                }
                (Some(a), Some(b)) if a < b => named.next(),
                (_, Some(_)) => slotted.next(),
                _ => named.next(),
            }
        })
    }
}

fn filename(path: &Path) -> Result<&str> {
    path.file_name()
        .and_then(|name| name.to_str())
        .context("Missing or invalid asset filename")
}

pub(crate) fn digest(path: &Path) -> Result<String> {
    let mut hash = Sha256::new();
    io::copy(&mut File::open(path)?, &mut hash)?;
    Ok(format!("{:x}", hash.finalize()))
}

impl Asset {
    fn capture(path: &str) -> Result<Self> {
        let path = Path::new(path);
        Ok(Self {
            name: filename(path)?.to_owned(),
            sha256: digest(path).with_context(|| format!("Read {}", path.display()))?,
        })
    }

    fn same_name(&self, path: &str) -> bool {
        let path = Path::new(path);
        filename(path).is_ok_and(|name| name.eq_ignore_ascii_case(&self.name))
    }

    fn same_contents<'a>(
        &self,
        path: &'a str,
        item: &Item,
        digests: &mut AssetDigests<'a>,
    ) -> bool {
        let Some(current) = digests
            .entry(path)
            .or_insert_with(|| digest(Path::new(path)).ok())
        else {
            return false;
        };
        *current == self.sha256 || item.outfit_replacements.get(&self.sha256) == Some(current)
    }

    fn resolve_alternate(&self, item: &Item) -> Result<usize> {
        self.find_asset(
            &item.alternates,
            None,
            |_| true,
            item,
            &mut AssetDigests::new(),
        )?
        .with_context(|| format!("Missing asset {}", self.name))
    }

    fn find_asset<'a>(
        &self,
        paths: &'a [String],
        hint: Option<usize>,
        eligible: impl Fn(usize) -> bool,
        item: &Item,
        digests: &mut AssetDigests<'a>,
    ) -> Result<Option<usize>> {
        for named in [true, false] {
            let mut matches = paths.iter().enumerate().filter(|(i, path)| {
                eligible(*i)
                    && self.same_name(path) == named
                    && self.same_contents(path, item, digests)
            });
            if let Some((index, _)) = matches.next() {
                if matches.next().is_none() {
                    return Ok(Some(index));
                }
                if named
                    && let Some(saved) = hint
                    && eligible(saved)
                    && let Some(path) = paths.get(saved)
                    && self.same_name(path)
                    && self.same_contents(path, item, digests)
                {
                    return Ok(Some(saved));
                }
                anyhow::bail!("Ambiguous asset {}", self.name);
            }
        }
        Ok(None)
    }
}

impl Piece {
    fn gap_label(&self) -> String {
        let texture = self
            .texture
            .as_ref()
            .map_or(String::new(), |asset| format!(" · {}", asset.name));
        format!(
            "{} {} {} · {}{}",
            self.gender, self.slot, self.index, self.model.name, texture
        )
    }

    fn capture(items: &[Item], index: usize, texture: usize) -> Result<Self> {
        let item = items
            .get(index)
            .context("Outfit item is no longer in the project")?;
        let variation = (!item.textures.is_empty()).then_some(texture);
        ensure!(
            !item.reserved_drawable && !item.reserved_textures.contains(&texture),
            "Choose a filled outfit slot"
        );
        let texture = if item.textures.is_empty() {
            None
        } else {
            Some(Asset::capture(
                item.textures
                    .get(texture)
                    .context("Missing texture variation")?,
            )?)
        };
        Ok(Self {
            hidden: false,
            collection: Some(item.collection.clone()),
            variation,
            model: Asset::capture(&item.model)?,
            source_group: item.source_group.clone(),
            gender: item.gender.clone(),
            slot: item.slot.clone(),
            index: item.index,
            suffix: item.suffix.clone(),
            texture,
        })
    }

    fn resolve(&self, items: &[Item]) -> Result<(usize, usize)> {
        self.resolve_cached(
            &mut OutfitRows::new(items),
            &mut AssetDigests::new(),
            |_| {},
        )
    }

    fn resolve_cached<'a>(
        &self,
        rows: &mut OutfitRows<'a>,
        digests: &mut AssetDigests<'a>,
        mut on_saved_slot: impl FnMut(usize),
    ) -> Result<(usize, usize)> {
        let mut best = None;
        let mut ambiguous = false;
        let items = rows.items;
        for index in rows.candidates(self) {
            let item = &items[index];
            // Male and female garments can share both filenames and bytes.
            // Never let the filename fallback substitute the other gender.
            if self.gender != item.gender {
                continue;
            }
            let same_slot =
                self.slot == item.slot && self.index == item.index && self.suffix == item.suffix;
            let same_collection = self
                .collection
                .as_ref()
                .is_none_or(|c| c == &item.collection);
            // A reserved original is a gap even when another collection shares
            // its model and dictionary. Never silently equip that other row.
            if same_slot && same_collection && self.collection.is_some() {
                on_saved_slot(index);
                ensure!(
                    !item.reserved_drawable
                        && !self
                            .variation
                            .is_some_and(|i| item.reserved_textures.contains(&i)),
                    "Reserved outfit slot {}",
                    self.model.name
                );
            }
            if item.reserved_drawable {
                continue;
            }
            let named = self.model.same_name(&item.model);
            // A renamed model is eligible only at the same logical slot.
            // Never hash an entire wardrobe to recover one renamed file.
            if !(named || same_slot && same_collection)
                || !self.model.same_contents(&item.model, item, digests)
            {
                continue;
            }
            // A missing texture permits fallback. An ambiguous match still
            // competes at this row's rank so a weaker match cannot replace it.
            let texture = match &self.texture {
                Some(asset) => match asset.find_asset(
                    &item.textures,
                    self.variation,
                    |i| !item.reserved_textures.contains(&i),
                    item,
                    digests,
                ) {
                    Ok(Some(i)) => Some(i),
                    Ok(None) => continue,
                    Err(_) => None,
                },
                None if item.textures.is_empty() => Some(0),
                None => continue,
            };
            let score = (
                same_collection,
                same_slot,
                named,
                self.source_group == item.source_group,
            );
            match best {
                Some((_, previous)) if score < previous => (),
                Some((_, previous)) if score == previous => ambiguous = true,
                _ => {
                    best = Some(((index, texture), score));
                    ambiguous = false;
                }
            }
        }
        let (resolved, _) = best.with_context(|| {
            format!(
                "Missing outfit item or texture variation for {}",
                self.model.name
            )
        })?;
        ensure!(!ambiguous, "Ambiguous outfit item {}", self.model.name);
        let (index, texture) = resolved;
        let texture =
            texture.with_context(|| format!("Ambiguous outfit texture for {}", self.model.name))?;
        Ok((index, texture))
    }
}

pub(crate) fn validate_camera(camera: [f32; 3], pan: [f32; 2]) -> Result<()> {
    ensure!(
        pan.iter().all(|v| v.abs() <= 4.)
            && camera.iter().all(|value| value.is_finite())
            && (0.1..=8.).contains(&camera[2]),
        "Invalid outfit camera"
    );
    Ok(())
}

pub(crate) fn body_extension(path: &Path) -> Result<&'static str> {
    let extension = path.extension().context("Missing body mesh extension")?;
    if extension.eq_ignore_ascii_case("ydd") {
        Ok("ydd")
    } else if extension.eq_ignore_ascii_case("obj") {
        Ok("obj")
    } else {
        anyhow::bail!("Unsupported body mesh extension")
    }
}

pub(crate) fn texture_extension(path: &Path) -> Result<String> {
    let extension = path
        .extension()
        .and_then(|s| s.to_str())
        .context("Missing body texture extension")?
        .to_ascii_lowercase();
    ensure!(
        ["ytd", "png", "dds", "jpg", "jpeg"].contains(&extension.as_str()),
        "Unsupported body texture extension"
    );
    Ok(extension)
}

fn validate_body_choices<T>(
    count: usize,
    textures: &BTreeMap<usize, Vec<T>>,
    choices: &BTreeMap<usize, usize>,
) -> Result<()> {
    ensure!(
        textures
            .iter()
            .all(|(&i, paths)| i < count && paths.len() <= 1024),
        "Invalid body texture index or count"
    );
    ensure!(
        choices
            .iter()
            .all(|(&i, &choice)| i < count
                && textures.get(&i).is_some_and(|paths| choice < paths.len())),
        "Invalid body texture choice"
    );
    Ok(())
}

pub fn save(path: &Path, items: &[Item], state: &Scene) -> Result<()> {
    write_preset(path, items, state, true)
}

pub(crate) fn save_new(path: &Path, items: &[Item], state: &Scene) -> Result<()> {
    write_preset(path, items, state, false)
}

fn write_preset(path: &Path, items: &[Item], state: &Scene, replace: bool) -> Result<()> {
    ensure!(
        path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("voutfit")),
        "Choose a .voutfit filename to export this outfit."
    );
    let temporary = stage_preset(path, items, state)?;
    if !state.base.is_empty() || replace {
        let loaded = load(temporary.path(), items)?;
        loaded.validate_inactive_bodies()?;
        crate::tools::State::compose_outfit(items, loaded)?;
    }
    if replace {
        temporary.persist(path)?;
    } else {
        crate::progress::begin_commit()?;
        temporary.persist_noclobber(path)?;
    }
    Ok(())
}

impl Loaded {
    pub(crate) fn validate_inactive_bodies(&self) -> Result<()> {
        for &index in &self.scene.hidden_bodies {
            crate::preview::Preview::load(&self.scene.base[index], None)
                .with_context(|| format!("Hidden body mesh {}", index + 1))?;
        }
        for (&index, textures) in &self.scene.body_textures {
            let selected = self.scene.body_choices.get(&index).copied().unwrap_or(0);
            for (n, texture) in textures.iter().enumerate() {
                if n != selected || self.scene.hidden_bodies.contains(&index) {
                    crate::preview::Preview::load_body_texture(texture)
                        .with_context(|| format!("Body {} texture {}", index + 1, n + 1))?;
                }
            }
        }
        Ok(())
    }
}

fn stage_preset(path: &Path, items: &[Item], state: &Scene) -> Result<NamedTempFile> {
    validate_camera(state.camera, state.pan)?;
    ensure!(
        state
            .hidden_layers
            .iter()
            .all(|&i| i < items.len() && state.selected.contains(&i) && i != state.index),
        "Invalid hidden garment layer"
    );
    ensure!(state.base.len() <= MAX_BODIES, "Too many body meshes");
    ensure!(
        state.hidden_bodies.iter().all(|&i| i < state.base.len()),
        "Invalid body mesh index"
    );
    validate_body_choices(state.base.len(), &state.body_textures, &state.body_choices)?;
    let mut body_textures = BTreeMap::new();
    for (&index, paths) in &state.body_textures {
        let mut names = Vec::new();
        for (variation, path) in paths.iter().enumerate() {
            ensure!(
                crate::package::safe_component(filename(path)?),
                "Unsafe body texture filename"
            );
            names.push(format!(
                "texture-{index}-{variation}.{}",
                texture_extension(path)?
            ));
        }
        body_textures.insert(index, names);
    }
    let active = Piece::capture(items, state.index, state.texture)?;
    let marked = state
        .selected
        .iter()
        .map(|&index| {
            let texture = if index == state.index {
                state.texture
            } else {
                state.variations.get(&index).copied().unwrap_or(0)
            };
            let mut piece = Piece::capture(items, index, texture)?;
            piece.hidden = state.hidden_layers.contains(&index);
            Ok(piece)
        })
        .collect::<Result<_>>()?;
    let alternate = state
        .alt
        .checked_sub(1)
        .map(|index| {
            Asset::capture(
                items[state.index]
                    .alternates
                    .get(index)
                    .context("Missing alternate mesh")?,
            )
        })
        .transpose()?;
    let mut bodies = Vec::with_capacity(state.base.len());
    let mut body_names = Vec::with_capacity(state.base.len());
    for (index, path) in state.base.iter().enumerate() {
        let name = filename(path)?;
        ensure!(
            crate::package::safe_component(name),
            "Unsafe body mesh filename"
        );
        bodies.push(format!("body-{index}.{}", body_extension(path)?));
        body_names.push(name.to_owned());
    }
    let manifest = Manifest {
        appearance: state.appearance.clone(),
        version: VERSION,
        entry: state.entry,
        lod: state.lod,
        active,
        marked,
        alternate,
        bodies,
        body_textures,
        body_choices: state.body_choices.clone(),
        body_names: Some(body_names),
        hidden_bodies: state.hidden_bodies.clone(),
        camera: state.camera,
        pan: state.pan,
        wire: state.wire,
        heel: state.heel,
        hair: state.hair,
        tint: state.tint,
    };
    let bytes = serde_json::to_vec_pretty(&manifest)?;
    ensure!(
        bytes.len() as u64 <= MAX_MANIFEST,
        "Outfit manifest too large"
    );

    let path = std::path::absolute(path)?;
    let mut temporary = NamedTempFile::new_in(path.parent().context("Missing output directory")?)?;
    let mut archive = ZipWriter::new(temporary.as_file_mut());
    let options = SimpleFileOptions::default();
    archive.start_file("outfit.json", options)?;
    io::Write::write_all(&mut archive, &bytes)?;
    let mut remaining = MAX_BODY_TOTAL;
    for (source, name) in state.base.iter().zip(&manifest.bodies) {
        archive.start_file(name, options)?;
        let limit = MAX_BODY.min(remaining);
        let size = crate::progress::copy(File::open(source)?.take(limit + 1), &mut archive)?;
        ensure!(size <= limit, "Outfit body meshes too large");
        remaining -= size;
    }
    for (&index, paths) in &state.body_textures {
        for (source, name) in paths.iter().zip(&manifest.body_textures[&index]) {
            archive.start_file(name, options)?;
            let limit = MAX_BODY.min(remaining);
            let size = crate::progress::copy(File::open(source)?.take(limit + 1), &mut archive)?;
            ensure!(size <= limit, "Outfit body assets too large");
            remaining -= size;
        }
    }
    archive.finish()?;
    temporary.as_file().sync_all()?;
    Ok(temporary)
}

fn read_manifest(archive: &mut ZipArchive<File>) -> Result<(Manifest, Vec<u8>)> {
    let mut bytes = Vec::new();
    archive
        .by_name("outfit.json")?
        .take(MAX_MANIFEST + 1)
        .read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() as u64 <= MAX_MANIFEST,
        "Outfit manifest too large"
    );
    let manifest: Manifest = serde_json::from_slice(&bytes)?;
    ensure!(
        manifest.version == VERSION,
        "Unsupported outfit preset version"
    );
    Ok((manifest, bytes))
}

// Portable projects can contain looks awaiting garment repair. Validate their
// embedded files without requiring the missing project pieces to resolve.
pub(crate) fn validate_archive(path: &Path) -> Result<()> {
    let mut archive = ZipArchive::new(File::open(path)?)?;
    let (manifest, _) = read_manifest(&mut archive)?;
    validate_camera(manifest.camera, manifest.pan)?;
    ensure!(manifest.bodies.len() <= MAX_BODIES, "Too many body meshes");
    validate_body_choices(
        manifest.bodies.len(),
        &manifest.body_textures,
        &manifest.body_choices,
    )?;
    let mut remaining = MAX_BODY_TOTAL;
    let mut expected = 1;
    let mut check = |name: &str, generated: String| -> Result<()> {
        ensure!(name == generated, "Invalid outfit asset name");
        let file = archive.by_name(name)?;
        ensure!(
            !file.is_symlink() && file.is_file() && file.size() <= remaining.min(MAX_BODY),
            "Invalid outfit asset"
        );
        remaining -= file.size();
        expected += 1;
        Ok(())
    };
    for (index, name) in manifest.bodies.iter().enumerate() {
        let ext = body_extension(Path::new(name))?;
        check(name, format!("body-{index}.{ext}"))?;
    }
    for (index, names) in &manifest.body_textures {
        for (variation, name) in names.iter().enumerate() {
            let ext = texture_extension(Path::new(name))?;
            check(name, format!("texture-{index}-{variation}.{ext}"))?;
        }
    }
    ensure!(archive.len() == expected, "Unexpected outfit files");
    Ok(())
}

pub fn load(path: &Path, items: &[Item]) -> Result<Loaded> {
    load_preset(path, items, false).map(|(loaded, _)| loaded)
}

pub fn load_available(path: &Path, items: &[Item]) -> Result<(Loaded, Vec<String>)> {
    load_preset(path, items, true)
}

fn load_preset(path: &Path, items: &[Item], available_only: bool) -> Result<(Loaded, Vec<String>)> {
    let mut archive = ZipArchive::new(File::open(path)?)?;
    let (manifest, _) = read_manifest(&mut archive)?;
    validate_camera(manifest.camera, manifest.pan)?;
    ensure!(
        manifest
            .appearance
            .pinned_floor
            .is_none_or(|z| manifest.appearance.floor && z.is_finite()),
        "Pinned height requires a visible fitting floor"
    );
    ensure!(
        manifest.lod.is_none_or(|level| level < 4),
        "Invalid outfit detail level"
    );
    ensure!(
        !manifest.active.hidden,
        "Active garment layer cannot be hidden"
    );
    let mut gaps = Vec::new();
    let mut rows = OutfitRows::new(items);
    let mut digests = AssetDigests::new();
    let active = manifest
        .active
        .resolve_cached(&mut rows, &mut digests, |_| {})
        .and_then(|(index, texture)| {
            let alt = manifest
                .alternate
                .as_ref()
                .map(|asset| asset.resolve_alternate(&items[index]).map(|i| i + 1))
                .transpose()?
                .unwrap_or(0);
            Ok((index, texture, alt))
        });
    let active = match active {
        Ok(active) => Some(active),
        Err(_) if available_only => {
            gaps.push(manifest.active.gap_label());
            None
        }
        Err(error) => return Err(error),
    };
    let mut first_marked = None;
    let mut first_visible = None;
    let mut selected = BTreeSet::new();
    let mut hidden_layers = BTreeSet::new();
    let mut variations = BTreeMap::new();
    for piece in manifest.marked {
        if active.is_none() && piece == manifest.active {
            continue;
        }
        let (marked_index, variation) = match piece.resolve_cached(&mut rows, &mut digests, |_| {})
        {
            Ok(resolved) => resolved,
            Err(_) if available_only => {
                gaps.push(piece.gap_label());
                continue;
            }
            Err(error) => return Err(error),
        };
        first_marked.get_or_insert((marked_index, variation, 0));
        if !piece.hidden {
            first_visible.get_or_insert((marked_index, variation, 0));
        }
        ensure!(selected.insert(marked_index), "Duplicate outfit item");
        if let Some((index, texture, _)) = active
            && marked_index == index
        {
            ensure!(texture == variation, "Conflicting active variation");
            ensure!(!piece.hidden, "Active garment layer cannot be hidden");
        }
        if piece.hidden {
            hidden_layers.insert(marked_index);
        }
        variations.insert(marked_index, variation);
    }
    let (index, texture, alt) = active
        .or(first_visible)
        .or(first_marked)
        .context("No outfit garments are available")?;
    if active.is_none() {
        hidden_layers.remove(&index);
    }

    ensure!(manifest.bodies.len() <= MAX_BODIES, "Too many body meshes");
    // Older outfits only stored the generated ZIP entry names.
    let body_names = manifest.body_names.as_ref().unwrap_or(&manifest.bodies);
    ensure!(
        body_names.len() == manifest.bodies.len(),
        "Invalid body mesh filename count"
    );
    ensure!(
        manifest
            .hidden_bodies
            .iter()
            .all(|&i| i < manifest.bodies.len()),
        "Invalid body mesh index"
    );
    validate_body_choices(
        manifest.bodies.len(),
        &manifest.body_textures,
        &manifest.body_choices,
    )?;
    let mut body_textures = BTreeMap::new();
    let assets = (!manifest.bodies.is_empty())
        .then(tempfile::tempdir)
        .transpose()?;
    let mut base = Vec::with_capacity(manifest.bodies.len());
    if let Some(directory) = &assets {
        let mut remaining = MAX_BODY_TOTAL;
        for (index, name) in manifest.bodies.iter().enumerate() {
            let extension = body_extension(Path::new(name))?;
            ensure!(
                *name == format!("body-{index}.{extension}"),
                "Invalid body mesh name"
            );
            let source = archive.by_name(name)?;
            let limit = MAX_BODY.min(remaining);
            ensure!(source.size() <= limit, "Outfit body meshes too large");
            let basename = &body_names[index];
            ensure!(
                crate::package::safe_component(basename)
                    && body_extension(Path::new(basename))? == extension,
                "Invalid body mesh filename"
            );
            let folder = directory.path().join(index.to_string());
            std::fs::create_dir(&folder)?;
            let destination = folder.join(basename);
            let size = crate::progress::copy(
                &mut source.take(limit + 1),
                &mut File::create_new(&destination)?,
            )?;
            ensure!(size <= limit, "Outfit body meshes too large");
            remaining -= size;
            base.push(destination);
        }
        for (&index, names) in &manifest.body_textures {
            let mut paths = Vec::new();
            for (variation, name) in names.iter().enumerate() {
                let extension = texture_extension(Path::new(name))?;
                ensure!(
                    *name == format!("texture-{index}-{variation}.{extension}"),
                    "Invalid body texture name"
                );
                let source = archive.by_name(name)?;
                let limit = MAX_BODY.min(remaining);
                ensure!(source.size() <= limit, "Outfit body assets too large");
                let destination = directory.path().join(name);
                let size = crate::progress::copy(
                    &mut source.take(limit + 1),
                    &mut File::create_new(&destination)?,
                )?;
                ensure!(size <= limit, "Outfit body assets too large");
                remaining -= size;
                paths.push(destination);
            }
            body_textures.insert(index, paths);
        }
    }
    Ok((
        Loaded {
            scene: Scene {
                appearance: manifest.appearance,
                index,
                texture,
                selected,
                variations,
                base,
                body_textures,
                body_choices: manifest.body_choices,
                hidden_bodies: manifest.hidden_bodies,
                hidden_layers,
                camera: manifest.camera,
                pan: manifest.pan,
                wire: manifest.wire,
                heel: manifest.heel,
                hair: manifest.hair,
                tint: manifest.tint,
                alt,
                entry: active.map_or(0, |_| manifest.entry),
                lod: active.and(manifest.lod),
            },
            assets,
        },
        gaps,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::{self, Project};
    use std::fs;

    fn asset(root: &Path, name: &str) -> Result<String> {
        let path = root.join(name);
        fs::write(&path, name)?;
        Ok(path.to_str().unwrap().to_owned())
    }

    #[test]
    fn indexed_candidates_preserve_name_slot_and_reservation_order() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let original = Item {
            model: asset(dir.path(), "top.ydd")?,
            index: 123,
            ..Default::default()
        };
        let mut items = vec![Item::default(); 256];
        items[20] = original.clone();
        items[20].index = 12;
        items[35] = original.clone();
        items[50] = original.clone();
        items[50].model = "renamed.ydd".into();
        items[50].reserved_drawable = true;
        let mut piece = Piece::capture(&items, 35, 0)?;
        piece.model.name.make_ascii_uppercase();
        let mut rows = OutfitRows::new(&items);
        for _ in 0..7 {
            assert_eq!(rows.candidates(&piece).count(), items.len());
        }
        assert_eq!(rows.candidates(&piece).collect::<Vec<_>>(), [20, 35, 50]);
        let mut saved = Vec::new();
        let result = piece.resolve_cached(&mut rows, &mut AssetDigests::new(), |i| saved.push(i));
        assert!(result.is_err());
        assert_eq!(saved, [35, 50]);
        Ok(())
    }

    #[test]
    fn outfit_resolution_never_substitutes_an_identical_opposite_gender_asset() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let project = dir.path().join("project.vcloth");
        let preset = library::directory(&project)?.join("look.voutfit");
        let top = Item {
            model: asset(dir.path(), "top.ydd")?,
            textures: vec![asset(dir.path(), "top.ytd")?],
            gender: "female".into(),
            slot: "jbib".into(),
            ..Default::default()
        };
        let trousers = Item {
            model: asset(dir.path(), "trousers.ydd")?,
            gender: "female".into(),
            slot: "lowr".into(),
            ..Default::default()
        };
        let mut items = vec![top.clone(), trousers];
        save_new(
            &preset,
            &items,
            &Scene {
                index: 0,
                selected: [0, 1].into(),
                camera: [0., 0., 1.],
                ..Default::default()
            },
        )?;
        for missing in [0, 1] {
            items[missing].gender = "male".into();
            assert!(load(&preset, &items).is_err());
            let (partial, gaps) = load_available(&preset, &items)?;
            assert_eq!(partial.scene.index, 1 - missing);
            assert_eq!(gaps.len(), 1);
            assert_eq!(library::gaps(&project, "look", &items)?.len(), 1);
            for stable in [false, true] {
                assert_eq!(
                    library::protected_rows(&project, &items, stable)?,
                    [1 - missing].into()
                );
            }
            items[missing].gender = "female".into();
        }
        // Renumbered same-gender rows still resolve by filename and content.
        items[0].gender = "male".into();
        items.push(Item { index: 42, ..top });
        assert_eq!(load(&preset, &items)?.scene.index, 2);
        assert!(library::gaps(&project, "look", &items)?.is_empty());
        Ok(())
    }

    #[test]
    fn ambiguous_texture_must_not_switch_collections() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let blue = asset(dir.path(), "blue.ytd")?;
        let original = Item {
            model: asset(dir.path(), "top.ydd")?,
            collection: "original".into(),
            textures: vec![blue.clone()],
            ..Default::default()
        };
        let piece = Piece::capture(std::slice::from_ref(&original), 0, 0)?;
        let mut other = original.clone();
        other.collection = "other".into();
        let mut edited = original.clone();
        edited.textures = vec![asset(dir.path(), "red.ytd")?, blue.clone(), blue];
        for rows in [
            [edited.clone(), other.clone()],
            [other.clone(), edited.clone()],
        ] {
            assert!(piece.resolve(&rows).is_err());
        }
        edited.reserved_textures.insert(1);
        assert_eq!(piece.resolve(&[other, edited.clone()])?, (1, 2));
        edited.reserved_textures.clear();
        edited.collection = "other".into();
        assert_eq!(piece.resolve(&[edited, original])?, (1, 0));
        Ok(())
    }

    #[test]
    fn preset_resolves_duplicate_variations_and_collection_identity() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let texture = asset(dir.path(), "blue.ytd")?;
        let mut one = Item {
            model: asset(dir.path(), "top.ydd")?,
            collection: "one".into(),
            textures: vec![texture.clone(), texture],
            ..Default::default()
        };
        let piece = Piece::capture(std::slice::from_ref(&one), 0, 1)?;
        let mut two = one.clone();
        two.collection = "two".into();
        let mut reserved = one.clone();
        reserved.reserved_drawable = true;
        assert!(piece.resolve(&[two.clone(), reserved.clone()]).is_err());
        reserved.reserved_drawable = false;
        reserved.reserved_textures.insert(1);
        assert!(piece.resolve(&[reserved, two.clone()]).is_err());
        assert_eq!(piece.resolve(&[two, one.clone()])?, (1, 1));
        assert!(piece.resolve(&[one.clone(), one.clone()]).is_err());
        let new = dir.path().join("renamed.ydd");
        fs::rename(&one.model, &new)?;
        one.model = new.to_string_lossy().into_owned();
        assert_eq!(piece.resolve(std::slice::from_ref(&one))?, (0, 1));
        fs::write(new, "replacement")?;
        assert!(piece.resolve(&[one]).is_err());
        Ok(())
    }

    #[test]
    fn legacy_body_names_and_invalid_manifest_paths() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let items = [Item {
            model: asset(dir.path(), "top.ydd")?,
            ..Default::default()
        }];
        let path = dir.path().join("test.voutfit");
        let mut manifest = serde_json::json!({
            "version": 1, "active": Piece::capture(&items, 0, 0)?, "marked": [],
            "bodies": ["body-0.ydd"], "camera": [0.6, -0.4, 2.0],
            "wire": false, "heel": false, "hair": false, "tint": false
        });
        let write = |manifest: &serde_json::Value| -> Result<()> {
            let mut zip = ZipWriter::new(File::create(&path)?);
            zip.start_file("outfit.json", SimpleFileOptions::default())?;
            serde_json::to_writer(&mut zip, manifest)?;
            zip.start_file("body-0.ydd", SimpleFileOptions::default())?;
            io::Write::write_all(&mut zip, b"mesh")?;
            zip.finish()?;
            Ok(())
        };
        write(&manifest)?;
        let loaded = load(&path, &items)?;
        assert_eq!(filename(&loaded.scene.base[0])?, "body-0.ydd");
        assert_eq!(fs::read(&loaded.scene.base[0])?, b"mesh");
        assert!(!loaded.scene.appearance.reduce_clipping);
        for invalid in [
            "../bad.ydd",
            r"..\bad.ydd",
            "C:bad.ydd",
            "/bad.ydd",
            "AUX.ydd",
            "other.obj",
        ] {
            manifest["body_names"] = serde_json::json!([invalid]);
            write(&manifest)?;
            assert!(load(&path, &items).is_err(), "{invalid}");
        }
        manifest["body_names"] = serde_json::json!([]);
        write(&manifest)?;
        assert!(load(&path, &items).is_err());
        Ok(())
    }

    #[test]
    fn save_rejects_hidden_active_unmarked_and_missing_layers() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut items = Vec::new();
        for slot in ["jbib", "lowr", "feet"] {
            let model = dir.path().join(format!("{slot}.obj"));
            fs::write(&model, "v 0 0 0\nv 1 0 0\nv 0 0 1\nf 1 2 3\n")?;
            items.push(Item {
                model: model.display().to_string(),
                gender: "female".into(),
                slot: slot.into(),
                ..Default::default()
            });
        }
        let mut scene = Scene {
            index: 0,
            selected: [0, 1].into(),
            hidden_layers: [1].into(),
            camera: [0., 0., 1.],
            ..Default::default()
        };
        let preset = dir.path().join("look.voutfit");
        let source = Path::new(&items[0].model);
        let before = fs::read(source)?;
        assert!(save(source, &items, &scene).unwrap_err().to_string().contains(".voutfit"));
        assert_eq!(fs::read(source)?, before);
        save(&preset, &items, &scene)?;
        assert_eq!(load(&preset, &items)?.scene.hidden_layers, [1].into());
        let original = fs::read(&preset)?;
        for index in [0, 2, 3] {
            scene.hidden_layers = [index].into();
            let err = save(&preset, &items, &scene).unwrap_err();
            assert_eq!(err.to_string(), "Invalid hidden garment layer");
            assert_eq!(fs::read(&preset)?, original);
        }
        Ok(())
    }

    #[test]
    fn restores_outfit_after_project_reload_and_source_removal() -> Result<()> {
        let source = tempfile::tempdir()?;
        let destination = tempfile::tempdir()?;
        let item = |slot: &str| -> Result<Item> {
            Ok(Item {
                source_group: "test".into(),
                alternates: vec![asset(source.path(), &format!("{slot}_alt.ydd"))?],
                gender: "female".into(),
                slot: slot.into(),
                index: 1,
                model: asset(source.path(), &format!("{slot}.ydd"))?,
                textures: vec![
                    asset(source.path(), &format!("{slot}_a.ytd"))?,
                    asset(source.path(), &format!("{slot}_b.ytd"))?,
                ],
                suffix: "u".into(),
                ..Default::default()
            })
        };
        let project = Project {
            items: vec![item("jbib")?, item("lowr")?],
            ..Project::default()
        };
        let body = asset(source.path(), "base.obj")?;
        let second = source.path().join("other");
        fs::create_dir(&second)?;
        let other = second.join("base.obj");
        fs::write(&other, "second mesh")?;
        let scene = Scene {
            appearance: Appearance {
                lighting: crate::preview::lighting::Lighting {
                    skin_highlights: Default::default(),
                    preset: crate::preview::lighting::LightingPreset::Hour(17),
                    panorama: None,
                },
                render_mode: crate::preview::RenderMode::Normals,
                skeleton: true,
                flat_maps: true,
                highlight_missing: true,
                floor: true,
                pinned_floor: Some(-0.125),
                only_active: true,
                hide_default_ped: true,
                preview_rules: true,
                reduce_clipping: true,
                bulk_only: false,
            },
            index: 0,
            texture: 1,
            selected: [0, 1].into(),
            variations: [(1, 1)].into(),
            body_textures: [(
                0,
                vec![
                    asset(source.path(), "skin.png")?.into(),
                    asset(source.path(), "skin.ytd")?.into(),
                ],
            )]
            .into(),
            body_choices: [(0, 1)].into(),
            base: vec![body.into(), other],
            hidden_bodies: [0].into(),
            hidden_layers: [1].into(),
            camera: [0.6, -0.4, 2.],
            pan: [0.1, -0.4],
            wire: true,
            heel: true,
            hair: false,
            tint: true,
            alt: 1,
            entry: 2,
            lod: Some(1),
        };
        let preset = destination.path().join("look.voutfit");
        let project_path = destination.path().join("project.vcloth");
        // This archive-format fixture uses placeholder bytes for every mesh.
        stage_preset(&preset, &project.items, &scene)?.persist(&preset)?;
        let before = fs::read(&preset)?;
        let err = save(&preset, &project.items, &scene).unwrap_err();
        assert_eq!(err.to_string(), "Hidden body mesh 1");
        assert_eq!(before, fs::read(&preset)?);
        project::save(&project_path, &project)?;
        source.close()?;

        let mut project = project::open(&project_path)?;
        project.items.reverse();
        project.items[1].textures.reverse();
        let loaded = load(&preset, &project.items)?;
        assert_eq!(loaded.scene.hidden_layers, [0].into());
        assert_eq!(loaded.scene.index, 1);
        assert_eq!(loaded.scene.texture, 0);
        assert_eq!(loaded.scene.selected, [0, 1].into());
        assert_eq!(loaded.scene.variations, [(0, 1), (1, 0)].into());
        assert_eq!(loaded.scene.alt, 1);
        assert_eq!(loaded.scene.entry, 2);
        assert_eq!(loaded.scene.lod, Some(1));
        let appearance = &loaded.scene.appearance;
        assert!(appearance.highlight_missing && appearance.floor);
        assert_eq!(appearance.pinned_floor, Some(-0.125));
        assert!(
            appearance.skeleton
                && appearance.flat_maps
                && appearance.hide_default_ped
                && appearance.only_active
                && appearance.preview_rules
                && appearance.reduce_clipping
        );
        assert_eq!(
            appearance.lighting.preset,
            crate::preview::lighting::LightingPreset::Hour(17)
        );
        assert_eq!(appearance.render_mode, crate::preview::RenderMode::Normals);
        assert_eq!(loaded.scene.camera, scene.camera);
        assert_eq!(loaded.scene.pan, scene.pan);
        assert!(loaded.scene.wire && loaded.scene.heel && !loaded.scene.hair && loaded.scene.tint);
        assert_eq!(loaded.scene.hidden_bodies, scene.hidden_bodies);
        assert_eq!(loaded.scene.body_choices, scene.body_choices);
        assert_eq!(
            fs::read_to_string(&loaded.scene.body_textures[&0][0])?,
            "skin.png"
        );
        assert_eq!(
            fs::read_to_string(&loaded.scene.body_textures[&0][1])?,
            "skin.ytd"
        );
        assert_eq!(fs::read_to_string(&loaded.scene.base[0])?, "base.obj");
        assert_eq!(fs::read_to_string(&loaded.scene.base[1])?, "second mesh");
        assert_eq!(filename(&loaded.scene.base[0])?, "base.obj");
        assert_eq!(filename(&loaded.scene.base[1])?, "base.obj");
        assert_ne!(loaded.scene.base[0].parent(), loaded.scene.base[1].parent());

        project.items[0].textures.pop();
        assert!(load(&preset, &project.items).is_err());
        let (partial, gaps) = load_available(&preset, &project.items)?;
        assert_eq!(gaps.len(), 1);
        assert!(gaps[0].contains("lowr_b.ytd"));
        assert_eq!(partial.scene.index, 1);
        assert_eq!(partial.scene.texture, 0);
        assert_eq!(partial.scene.selected, [1].into());
        assert_eq!(partial.scene.alt, 1);

        project.items[0]
            .textures
            .push(asset(destination.path(), "lowr_b.ytd")?);
        let (promoted, gaps) = load_available(&preset, &project.items[..1])?;
        assert_eq!(gaps.len(), 1);
        assert!(gaps[0].contains("jbib_b.ytd"));
        assert_eq!(promoted.scene.index, 0);
        assert_eq!(promoted.scene.texture, 1);
        assert!(promoted.scene.hidden_layers.is_empty());
        assert_eq!(promoted.scene.alt, 0);
        assert_eq!(promoted.scene.entry, 0);
        assert_eq!(promoted.scene.lod, None);
        assert_eq!(promoted.scene.appearance.pinned_floor, Some(-0.125));
        assert_eq!(promoted.scene.body_choices, scene.body_choices);
        assert!(load_available(&preset, &[]).is_err());
        assert_eq!(before, fs::read(&preset)?);
        Ok(())
    }
}
