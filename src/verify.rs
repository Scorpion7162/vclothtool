use anyhow::{Context, Result, ensure};
use flate2::read::DeflateDecoder;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Read,
    path::Path,
};
use walkdir::WalkDir;

#[derive(Debug, Default)]
pub struct Report {
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
    pub collections: usize,
    pub assets: usize,
}

const ROOT: u32 = 0x16760659;
const COMPONENT: u32 = 0xd2e926f4;
const DRAWABLE: u32 = 0x5b7ef462;
const TEXTURE: u32 = 0x3dceca65;
const COMPONENT_INFO: u32 = 0x6f419fc9;
const PROP: u32 = 0x05a2b494;
const PROP_TEXTURE: u32 = 0x0f2ba572;
const ANCHOR: u32 = 0x815d6e03;

fn range(bytes: &[u8], offset: usize, len: usize) -> Result<&[u8]> {
    bytes
        .get(offset..offset.saturating_add(len))
        .context("META data is truncated")
}

fn u32_at(bytes: &[u8], offset: usize) -> Result<u32> {
    Ok(u32::from_le_bytes(range(bytes, offset, 4)?.try_into()?))
}

fn u16_at(bytes: &[u8], offset: usize) -> Result<usize> {
    Ok(u16::from_le_bytes(range(bytes, offset, 2)?.try_into()?) as usize)
}

fn address(bytes: &[u8], offset: usize) -> Result<usize> {
    let ptr = u32_at(bytes, offset)?;
    ensure!(
        ptr & 0xf0000000 == 0x50000000,
        "Invalid META address {ptr:#x}"
    );
    Ok((ptr & 0x0fffffff) as usize)
}

struct Meta<'a>(Vec<(u32, &'a [u8])>);

impl<'a> Meta<'a> {
    fn parse(bytes: &'a [u8]) -> Result<Self> {
        ensure!(range(bytes, 16, 4)? == b"0DRP", "Expected a META resource");
        let table = address(bytes, 48)?;
        let count = u16_at(bytes, 76)?;
        let mut blocks = Vec::with_capacity(count);
        for row in range(bytes, table, 16 * count)?.as_chunks::<16>().0 {
            let len = u32_at(row, 4)? as usize;
            let block = if len == 0 {
                &[]
            } else {
                range(bytes, address(row, 8)?, len)?
            };
            blocks.push((u32_at(row, 0)?, block));
        }
        Ok(Self(blocks))
    }

    fn rows(
        &self,
        parent: &[u8],
        offset: usize,
        kind: u32,
        stride: usize,
    ) -> Result<std::slice::ChunksExact<'a, u8>> {
        let count = u16_at(parent, offset + 8)?;
        ensure!(
            count == u16_at(parent, offset + 10)?,
            "META array counts differ"
        );
        if count == 0 {
            return Ok([].chunks_exact(stride));
        }
        let ptr = u32_at(parent, offset)?;
        let index = (ptr & 0xfff) as usize;
        ensure!(index > 0, "Invalid META block number");
        let &(actual, block) = self.0.get(index - 1).context("Missing META data block")?;
        ensure!(
            actual == kind,
            "Expected META block type {kind:#x}, found {actual:#x}"
        );
        Ok(range(block, (ptr >> 12) as usize, count * stride)?.chunks_exact(stride))
    }
}

pub(crate) struct Variation {
    pub(crate) behavior: crate::pack::Behavior,
    pub(crate) expression: Option<f32>,
    pub(crate) slot: usize,
    pub(crate) index: usize,
    skin: bool,
    alternates: usize,
    physics: bool,
    textures: Vec<usize>,
}

fn hash(name: &str) -> u32 {
    let mut value = 0u32;
    for byte in name.bytes() {
        value = value.wrapping_add(u32::from(byte));
        value = value.wrapping_add(value << 10);
        value ^= value >> 6;
    }
    value = value.wrapping_add(value << 3);
    value ^= value >> 11;
    value.wrapping_add(value << 15)
}

pub(crate) fn variations(path: &Path, dlc: &str) -> Result<Vec<Variation>> {
    const MAX_YMT: u64 = 32 * 1024 * 1024;
    let mut file = fs::File::open(path)?;
    let mut header = [0; 16];
    file.read_exact(&mut header)?;
    ensure!(
        &header[..4] == b"RSC7" && u32_at(&header, 4)? == 2,
        "Expected an RSC7 version 2 resource"
    );
    let mut bytes = Vec::new();
    DeflateDecoder::new(file)
        .take(MAX_YMT + 1)
        .read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() as u64 <= MAX_YMT,
        "Uncompressed META exceeds 32 MiB"
    );
    let meta = Meta::parse(&bytes)?;
    let root = meta
        .0
        .iter()
        .find(|(kind, _)| *kind == ROOT)
        .context("Missing CPedVariationInfo block")?
        .1;
    let root = range(root, 0, 112)?;
    // Some exporters keep display casing in XML but hash the stream name.
    let collection_hash = u32_at(root, 104)?;
    ensure!(
        collection_hash == hash(dlc) || collection_hash == hash(&dlc.to_ascii_lowercase()),
        "Collection hash differs from {dlc}"
    );
    let components: Vec<_> = meta.rows(root, 16, COMPONENT, 24)?.collect();
    let mut mapped = BTreeSet::new();
    let mut result = Vec::new();
    for (slot, &component) in root[4..16].iter().enumerate() {
        if component == 255 {
            continue;
        }
        let component = component as usize;
        ensure!(mapped.insert(component), "Duplicate component slot mapping");
        let record = components
            .get(component)
            .context("Component mapping is out of bounds")?;
        let mut total = 0;
        for (index, drawable) in meta.rows(record, 8, DRAWABLE, 48)?.enumerate() {
            let count = meta.rows(drawable, 8, TEXTURE, 3)?.len();
            total += count;
            result.push(Variation {
                behavior: Default::default(),
                expression: None,
                slot,
                index,
                skin: drawable[0] & 16 != 0,
                alternates: drawable[1] as usize,
                physics: drawable[24] != 0,
                textures: (0..count).collect(),
            });
        }
        ensure!(
            record[0] as usize == total % 256,
            "Component texture total differs for {}",
            crate::pack::SLOTS[slot]
        );
    }
    ensure!(
        mapped.len() == components.len(),
        "Unmapped component table rows"
    );
    let mut records = BTreeMap::new();
    for row in meta.rows(root, 48, COMPONENT_INFO, 48)? {
        ensure!(
            records
                .insert((row[44] as usize, row[45] as usize), row)
                .is_none(),
            "Duplicate component info record"
        );
    }
    ensure!(
        records.len() == result.len(),
        "Component info records differ from drawable table"
    );
    for v in &mut result {
        let row = records
            .get(&(v.slot, v.index))
            .context("Missing component info record")?;
        v.behavior = crate::pack::Behavior::from_ymt(
            u32_at(row, 0)?,
            Some(u32_at(row, 4)?),
            u32_at(row, 28)?,
            0,
        );
        if v.slot == 6 {
            v.expression = Some(f32::from_bits(u32_at(row, 24)?)).filter(|h| *h != 0.);
        }
    }
    let props = meta.rows(root, 72, PROP, 56)?;
    ensure!(
        root[64] as usize == props.len(),
        "Prop count differs from prop table"
    );
    let mut expected_anchors = BTreeMap::new();
    for row in props {
        let slot = row[50] as usize + 12;
        let index = row[51] as usize;
        ensure!(slot < crate::pack::SLOTS.len(), "Unknown prop slot {slot}");
        let textures: Vec<_> = meta
            .rows(row, 24, PROP_TEXTURE, 12)?
            .map(|tex| tex[8] as usize)
            .collect();
        ensure!(
            expected_anchors
                .insert((slot, index), textures.len())
                .is_none(),
            "Duplicate prop drawable"
        );
        result.push(Variation {
            behavior: crate::pack::Behavior::from_ymt(
                u32_at(row, 0)?,
                None,
                u32_at(row, 44)?,
                u32_at(row, 40)?,
            ),
            expression: if slot == 12 && u32_at(row, 4)? != 0 {
                Some(-f32::from_bits(u32_at(row, 4)?))
            } else {
                None
            },
            slot,
            index,
            skin: false,
            alternates: 0,
            physics: false,
            textures,
        });
    }
    let mut anchors = BTreeMap::new();
    for row in meta.rows(root, 88, ANCHOR, 24)? {
        let slot = row[16] as usize + 12;
        for (index, count) in meta.rows(row, 0, 17, 1)?.enumerate() {
            ensure!(
                anchors.insert((slot, index), count[0] as usize).is_none(),
                "Duplicate prop anchor"
            );
        }
    }
    ensure!(
        anchors == expected_anchors,
        "Prop anchors differ from prop table"
    );
    Ok(result)
}

fn require(
    files: &BTreeMap<String, std::path::PathBuf>,
    seen: &mut BTreeSet<String>,
    report: &mut Report,
    name: String,
) {
    if !seen.insert(name.clone()) {
        report
            .errors
            .push(format!("Duplicate metadata entry for {name}"));
    }
    if !files.contains_key(&name) {
        report.errors.push(format!("Missing streamed asset {name}"));
    }
}

fn verify_variations(
    files: &BTreeMap<String, std::path::PathBuf>,
    report: &mut Report,
    seen: &mut BTreeSet<String>,
    alternates: &mut BTreeSet<String>,
    ped: &str,
    dlc: &str,
    rows: Vec<Variation>,
) {
    for row in rows {
        let prop = row.slot >= 12;
        let prefix = if prop {
            format!("{ped}_p_{dlc}")
        } else {
            format!("{ped}_{dlc}")
        };
        let (suffix, texture_kind) = if prop {
            ("", "")
        } else if row.skin {
            ("_r", "_whi")
        } else {
            ("_u", "_uni")
        };
        let slot = crate::pack::SLOTS[row.slot];
        let index = row.index;
        let base = format!("{prefix}^{slot}_{index:03}{suffix}");
        require(files, seen, report, format!("{base}.ydd"));
        if row.physics {
            require(files, seen, report, format!("{base}.yld"));
        }
        // Props have no YMT alternate count. Only a matching streamed first
        // alternate can satisfy a first-person registration for this prop.
        if prop {
            let first = format!("{base}_1.ydd");
            if files.contains_key(&first) {
                alternates.insert(first);
            }
        }
        for alternate in 1..=row.alternates {
            let name = format!("{base}_{alternate}.ydd");
            alternates.insert(name.clone());
            require(files, seen, report, name);
        }
        for texture in row.textures.iter().copied() {
            if texture >= 26 {
                report
                    .errors
                    .push(format!("{base} has out-of-range texture index {texture}"));
                continue;
            }
            let letter = char::from(b'a' + texture as u8);
            let name = format!("{prefix}^{slot}_diff_{index:03}_{letter}{texture_kind}.ytd");
            if row.textures.len() == 1 && !files.contains_key(&name) {
                report.warnings.push(format!("{base} declares one texture slot and has no matching streamed dictionary ({name})"));
            } else {
                require(files, seen, report, name);
            }
        }
    }
}

fn xml_text<'a>(node: roxmltree::Node<'a, '_>, name: &str) -> &'a str {
    node.children()
        .find(|child| child.has_tag_name(name))
        .and_then(|child| child.text())
        .map(str::trim)
        .unwrap_or_default()
}

type ComponentCollections = BTreeMap<(String, String), BTreeMap<(u8, u8), (usize, bool)>>;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct AlternateReference<'a> {
    collection: &'a str,
    component: u8,
    index: u8,
}

fn xml_number(node: roxmltree::Node<'_, '_>, name: &str) -> Result<u8> {
    let mut fields = node.children().filter(|child| child.has_tag_name(name));
    let value = fields
        .next()
        .and_then(|field| field.attribute("value"))
        .with_context(|| format!("missing {name} value"))?;
    ensure!(fields.next().is_none(), "duplicate {name} field");
    value
        .parse()
        .with_context(|| format!("invalid {name} value {value}"))
}

fn alternate_reference<'a>(node: roxmltree::Node<'a, '_>) -> Result<AlternateReference<'a>> {
    let component = xml_number(node, "component")?;
    ensure!(component < 12, "invalid component {component}");
    let mut fields = node
        .children()
        .filter(|child| child.has_tag_name("dlcNameHash"));
    let collection = fields
        .next()
        .and_then(|field| field.text())
        .map(str::trim)
        .unwrap_or_default();
    ensure!(fields.next().is_none(), "duplicate dlcNameHash field");
    Ok(AlternateReference {
        collection,
        component,
        index: xml_number(node, "index")?,
    })
}

#[derive(Default)]
struct ConditionalRules {
    ids: std::collections::HashMap<(String, String, u8, u8), usize>,
    pairs: std::collections::HashMap<(usize, usize), u8>,
}

impl ConditionalRules {
    fn id(&mut self, ped: &str, reference: AlternateReference<'_>) -> usize {
        let next = self.ids.len();
        *self
            .ids
            .entry((
                ped.to_owned(),
                reference.collection.to_ascii_lowercase(),
                reference.component,
                reference.index,
            ))
            .or_insert(next)
    }
}

// Keep only one switch and its sources in the XML tree. The enclosing document
// is checked separately so malformed closing tags and missing sections still fail.
fn verify_conditions(
    file: &str,
    path: &Path,
    collections: &ComponentCollections,
    report: &mut Report,
    conditional_assets: &mut BTreeSet<String>,
    rules: &mut ConditionalRules,
) -> Result<()> {
    use quick_xml::{Reader, Writer, events::Event};
    let mut reader = Reader::from_reader(std::io::BufReader::new(fs::File::open(path)?));
    reader.config_mut().expand_empty_elements = true;
    let mut shell = Writer::new(Vec::new());
    let mut fragment = Writer::new(Vec::new());
    let mut buf = Vec::new();
    let mut depth = 0usize;
    let mut in_switches = false;
    let mut ped = String::new();
    let mut external = BTreeSet::new();
    loop {
        buf.clear();
        let event = reader.read_event_into(&mut buf)?;
        if matches!(event, Event::Eof) {
            break;
        }
        if let Event::Start(start) = &event {
            depth += 1;
            if depth == 4 && start.name().as_ref() == b"switches" {
                // Read the ped name using the same XML rules as the other metadata.
                let mut prefix = shell.get_ref().clone();
                prefix.extend_from_slice(b"</Item></peds></CAlternateVariations>");
                let doc = roxmltree::Document::parse(std::str::from_utf8(&prefix)?)?;
                let node = doc
                    .descendants()
                    .rfind(|n| n.has_tag_name("Item"))
                    .context("missing ped")?;
                ped = xml_text(node, "name").to_ascii_lowercase();
                ensure!(
                    matches!(ped.as_str(), "mp_f_freemode_01" | "mp_m_freemode_01"),
                    "invalid ped {ped}"
                );
                in_switches = true;
            }
        }
        let end = matches!(event, Event::End(_));
        if in_switches && depth >= 5 {
            fragment.write_event(event)?;
            if end && depth == 5 {
                crate::progress::checkpoint()?;
                let doc = roxmltree::Document::parse(std::str::from_utf8(fragment.get_ref())?)?;
                let switch = doc.root_element();
                ensure!(switch.has_tag_name("Item"), "invalid switch element");
                let result = (|| -> Result<()> {
                    let target = alternate_reference(switch).context("invalid switch target")?;
                    let alternate = xml_number(switch, "alt")?;
                    ensure!(alternate > 0, "invalid alternate number 0");
                    let mut source_fields = switch
                        .children()
                        .filter(|child| child.has_tag_name("sourceAssets"));
                    let sources = source_fields.next().context("missing sourceAssets")?;
                    ensure!(
                        source_fields.next().is_none(),
                        "duplicate sourceAssets field"
                    );
                    let mut sources = sources
                        .children()
                        .filter(|child| child.has_tag_name("Item"))
                        .peekable();
                    ensure!(sources.peek().is_some(), "switch has no source assets");
                    let mut local =
                        |reference: AlternateReference<'_>| -> Result<Option<(usize, bool)>> {
                            let collection = reference.collection.to_ascii_lowercase();
                            if let Some(rows) =
                                collections.get(&(ped.to_owned(), collection.clone()))
                            {
                                let row = rows.get(&(reference.component, reference.index)).with_context(|| format!(
                            "{ped} collection {collection} has no component {} drawable {}",
                            reference.component, reference.index
                        ))?;
                                Ok(Some(*row))
                            } else {
                                external.insert((ped.to_owned(), collection));
                                Ok(None)
                            }
                        };
                    let local_target = local(target)?;
                    if let Some((count, skin)) = local_target {
                        ensure!(
                            usize::from(alternate) <= count,
                            "target {target:?} does not define alternate {alternate}"
                        );
                        let slot = crate::pack::SLOTS[usize::from(target.component)];
                        let index = target.index;
                        let collection = target.collection.to_ascii_lowercase();
                        let suffix = if skin { 'r' } else { 'u' };
                        conditional_assets.insert(format!(
                            "{ped}_{collection}^{slot}_{index:03}_{suffix}_{alternate}.ydd"
                        ));
                    }
                    let target_id = rules.id(&ped, target);
                    for source in sources {
                        let source =
                            alternate_reference(source).context("invalid switch source")?;
                        let local_source = local(source)?;
                        ensure!(
                            local_target.is_none()
                                || local_source.is_none()
                                || source.component != target.component,
                            "local switch source and target use the same component {}",
                            source.component
                        );
                        let key = (target_id, rules.id(&ped, source));
                        if let Some(previous) = rules.pairs.insert(key, alternate) {
                            ensure!(
                                previous != alternate,
                                "duplicate switch source {source:?} for {target:?}"
                            );
                            anyhow::bail!(
                                "conflicting alternates {previous} and {alternate} for switch source {source:?} and target {target:?}"
                            );
                        }
                    }
                    Ok(())
                })();
                if let Err(error) = result {
                    report.errors.push(format!("{file}: {error:#}"));
                }
                fragment.get_mut().clear();
            }
        } else if !in_switches || !matches!(event, Event::Text(_)) {
            shell.write_event(event)?;
        }
        if end {
            if depth == 4 {
                in_switches = false;
            }
            depth = depth.checked_sub(1).context("unexpected closing tag")?;
        }
    }
    let document = roxmltree::Document::parse(std::str::from_utf8(shell.get_ref())?)?;
    let node = document.root_element();
    let peds = node
        .children()
        .find(|child| child.has_tag_name("peds"))
        .filter(|_| node.has_tag_name("CAlternateVariations"))
        .context("expected CAlternateVariations/peds")?;
    for ped in peds.children().filter(|child| child.has_tag_name("Item")) {
        ensure!(
            ped.children().any(|child| child.has_tag_name("switches")),
            "missing switches"
        );
    }
    for (ped, collection) in external {
        let collection = if collection.is_empty() {
            "base game"
        } else {
            &collection
        };
        report.warnings.push(format!(
            "{file}: {ped} collection {collection} is external to this resource"
        ));
    }
    Ok(())
}

type PropCounts = BTreeMap<(String, String, usize, usize), usize>;

#[derive(Default)]
struct MaskIndex<'a> {
    declared: BTreeMap<u32, Vec<&'a Path>>,
    textures: BTreeMap<u32, Vec<&'a Path>>,
    checked: BTreeSet<String>,
}

impl MaskIndex<'_> {
    fn verify(
        &mut self,
        model: String,
        files: &BTreeMap<String, std::path::PathBuf>,
    ) -> Result<()> {
        if self.checked.contains(&model) {
            return Ok(());
        }
        let drawable = format!("{model}.ydr");
        let archetype = format!("{model}.ytyp");
        let matches = self.declared.get(&crate::pack::hash(&model));
        // Stock and external model references need no local files.
        if matches.is_none() && !files.contains_key(&drawable) && !files.contains_key(&archetype) {
            return Ok(());
        }
        let Some([path]) = matches.map(Vec::as_slice) else {
            anyhow::bail!(
                "Missing or ambiguous DLC_ITYP_REQUEST archetype declaration for first-person mask {model}"
            );
        };
        let ydr = files
            .get(&drawable)
            .with_context(|| format!("Missing streamed first-person mask {drawable}"))?;
        let dictionary = crate::dlc::fps_mask_dictionary(path, &model)?;
        let mut resources = vec![ydr.as_path()];
        if dictionary != 0 {
            let Some([texture]) = self.textures.get(&dictionary).map(Vec::as_slice) else {
                anyhow::bail!(
                    "Missing or ambiguous texture dictionary {dictionary:#010x} for first-person mask {model}"
                );
            };
            resources.push(texture);
        }
        for file in resources {
            let mut header = [0; 16];
            fs::File::open(file)?
                .read_exact(&mut header)
                .with_context(|| format!("Truncated mask asset {}", file.display()))?;
            ensure!(
                &header[..4] == b"RSC7",
                "Expected RSC7 mask asset {}",
                file.display()
            );
        }
        self.checked.insert(model);
        Ok(())
    }
}

fn verify_tints(
    root: roxmltree::Node<'_, '_>,
    props: &PropCounts,
    collections: &ComponentCollections,
    files: &BTreeMap<String, std::path::PathBuf>,
    assets: &mut MaskIndex,
    report: &mut Report,
) -> Result<()> {
    ensure!(
        root.has_tag_name("FirstPersonAssetDataManager"),
        "Expected FirstPersonAssetDataManager"
    );
    let mut seen = BTreeSet::new();
    let mut masks = BTreeSet::new();
    let mut animated = BTreeSet::new();
    for objects in root.descendants().filter(|n| n.has_tag_name("objects")) {
        let ped = xml_text(
            objects.parent().context("Missing first person ped")?,
            "name",
        )
        .to_ascii_lowercase();
        for obj in objects.children().filter(|n| n.has_tag_name("Item")) {
            let mods = obj.children().find(|n| n.has_tag_name("timeCycleMods"));
            let model = xml_text(obj, "fpsPropModel");
            if !model.is_empty() {
                ensure!(
                    crate::pack::valid_first_person_mask_model(model),
                    "Invalid first-person mask model {model}"
                );
                let offset = obj
                    .children()
                    .find(|n| n.has_tag_name("fpsPropModelOffset"))
                    .context("Missing first-person mask offset")?;
                for axis in ["x", "y", "z"] {
                    let value = offset
                        .attribute(axis)
                        .with_context(|| format!("Missing first-person mask {axis} offset"))?
                        .parse::<f32>()?;
                    ensure!(
                        value.is_finite(),
                        "Non-finite first-person mask {axis} offset"
                    );
                }
                assets.verify(model.to_ascii_lowercase(), files)?;
            }
            let effects: Vec<_> = obj
                .children()
                .filter(|node| node.has_tag_name("putOnAnim") || node.has_tag_name("takeOffAnim"))
                .filter(|node| node.children().any(|c| c.is_element()))
                .collect();
            if !effects.is_empty() {
                crate::pack::recover::read_effects(&effects)
                    .context("Invalid first-person equip animation")?;
            }
            if mods.is_none() && model.is_empty() && effects.is_empty() {
                continue;
            }
            let slot = match xml_text(obj, "eAnchorPoint") {
                "ANCHOR_HEAD" => 12,
                "ANCHOR_EYES" => 13,
                "NUM_ANCHORS" => match xml_text(obj, "eCompType") {
                    "PV_COMP_BERD" => 1,
                    "PV_COMP_ACCS" => 8,
                    "PV_COMP_LOWR" => 4,
                    _ => continue,
                },
                _ => continue,
            };
            let index = xml_number(obj, "localIndex")? as usize;
            let dlc = xml_text(obj, "dlcHash").to_ascii_lowercase();
            if !collections.contains_key(&(ped.clone(), dlc.clone())) {
                report
                    .warnings
                    .push(format!("External first-person collection {ped}/{dlc}"));
                continue;
            }
            let key = (ped.clone(), dlc.clone(), slot, index);
            if !effects.is_empty() {
                ensure!(
                    animated.insert(key.clone()),
                    "Duplicate equip animation for {key:?}"
                );
            }
            let count = *props
                .get(&key)
                .with_context(|| format!("Unknown first-person prop {key:?}"))?;
            if !model.is_empty() {
                ensure!(
                    masks.insert(key.clone()),
                    "Duplicate first-person mask for {key:?}"
                );
            }
            for entry in mods
                .into_iter()
                .flat_map(|mods| mods.children())
                .filter(|n| n.has_tag_name("Item"))
            {
                let id = xml_number(entry, "textureId")? as usize;
                ensure!(id < count, "Texture {id} missing on {key:?}");
                ensure!(
                    seen.insert((key.clone(), id)),
                    "Duplicate first-person modifier for {key:?} texture {id}"
                );
                ensure!(
                    !xml_text(entry, "timeCycleMod").is_empty(),
                    "Missing timecycle modifier"
                );
                let intensity = entry
                    .children()
                    .find(|n| n.has_tag_name("intensity"))
                    .and_then(|n| n.attribute("value"))
                    .context("Missing intensity")?
                    .parse::<f32>()?;
                ensure!(
                    (0.1..=1.).contains(&intensity),
                    "Invalid timecycle intensity"
                );
            }
        }
    }
    Ok(())
}

mod layout;
pub(crate) use layout::migration_layout;

// Explicit resource verification also checks the compressed Legacy payload.
// Enhanced and third-party containers still get the structural checks below.
fn check_payload(name: &str, path: &Path) -> Result<Option<String>> {
    let mut file = fs::File::open(path)?;
    let size = file.metadata()?.len();
    ensure!(size > 0, "Empty streamed asset");
    if let Some((_, ext @ ("ydd" | "ytd"))) = name.rsplit_once('.') {
        ensure!(size >= 4, "Truncated .{ext} file header");
        let mut header = [0; 16];
        file.read_exact(&mut header[..4])?;
        if &header[..4] == b"RSC7" {
            file.read_exact(&mut header[4..]).context("Incomplete Legacy RSC7 header")?;
            crate::audit::check_legacy_kind(&header, ext)?;
            crate::audit::check_legacy_stream(file, &header).context("Invalid Legacy payload")?;
            return Ok(crate::audit::legacy_version_warning(&header));
        }
    }
    Ok(None)
}

#[test]
fn rejects_incomplete_legacy_streams() -> Result<()> {
    let file = tempfile::NamedTempFile::new()?;
    assert!(check_payload("test.ytd", file.path()).is_err());
    fs::write(file.path(), b"RSC")?;
    assert!(check_payload("test.ytd", file.path()).is_err());
    fs::write(file.path(), b"RSC7")?;
    assert!(check_payload("test.ydd", file.path()).is_err());
    for size in [511, 512, 513] {
        use std::io::Write;
        let mut header = [0; 16];
        header[..4].copy_from_slice(b"RSC7");
        header[4..8].copy_from_slice(&165u32.to_le_bytes());
        header[8..12].copy_from_slice(&(1u32 << 27).to_le_bytes());
        let mut encoder =
            flate2::write::DeflateEncoder::new(header.to_vec(), flate2::Compression::fast());
        encoder.write_all(&vec![0; size])?;
        fs::write(file.path(), encoder.finish()?)?;
        assert_eq!(check_payload("test.ydd", file.path()).is_ok(), size == 512);
        assert!(check_payload("test.ytd", file.path()).is_err());
        if size == 512 {
            let mut bytes = fs::read(file.path())?;
            bytes[4..8].copy_from_slice(&999u32.to_le_bytes());
            fs::write(file.path(), bytes)?;
            assert!(check_payload("test.ydd", file.path())?.unwrap().contains("RSC7 version 999"));
        }
    }
    Ok(())
}

pub fn verify_pack(root: &Path) -> Result<Report> {
    if root.join("fxmanifest.lua").try_exists()? || root.join("__resource.lua").try_exists()? {
        let mut report = verify_streams(root, None, None, true)?;
        if root.parent().is_some_and(|parent| {
            parent.join("INSTALL.md").is_file()
                || parent
                    .parent()
                    .is_some_and(|dir| dir.join("INSTALL.md").is_file())
        }) && root
            .file_name()
            .and_then(|s| s.to_str())
            .and_then(|s| s.rsplit_once("_assets_"))
            .is_some_and(|(_, tail)| tail.len() >= 2 && tail.bytes().all(|c| c.is_ascii_digit()))
            && report.collections == 0
            && crate::pack::read_manifest(root)?.1.trim() == crate::publish::split::MANIFEST.trim()
        {
            report.errors.push("This looks like an asset folder. Select the complete split export to verify its metadata.".into());
        }
        Ok(report)
    } else {
        layout::verify(root)
    }
}

pub(crate) fn verify_staged(
    root: &Path,
    archive: Option<&BTreeMap<String, std::path::PathBuf>>,
    inventory: Option<&std::cell::RefCell<Vec<crate::publish::split::Inventory>>>,
) -> Result<Report> {
    verify_streams(root, archive, inventory, false)
}

fn verify_streams(
    root: &Path,
    archive: Option<&BTreeMap<String, std::path::PathBuf>>,
    inventory: Option<&std::cell::RefCell<Vec<crate::publish::split::Inventory>>>,
    external: bool,
) -> Result<Report> {
    let mut sizes = inventory.map(|_| crate::publish::split::Inventory::default());
    let (_, manifest) = crate::pack::read_manifest(root)?;
    let stream = root.join("stream");
    ensure!(stream.is_dir(), "Missing resource stream directory");
    let mut report = Report::default();
    let mut files = BTreeMap::new();
    if let Some(archive) = archive {
        for (name, source) in archive {
            ensure!(
                files
                    .insert(name.to_ascii_lowercase(), source.clone())
                    .is_none(),
                "Duplicate streamed name {name}"
            );
            report.assets += 1;
        }
    }
    for entry in WalkDir::new(stream).sort_by_file_name() {
        crate::progress::checkpoint()?;
        let entry = entry?;
        if !entry.file_type().is_file() {
            continue;
        }
        if let Some(sizes) = &mut sizes {
            sizes.add(entry.path().strip_prefix(root)?, entry.metadata()?.len());
        }
        let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        if matches!(
            name.rsplit_once('.').map(|(_, ext)| ext),
            Some("ydd" | "ytd" | "yld" | "ymt" | "ydr" | "ytyp")
        ) {
            report.assets += 1;

            if external
                && archive.is_some_and(|files| !files.is_empty())
                && crate::publish::split::drawable_key(&name).is_some()
            {
                report
                    .errors
                    .push(format!("Drawable outside asset folders: {name}"));
            }
            if let Some(first) = files.insert(name.clone(), entry.path().to_owned()) {
                report.errors.push(format!(
                    "Duplicate streamed name {name} at {} and {}",
                    first.display(),
                    entry.path().display()
                ));
            }
        }
    }
    if external {
        for (name, path) in &files {
            crate::progress::checkpoint()?;
            match check_payload(name, path) {
                Ok(Some(warning)) => report.warnings.push(format!("{name}: {warning}")),
                Ok(None) => {}
                Err(error) => report.errors.push(format!("{name}: {error:#}")),
            }
        }
    }
    let mut seen = BTreeSet::new();
    let mut makeup = 0usize;
    if let (Some(inventory), Some(sizes)) = (inventory, sizes) {
        inventory.borrow_mut().push(sizes);
    }
    for (name, path) in &files {
        if name.starts_with("mp_fm_faov_") {
            match crate::extras::validate_makeup_file(name, path) {
                Ok(()) => {
                    seen.insert(name.clone());
                    makeup += 1;
                }
                Err(error) => report.errors.push(format!("{name}: {error:#}")),
            }
        }
    }
    let mut collection_alternates = BTreeSet::new();
    let mut registered_alternates = BTreeSet::new();
    let mut first_person_targets = BTreeSet::new();
    let mut registered = BTreeSet::new();
    let mut component_collections = ComponentCollections::new();
    let mut conditions = Vec::new();
    let mut effects = Vec::new();
    let mut prop_counts = PropCounts::new();
    let mut archetypes = BTreeSet::new();
    let mut tattoos = BTreeSet::new();
    let mut shop = vec![];
    let mut dictionaries = BTreeMap::new();
    let mut registrations = Vec::new();
    if crate::pack::parse_manifest(&manifest, true, |kind, file| {
        registrations.push((kind, file))
    })
    .is_err()
    {
        // Keep best-effort checks for mixed resources outside the static clothing grammar.
        registrations.clear();
        for line in manifest
            .lines()
            .map(str::trim)
            .filter(|line| line.starts_with("data_file"))
        {
            let values: Vec<_> = line.split(['\'', '"']).skip(1).step_by(2).collect();
            if let [kind, file] = values.as_slice() {
                registrations.push((*kind, *file));
            }
        }
    }
    registrations.retain(|(kind, _)| {
        matches!(
            *kind,
            "SHOP_PED_APPAREL_META_FILE"
                | "PED_FIRST_PERSON_ALTERNATE_DATA"
                | "PED_FIRST_PERSON_ASSET_DATA"
                | "TATTOO_SHOP_DLC_FILE"
                | "PED_OVERLAY_FILE"
                | "ALTERNATE_VARIATIONS_FILE"
                | "DLC_ITYP_REQUEST"
        )
    });
    let mut expanded = Vec::new();
    if registrations.iter().any(|(_, file)| file.contains('*')) {
        let groups = crate::pack::recover::match_files(root, &registrations, |_| {})?;
        for ((kind, pattern), paths) in registrations.iter().zip(groups) {
            if paths.is_empty() {
                report
                    .errors
                    .push(format!("Missing registered metadata {pattern}"));
            }
            for path in paths {
                expanded.push((
                    *kind,
                    path.strip_prefix(root)?
                        .to_string_lossy()
                        .replace('\\', "/"),
                ));
            }
        }
        registrations = expanded
            .iter()
            .map(|(kind, file)| (*kind, file.as_str()))
            .collect();
    }
    for (kind, file) in &registrations {
        let mut key = file.replace('\\', "/");
        if cfg!(windows) || *kind == "DLC_ITYP_REQUEST" {
            key.make_ascii_lowercase();
        }
        if !registered.insert(key) {
            report
                .errors
                .push(format!("Duplicate data_file registration for {file}"));
            continue;
        }
        let relative = Path::new(file);
        if relative
            .components()
            .any(|component| !matches!(component, std::path::Component::Normal(_)))
        {
            report
                .errors
                .push(format!("Invalid resource-relative metadata path {file}"));
            continue;
        }
        if *kind == "DLC_ITYP_REQUEST" {
            let name = relative
                .file_name()
                .map(|name| name.to_string_lossy().to_ascii_lowercase());
            let Some(name) = name.filter(|name| name.ends_with(".ytyp")) else {
                report.errors.push(format!(
                    "DLC_ITYP_REQUEST requires a streamed .ytyp archetype, found {file}"
                ));
                continue;
            };
            let registered = root.join(relative);
            if !registered.is_file() {
                report
                    .errors
                    .push(format!("Missing registered archetype file {file}"));
            } else if files.get(&name).is_some_and(|path| {
                matches!((path.canonicalize(), registered.canonicalize()), (Ok(a), Ok(b)) if a == b)
            }) {
                archetypes.insert(name);
            } else {
                report.errors.push(format!(
                    "Registered archetype is not the streamed file {file}"
                ));
            }
            continue;
        }
        if *kind == "ALTERNATE_VARIATIONS_FILE" {
            conditions.push((*file, root.join(relative)));
            continue;
        }
        let content = match fs::read_to_string(root.join(relative)) {
            Ok(content) => content,
            Err(error) => {
                report.errors.push(format!("{file}: {error}"));
                continue;
            }
        };
        if *kind == "PED_FIRST_PERSON_ASSET_DATA" {
            effects.push((*file, content));
            continue;
        }
        let document = match roxmltree::Document::parse(&content) {
            Ok(doc) => doc,
            Err(error) => {
                report.errors.push(format!("{file}: {error}"));
                continue;
            }
        };
        let node = document.root_element();
        if *kind == "PED_OVERLAY_FILE" {
            let collection = xml_text(node, "nameHash").to_ascii_lowercase();
            if !node.has_tag_name("PedDecorationCollection") || collection.is_empty() {
                report
                    .errors
                    .push(format!("{file}: missing overlay collection"));
                continue;
            }
            for item in node.descendants().filter(|n| {
                n.has_tag_name("Item") && n.parent().is_some_and(|p| p.has_tag_name("presets"))
            }) {
                let name = xml_text(item, "nameHash").to_ascii_lowercase();
                if name.is_empty() || !tattoos.insert((collection.clone(), name.clone())) {
                    report
                        .errors
                        .push(format!("{file}: duplicate or missing preset {name}"));
                }
                let txd = format!("{}.ytd", xml_text(item, "txdHash").to_ascii_lowercase());
                let texture = xml_text(item, "txtHash");
                if let Some(path) = files.get(&txd) {
                    seen.insert(txd.clone());
                    let names = dictionaries
                        .entry(txd.clone())
                        .or_insert_with(|| crate::texture::TextureEditor::entries(path));
                    match names {
                        Ok(names) => {
                            if let Err(e) = crate::tattoo::texture_entry(names, texture) {
                                report.errors.push(format!("{file}: {txd} · {e:#}"));
                            }
                        }
                        Err(e) => report.errors.push(format!("{file}: {txd} · {e:#}")),
                    }
                } else {
                    report.errors.push(format!("{file}: missing {txd}"))
                }
            }
            continue;
        }
        if *kind == "TATTOO_SHOP_DLC_FILE" {
            for item in node.descendants().filter(|n| n.has_tag_name("Item")) {
                shop.push((
                    xml_text(item, "collection").to_ascii_lowercase(),
                    xml_text(item, "preset").to_ascii_lowercase(),
                ));
            }
            continue;
        }
        if *kind == "PED_FIRST_PERSON_ALTERNATE_DATA" {
            if !node.has_tag_name("FirstPersonAlternateData") {
                report
                    .errors
                    .push(format!("{file}: expected FirstPersonAlternateData"));
                continue;
            }
            for item in node.descendants().filter(|item| item.has_tag_name("Item")) {
                let base = xml_text(item, "assetName")
                    .replace('/', "^")
                    .to_ascii_lowercase();
                let index = xml_number(item, "alternate").ok();
                let asset_fields = item
                    .children()
                    .filter(|field| field.has_tag_name("assetName"))
                    .count();
                match index.filter(|&index| index > 0 && !base.is_empty() && asset_fields == 1) {
                    Some(index) => {
                        if !first_person_targets.insert(base.clone()) {
                            report.errors.push(format!(
                                "{file}: multiple first-person alternates for {base}"
                            ));
                        }
                        let alternate = format!("{base}_{index}.ydd");
                        if !registered_alternates.insert(alternate.clone()) {
                            report
                                .errors
                                .push(format!("{file}: duplicate alternate {alternate}"));
                        }
                        for name in [format!("{base}.ydd"), alternate] {
                            if !files.contains_key(&name) {
                                report
                                    .errors
                                    .push(format!("{file}: missing streamed asset {name}"));
                            }
                        }
                    }
                    None => report
                        .errors
                        .push(format!("{file}: invalid alternate entry for {base}")),
                }
            }
            continue;
        }
        let ped = xml_text(node, "pedName");
        let dlc = xml_text(node, "dlcName");
        let full = xml_text(node, "fullDlcName");
        let character = match ped {
            "mp_m_freemode_01" => "SCR_CHAR_MULTIPLAYER",
            "mp_f_freemode_01" => "SCR_CHAR_MULTIPLAYER_F",
            _ => "",
        };
        if !node.has_tag_name("ShopPedApparel")
            || character.is_empty()
            || dlc.is_empty()
            || !full.eq_ignore_ascii_case(&format!("{ped}_{dlc}"))
            || xml_text(node, "eCharacter") != character
        {
            report
                .errors
                .push(format!("{file}: invalid ShopPedApparel identity"));
            continue;
        }
        let creature = xml_text(node, "creatureMetaData");
        if !creature.is_empty() {
            let name = format!("{creature}.ymt").to_ascii_lowercase();
            if let Some(path) = files.get(&name) {
                let mut magic = [0; 4];
                if fs::File::open(path)
                    .and_then(|mut file| file.read_exact(&mut magic))
                    .is_err()
                    || !matches!(&magic, b"RBF0" | b"RSC7")
                {
                    report
                        .errors
                        .push(format!("{name}: invalid creature metadata header"));
                }
            } else {
                report
                    .warnings
                    .push(format!("{file}: creature metadata {name} is absent"));
            }
        }
        let name = format!("{full}.ymt").to_ascii_lowercase();
        require(&files, &mut seen, &mut report, name.clone());
        if let Some(path) = files.get(&name) {
            match variations(path, dlc) {
                Ok(rows) => {
                    report.collections += 1;
                    for row in rows
                        .iter()
                        .filter(|r| matches!(r.slot, 1 | 4 | 8 | 12 | 13))
                    {
                        prop_counts.insert(
                            (
                                ped.to_owned(),
                                dlc.to_ascii_lowercase(),
                                row.slot,
                                row.index,
                            ),
                            row.textures.len(),
                        );
                    }
                    component_collections.insert(
                        (ped.to_owned(), dlc.to_ascii_lowercase()),
                        rows.iter()
                            .filter(|row| row.slot < 12 && row.index <= u8::MAX.into())
                            .map(|row| {
                                (
                                    (row.slot as u8, row.index as u8),
                                    (row.alternates, row.skin),
                                )
                            })
                            .collect(),
                    );
                    verify_variations(
                        &files,
                        &mut report,
                        &mut seen,
                        &mut collection_alternates,
                        ped,
                        &dlc.to_ascii_lowercase(),
                        rows,
                    );
                }
                Err(error) => report.errors.push(format!("{name}: {error}")),
            }
        }
    }
    let mut masks = MaskIndex::default();
    if !effects.is_empty() {
        for path in archetypes.iter().filter_map(|name| files.get(name)) {
            crate::progress::checkpoint()?;
            if let Ok(names) = crate::dlc::archetype_names(path) {
                for id in names {
                    masks.declared.entry(id).or_default().push(path);
                }
            }
        }
    }
    if !masks.declared.is_empty() {
        for (name, path) in &files {
            if let Some(stem) = name.strip_suffix(".ytd") {
                masks
                    .textures
                    .entry(crate::pack::hash(stem))
                    .or_default()
                    .push(path);
            }
        }
    }
    for (file, content) in effects {
        let result = roxmltree::Document::parse(&content)
            .map_err(anyhow::Error::from)
            .and_then(|doc| {
                verify_tints(
                    doc.root_element(),
                    &prop_counts,
                    &component_collections,
                    &files,
                    &mut masks,
                    &mut report,
                )
            });
        if let Err(err) = result {
            report.errors.push(format!("{file}: {err:#}"))
        }
    }
    for key in shop {
        if !tattoos.contains(&key) {
            report
                .errors
                .push(format!("Unknown tattoo shop reference {key:?}"))
        }
    }
    let mut conditional_assets = BTreeSet::new();
    let mut conditional_rules = ConditionalRules::default();
    for (file, path) in conditions {
        if let Err(error) = verify_conditions(
            file,
            &path,
            &component_collections,
            &mut report,
            &mut conditional_assets,
            &mut conditional_rules,
        ) {
            report.errors.push(format!("{file}: {error:#}"));
        }
    }
    for name in collection_alternates.difference(&registered_alternates) {
        if !conditional_assets.contains(name) {
            // Imported hairstyles may include spare fitting meshes. The YMT still
            // declares them and require() above still checks every model file.
            if name
                .split_once('^')
                .is_some_and(|(_, file)| file.starts_with("hair_"))
                && name
                    .strip_suffix(".ydd")
                    .and_then(|s| s.rsplit_once('_'))
                    .and_then(|(_, number)| number.parse::<u8>().ok())
                    .is_some_and(|n| n > 1)
                && files.contains_key(name)
            {
                report.warnings.push(format!(
                    "Inactive hair variant {name}. Assign a trigger in Outfit to use it."
                ));
            }
            // Alternates may intentionally have no first-person or conditional trigger.
        }
    }
    for name in registered_alternates.difference(&collection_alternates) {
        if seen.contains(
            name.rsplit_once('_')
                .map_or_else(String::new, |(base, _)| format!("{base}.ydd"))
                .as_str(),
        ) {
            report.errors.push(format!(
                "Registered first-person alternate is absent from collection YMT for {name}"
            ));
        }
    }
    seen.extend(registered_alternates);
    for name in files.keys().filter(|name| !seen.contains(*name)) {
        let freemode =
            name.starts_with("mp_f_freemode_01_") || name.starts_with("mp_m_freemode_01_");
        let replacement =
            name.starts_with("mp_f_freemode_01_p^") || name.starts_with("mp_m_freemode_01_p^");
        if freemode && name.ends_with(".ymt") {
            report.errors.push(format!(
                "Collection YMT has no ShopPedApparel registration {name}"
            ));
        } else if freemode && !replacement {
            report
                .warnings
                .push(format!("Unreferenced collection asset {name}"));
        }
    }
    if report.assets == 0 {
        report
            .errors
            .push("The stream directory contains no clothing assets".into());
    } else if report.collections == 0
        && tattoos.is_empty()
        && makeup == 0
        && report.errors.is_empty()
    {
        report.warnings.push("No add-on collection metadata found. Replacement files have no collection YMT to cross-check.".into());
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn archetype_registration_requires_a_unique_streamed_ytyp() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        fs::create_dir(root.join("stream"))?;
        fs::write(root.join("stream/visor.ytyp"), b"archetype")?;
        fs::write(root.join("stream/visor.ydd"), b"model")?;
        let manifest = root.join("fxmanifest.lua");
        let header = "fx_version 'cerulean'\ngame 'gta5'\n";
        let registration = "data_file 'DLC_ITYP_REQUEST' 'stream/visor.ytyp'";
        fs::write(&manifest, format!("{header}{registration}"))?;
        assert!(verify_pack(root)?.errors.is_empty());
        fs::write(
            &manifest,
            format!(
                "{header}{registration}\ndata_file 'DLC_ITYP_REQUEST' 'stream/VISOR.YTYP'\ndata_file 'DLC_ITYP_REQUEST' 'stream/visor.ydd'"
            ),
        )?;
        let report = verify_pack(root)?;
        assert!(
            report
                .errors
                .iter()
                .any(|e| e.contains("Duplicate data_file"))
        );
        assert!(
            report
                .errors
                .iter()
                .any(|e| e.contains("requires a streamed .ytyp"))
        );
        Ok(())
    }

    #[test]
    fn spare_hair_variants_survive_export_and_reimport_but_missing_models_fail() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let base = dir.path().join("base.ydd");
        fs::write(&base, b"hair")?;
        let item = crate::pack::Item {
            model: base.to_string_lossy().into_owned(),
            gender: "male".into(),
            slot: "hair".into(),
            suffix: "u".into(),
            alternates: vec![base.to_string_lossy().into_owned(); 3],
            ..Default::default()
        };
        let project = crate::project::Project {
            items: vec![item],
            addon: true,
            ..Default::default()
        };
        let findings = crate::audit::check(&project)?;
        assert_eq!(
            findings
                .iter()
                .filter(|f| !f.fatal && f.detail.contains("stay inactive"))
                .count(),
            2
        );
        let output = crate::pack::export(dir.path(), "spare", true, &project.items)?;
        let report = verify_pack(&output)?;
        assert!(report.errors.is_empty(), "{report:?}");
        assert_eq!(
            report
                .warnings
                .iter()
                .filter(|w| w.contains("Inactive hair variant"))
                .count(),
            2
        );
        let items = crate::pack::scan(&output, "male")?;
        assert_eq!(items[0].alternates.len(), 3);
        fs::remove_file(&items[0].alternates[1])?;
        let report = verify_pack(&output)?;
        assert!(report.errors.iter().any(|e| e.contains("hair_000_u_2.ydd")));
        Ok(())
    }
    #[test]
    fn automatic_first_person_prop_alternate_requires_the_matching_stream() -> Result<()> {
        let dir = tempfile::tempdir()?;
        for name in ["p_head_007.ydd", "p_head_007_1.ydd"] {
            fs::write(dir.path().join(name), name)?;
        }
        let items = crate::pack::scan(dir.path(), "male")?;
        assert_eq!(items[0].first_person_index(), 1);
        let output = crate::pack::export(dir.path(), "hats", true, &items)?;
        let report = verify_pack(&output)?;
        assert!(report.errors.is_empty(), "{report:?}");
        let meta = output.join("first_person_alternates_hats.meta");
        let xml = fs::read_to_string(&meta)?;
        assert!(xml.contains("mp_m_freemode_01_p_hats/p_head_000"));
        let stream = output.join("stream");
        fs::rename(
            stream.join("mp_m_freemode_01_p_hats^p_head_000_1.ydd"),
            stream.join("mp_m_freemode_01_p_hats^p_head_000_2.ydd"),
        )?;
        let errors = verify_pack(&output)?.errors;
        assert!(
            errors
                .iter()
                .any(|e| e.contains("missing streamed asset") && e.contains("p_head_000_1.ydd")),
            "{errors:?}"
        );
        fs::write(&meta, xml.replace("value=\"1\"", "value=\"2\""))?;
        let errors = verify_pack(&output)?.errors;
        assert!(
            errors
                .iter()
                .any(|e| e.contains("absent from collection YMT") && e.contains("p_head_000_2.ydd")),
            "{errors:?}"
        );
        Ok(())
    }

    #[test]
    fn first_person_selection_is_optional_and_registered_files_are_required() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let model = dir.path().join("base.ydd");
        fs::write(&model, b"model")?;
        for (name, selection) in [("disabled", Some(0)), ("selected", Some(2))] {
            let item = crate::pack::Item {
                model: model.to_string_lossy().into_owned(),
                gender: "male".into(),
                slot: "jbib".into(),
                suffix: "u".into(),
                alternates: vec![model.to_string_lossy().into_owned(); 3],
                first_person_alt: selection,
                ..Default::default()
            };
            let output = crate::pack::export(dir.path(), name, true, &[item])?;
            let report = verify_pack(&output)?;
            assert!(report.errors.is_empty(), "{report:?}");
            if selection == Some(2) {
                let manifest = fs::read_to_string(output.join("fxmanifest.lua"))?;
                let line = manifest
                    .lines()
                    .find(|line| line.contains("PED_FIRST_PERSON_ALTERNATE_DATA"))
                    .context("missing first-person registration")?;
                let values: Vec<_> = line.split(['\'', '"']).skip(1).step_by(2).collect();
                fs::remove_file(output.join(values[1]))?;
                assert!(!verify_pack(&output)?.errors.is_empty());
            }
        }
        Ok(())
    }

    #[test]
    fn verifies_a_ported_legacy_manifest() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let model = dir.path().join("drawable.ydd");
        let texture = dir.path().join("texture.ytd");
        fs::write(&model, b"model")?;
        fs::write(&texture, b"texture")?;
        let item = crate::pack::Item {
            model: model.to_string_lossy().into_owned(),
            gender: "female".into(),
            slot: "jbib".into(),
            textures: vec![texture.to_string_lossy().into_owned()],
            ..Default::default()
        };
        let source = crate::pack::export(dir.path(), "legacy", true, &[item])?;
        let modern = source.join("fxmanifest.lua");
        let manifest = fs::read_to_string(&modern)?.replace(
            "fx_version 'cerulean'",
            "resource_manifest_version '44febabe-d386-4d18-afbe-5e627f4af937'",
        );
        fs::write(source.join("__resource.lua"), manifest)?;
        fs::remove_file(modern)?;
        let output = crate::pack::port_resource(&source, dir.path(), "ported")?;
        let report = verify_pack(&output)?;
        assert_eq!(report.collections, 1);
        assert!(
            report.errors.is_empty() && report.warnings.is_empty(),
            "{report:?}"
        );
        let legacy = output.join("__resource.lua");
        let original = fs::read_to_string(&legacy)?;
        let glob = original.replace("mp_f_freemode_01_legacy.meta", "mp_f_*.meta");
        fs::write(&legacy, &glob)?;
        let report = verify_pack(&output)?;
        assert_eq!(report.collections, 1);
        assert!(report.errors.is_empty(), "{report:?}");
        fs::write(
            &legacy,
            format!(
                "{glob}\ndata_file 'SHOP_PED_APPAREL_META_FILE' 'mp_f_freemode_01_legacy.meta'"
            ),
        )?;
        assert!(
            verify_pack(&output)?
                .errors
                .iter()
                .any(|e| e.contains("Duplicate data_file"))
        );
        fs::write(&legacy, glob.replace("mp_f_*.meta", "missing/*.meta"))?;
        assert!(
            verify_pack(&output)?
                .errors
                .iter()
                .any(|e| e.contains("missing/*.meta"))
        );
        fs::write(&legacy, original)?;
        fs::remove_file(output.join("mp_f_freemode_01_legacy.meta"))?;
        let report = verify_pack(&output)?;
        assert!(
            report
                .errors
                .iter()
                .any(|error| error.contains("mp_f_freemode_01_legacy.meta"))
        );
        Ok(())
    }

    #[test]
    fn verify_conditional_switch_references() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let model = tmp.path().join("drawable.ydd");
        fs::write(&model, b"model")?;
        let item = |slot: &str| crate::pack::Item {
            gender: "female".into(),
            slot: slot.into(),
            model: model.to_string_lossy().into_owned(),
            ..Default::default()
        };
        let mut mask = item("berd");
        mask.set_hides_hair(true);
        let mut hair = item("hair");
        hair.alternates.push(hair.model.clone());
        let output = crate::pack::export(tmp.path(), "demo", true, &[mask, hair])?;
        let file = output.join("pedalternativevariations_demo.meta");
        let original = fs::read_to_string(&file)?;
        let manifest = output.join("fxmanifest.lua");
        let content = fs::read_to_string(&manifest)?;
        fs::write(
            &manifest,
            content
                .lines()
                .filter(|line| !line.contains("first_person_alternates"))
                .collect::<Vec<_>>()
                .join("\n"),
        )?;
        let report = verify_pack(&output)?;
        assert!(report.errors.is_empty(), "{report:?}");

        // Duplicate validation must span streamed switch fragments.
        let start = original.find("      <Item><dlcNameHash>").unwrap();
        let end = original.find("    </switches>").unwrap();
        let mut duplicate = original.clone();
        duplicate.insert_str(end, &original[start..end]);
        fs::write(&file, duplicate)?;
        assert!(
            verify_pack(&output)?
                .errors
                .iter()
                .any(|error| error.contains("duplicate switch source"))
        );

        for (original_field, invalid, expected) in [
            (
                r#"<component value="2"/>"#,
                r#"<component value="99"/>"#,
                "invalid component 99",
            ),
            (
                r#"<component value="1"/><index value="0"/>"#,
                r#"<component value="1"/><index value="17"/>"#,
                "no component 1 drawable 17",
            ),
            (
                r#"<index value="0"/><alt value="1"/>"#,
                r#"<index value="0"/><alt value="2"/>"#,
                "does not define alternate 2",
            ),
            (
                r#"<component value="2"/>"#,
                r#"<component value="2"/><component value="2"/>"#,
                "duplicate component field",
            ),
            (
                r#"<component value="1"/><index value="0"/>"#,
                r#"<component value="2"/><index value="0"/>"#,
                "same component 2",
            ),
            (
                "</sourceAssets>",
                "</sourceAssets><sourceAssets/>",
                "duplicate sourceAssets",
            ),
        ] {
            assert!(original.contains(original_field));
            fs::write(&file, original.replace(original_field, invalid))?;
            let report = verify_pack(&output)?;
            assert!(
                report.errors.iter().any(|error| error.contains(expected)),
                "{report:?}"
            );
        }
        Ok(())
    }

    #[test]
    fn mixed_case_collection_matches_streams_but_rejects_wrong_hash() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let model = tmp.path().join("shirt.ydd");
        let texture = tmp.path().join("shirt.ytd");
        fs::write(&model, b"sample model")?;
        fs::write(&texture, b"sample texture")?;
        let item = crate::pack::Item {
            gender: "female".into(),
            slot: "jbib".into(),
            model: model.to_string_lossy().into_owned(),
            textures: vec![texture.to_string_lossy().into_owned()],
            suffix: "u".into(),
            ..Default::default()
        };
        let output = crate::pack::export(tmp.path(), "wardrobe", true, &[item])?;
        let meta = output.join("mp_f_freemode_01_wardrobe.meta");
        let xml = fs::read_to_string(&meta)?.replace(
            "<dlcName>wardrobe</dlcName>",
            "<dlcName>WardRobe</dlcName>",
        );
        assert!(xml.contains("<dlcName>WardRobe</dlcName>"));
        for full in ["wardrobe", "WardRobe"] {
            fs::write(&meta, xml.replace("_wardrobe", &format!("_{full}")))?;
            let report = verify_pack(&output)?;
            assert_eq!(report.collections, 1, "{report:?}");
            assert!(
                report.errors.is_empty() && report.warnings.is_empty(),
                "{report:?}"
            );
        }
        let ymt = output.join("stream/mp_f_freemode_01_wardrobe.ymt");
        let error = variations(&ymt, "OtherCollection")
            .err()
            .context("Accepted unrelated hash")?;
        assert!(error.to_string().contains("Collection hash differs"));
        Ok(())
    }

    #[test]
    fn reject_missing_stream_and_damaged_metadata() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let source = tmp.path().join("shirt.ydd");
        let tex = tmp.path().join("red.ytd");
        fs::write(&source, b"sample model")?;
        fs::write(&tex, b"sample texture")?;
        let item = crate::pack::Item {
            gender: "female".into(),
            slot: "jbib".into(),
            model: source.to_string_lossy().into(),
            textures: vec![tex.to_string_lossy().into()],
            suffix: "u".into(),
            ..Default::default()
        };
        let output = crate::pack::export(tmp.path(), "demo", true, &[item])?;
        let report = verify_pack(&output)?;
        assert!(
            report.errors.is_empty() && report.warnings.is_empty(),
            "{report:?}"
        );
        assert_eq!(report.collections, 1);
        let base = output.join("stream/mp_f_freemode_01_demo^jbib_000_u.ydd");
        fs::remove_file(&base)?;
        let report = verify_pack(&output)?;
        assert!(report.errors.iter().any(|e| e.contains("jbib_000_u.ydd")));
        fs::write(&base, b"sample model")?;
        fs::write(output.join("stream/mp_f_freemode_01_demo.ymt"), b"bad")?;
        assert!(!verify_pack(&output)?.errors.is_empty());
        Ok(())
    }
}
