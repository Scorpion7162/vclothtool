use crate::{extras, texture::TextureEditor};
use anyhow::{Context, Result, ensure};
use std::{fs, path::Path};
mod companions;
mod dump;
pub(crate) use companions::{archive_metadata, recover_companions};

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum Output {
    XnQb,
    Illenium,
    Esx,
    Rcore,
    Menyoo,
}

pub const OUTPUTS: [(Output, &str); 5] = [
    (Output::XnQb, "xn / QB"),
    (Output::Illenium, "illenium"),
    (Output::Esx, "ESX"),
    (Output::Rcore, "rcore"),
    (Output::Menyoo, "Menyoo"),
];

#[derive(Debug, PartialEq, Eq, Clone, serde::Serialize, serde::Deserialize)]
#[serde(transparent)]
pub struct Outputs(pub std::collections::BTreeSet<Output>);

impl Default for Outputs {
    fn default() -> Self {
        Self(OUTPUTS.map(|(output, _)| output).into())
    }
}
impl Outputs {
    pub(crate) fn merge_formats(
        &mut self,
        previous: &mut [Design],
        added: &mut [Design],
        incoming: Self,
    ) {
        let listed = |d: &Design| !d.spec.badge && (d.spec.shop || d.spec.configs_only);
        if added.is_empty() {
            return;
        }
        if previous.is_empty() || (!previous.iter().any(listed) && added.iter().any(listed)) {
            *self = incoming;
        } else if added.iter().any(listed) && *self != incoming {
            // Freeze each source selection before widening the project filter.
            for (group, formats) in [(previous, &*self), (added, &incoming)] {
                for design in group.iter_mut().filter(|d| listed(d)) {
                    let selected = design
                        .spec
                        .companion_formats
                        .get_or_insert_with(|| formats.clone());
                    selected.0.retain(|f| formats.0.contains(f));
                }
            }
            self.0.extend(incoming.0);
        }
    }

    pub fn all(&self) -> bool {
        self.0.len() == OUTPUTS.len()
    }
    const FILES: [(&'static str, Output); 6] = [
        ("AllTattoos.json", Output::XnQb),
        ("illenium-tattoos.lua.txt", Output::Illenium),
        ("esx-tattooshop.lua.txt", Output::Esx),
        ("rcoreAddonTattoos_vcloth.json", Output::Rcore),
        ("rcore-tattooNames.lua.txt", Output::Rcore),
        ("PedDecalOverlays.xml", Output::Menyoo),
    ];
    fn includes(&self, file: &str) -> bool {
        Self::FILES
            .iter()
            .any(|(name, output)| *name == file && self.0.contains(output))
    }
    pub fn recover(root: &Path) -> Self {
        Self(
            Self::FILES
                .into_iter()
                .filter_map(|(file, output)| root.join(file).is_file().then_some(output))
                .collect(),
        )
    }
}
#[derive(Default)]
pub(crate) struct Recovered {
    pub designs: Vec<Design>,
    pub outputs: Outputs,
    pub dump: bool,
}

impl Recovered {
    pub fn finish_resource(&mut self, start: usize, root: &Path, warnings: &mut Vec<String>) {
        let (previous, added) = self.designs.split_at_mut(start);
        if added.is_empty() {
            return;
        }
        recover_companions(root, added, warnings);
        self.outputs
            .merge_formats(previous, added, Outputs::recover(root));
        self.dump |= recover_selected_dump(added, root, warnings, &[]);
    }
}

pub(crate) use dump::{recover_selected_dump, write_dump};

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum TattooZone {
    Head,
    Torso,
    LeftArm,
    RightArm,
    LeftLeg,
    RightLeg,
}

impl TattooZone {
    pub const ALL: [Self; 6] = [
        Self::Head,
        Self::Torso,
        Self::LeftArm,
        Self::RightArm,
        Self::LeftLeg,
        Self::RightLeg,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Head => "Head",
            Self::Torso => "Torso",
            Self::LeftArm => "Left arm",
            Self::RightArm => "Right arm",
            Self::LeftLeg => "Left leg",
            Self::RightLeg => "Right leg",
        }
    }

    pub(crate) fn game_name(self) -> &'static str {
        match self {
            Self::Head => "ZONE_HEAD",
            Self::Torso => "ZONE_TORSO",
            Self::LeftArm => "ZONE_LEFT_ARM",
            Self::RightArm => "ZONE_RIGHT_ARM",
            Self::LeftLeg => "ZONE_LEFT_LEG",
            Self::RightLeg => "ZONE_RIGHT_LEG",
        }
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct TattooSpec {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub companion_formats: Option<Outputs>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_preset: Option<String>,
    // Original editor codes remain available after explicit placement edits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub durty_facing: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub durty_update_group: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dictionary: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collection: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shop_id: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub facing: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub update_group: Option<String>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub labels: crate::catalog::Labels,
    pub name: String,
    pub zone: TattooZone,
    pub female: bool,
    pub position: [f32; 2],
    pub scale: [f32; 2],
    pub rotation: f32,
    pub cost: u32,
    pub shop: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub configs_only: bool,
    #[serde(default)]
    pub uses_tint_color: bool,
    #[serde(default)]
    pub badge: bool,
}

impl Default for TattooSpec {
    fn default() -> Self {
        Self {
            labels: Default::default(),
            companion_formats: None,
            source_preset: None,
            durty_facing: None,
            durty_update_group: None,
            dictionary: None,
            collection: None,
            shop_id: None,
            facing: None,
            update_group: None,
            name: String::new(),
            zone: TattooZone::Torso,
            female: false,
            position: [0.5; 2],
            scale: [0.15; 2],
            rotation: 0.,
            cost: 50,
            shop: true,
            configs_only: false,
            uses_tint_color: false,
            badge: false,
        }
    }
}

impl TattooSpec {
    pub(crate) fn validate_placement(&self) -> Result<()> {
        ensure!(
            self.position.iter().all(|v| (0. ..=1.).contains(v)),
            "Tattoo position must be within 0–1"
        );
        ensure!(
            self.scale.iter().all(|v| *v > 0. && *v <= 1.),
            "Tattoo scale must be greater than 0 and at most 1"
        );
        ensure!(self.rotation.is_finite(), "Invalid tattoo rotation");
        Ok(())
    }

    pub(crate) fn saved_index(&self, designs: &[Design]) -> Option<usize> {
        let name = self.name.trim();
        if name.is_empty() {
            return None;
        }
        let collection = self.collection_name();
        designs.iter().position(|d| {
            d.spec.name.trim().eq_ignore_ascii_case(name)
                && d.spec.collection_name().eq_ignore_ascii_case(&collection)
        })
    }

    // A new PNG can reuse placement and shop options, but has no imported identity.
    pub(crate) fn reset_artwork(&mut self) {
        self.name.clear();
        self.shop_id = None;
        self.labels.clear();
        self.source_preset = None;
        self.dictionary = None;
        self.durty_facing = None;
        self.durty_update_group = None;
    }

    pub fn cycle_facing(&mut self) {
        self.facing = match self.facing.as_deref() {
            None => Some("TATTOO_FRONT".into()),
            Some("TATTOO_FRONT") => Some("TATTOO_RIGHT".into()),
            Some("TATTOO_RIGHT") => Some("TATTOO_BACK".into()),
            Some("TATTOO_BACK") => Some("TATTOO_LEFT".into()),
            _ => None,
        };
    }

    pub fn set_zone(&mut self, zone: TattooZone) {
        if self.zone != zone {
            self.zone = zone;
            self.facing = None;
            self.update_group = None;
        }
    }

    pub fn identity(&self) -> (String, String) {
        (
            self.collection_name().to_ascii_lowercase(),
            self.name.trim().to_ascii_lowercase(),
        )
    }

    pub fn collection_name(&self) -> String {
        self.collection
            .clone()
            .unwrap_or_else(|| format!("{}_overlays", self.name.trim().to_ascii_lowercase()))
    }
    pub fn checked_collection(&self) -> Result<String> {
        let name = self.collection_name();
        ensure!(
            (1..=128).contains(&name.len())
                && name
                    .bytes()
                    .all(|v| v.is_ascii_alphanumeric() || b"_-".contains(&v)),
            "Invalid tattoo collection name"
        );
        Ok(name)
    }
}

// Preserve existing filenames for unique presets. For a shared name the
// collection is part of the dictionary, label and generated shop ID.
pub fn asset_names(designs: &[Design]) -> Result<Vec<String>> {
    use std::collections::{HashMap, HashSet};
    let mut counts = HashMap::new();
    let mut identities = HashSet::new();
    for design in designs {
        let (collection, name) = design.spec.identity();
        ensure!(
            identities.insert((collection.clone(), name.clone())),
            "Duplicate tattoo {name} in {collection}"
        );
        let dictionary = design
            .spec
            .dictionary
            .as_deref()
            .unwrap_or(&name)
            .to_ascii_lowercase();
        if design.spec.dictionary.is_some() {
            crate::pack::validate_name(&dictionary)?;
        }
        *counts.entry(dictionary).or_insert(0usize) += 1;
    }
    let mut used = HashSet::new();
    designs
        .iter()
        .map(|d| {
            let (collection, name) = d.spec.identity();
            let dictionary = d
                .spec
                .dictionary
                .as_deref()
                .unwrap_or(&name)
                .to_ascii_lowercase();
            let asset = if counts[&dictionary] > 1 {
                format!(
                    "ink_{:08x}_{:08x}",
                    crate::pack::hash(&collection),
                    crate::pack::hash(&name)
                )
            } else {
                dictionary
            };
            ensure!(
                used.insert(crate::pack::hash(&asset)),
                "Tattoo dictionary collision for {asset}"
            );
            Ok(asset)
        })
        .collect()
}
fn overlay(spec: &TattooSpec, name: &str, texture: &str, asset: &str) -> Result<String> {
    ensure!(
        (1..=48).contains(&name.len())
            && name
                .bytes()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == b'_'),
        "Use 1–48 letters, numbers, or underscores for the tattoo name"
    );
    ensure!(
        !texture.is_empty()
            && texture
                .bytes()
                .all(|ch| ch.is_ascii_alphanumeric() || b"_.-^@".contains(&ch)),
        "The template entry must have a texture name"
    );
    spec.validate_placement()?;
    for token in [spec.facing.as_deref(), spec.update_group.as_deref()]
        .into_iter()
        .flatten()
    {
        ensure!(
            token
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_'),
            "Invalid tattoo shop token"
        );
    }
    let [x, y] = spec.position;
    let [sx, sy] = spec.scale;
    let rotation = spec.rotation.rem_euclid(360.);
    ensure!(
        !spec.configs_only || !(spec.badge || spec.shop),
        "Configs only requires a tattoo without a native shop entry"
    );
    ensure!(
        !spec.badge || !spec.shop,
        "Badges cannot be listed in tattoo shops"
    );
    let kind = if spec.badge {
        "TYPE_BADGE"
    } else {
        "TYPE_TATTOO"
    };
    let tint = if spec.uses_tint_color {
        "\n      <usesTintColor value=\"true\" />"
    } else {
        ""
    };
    let zone = spec.zone.game_name();
    let gender = if spec.female {
        "GENDER_FEMALE"
    } else {
        "GENDER_MALE"
    };
    Ok(format!(
        r#"    <Item>
      <uvPos x="{x}" y="{y}" />
      <scale x="{sx}" y="{sy}" />
      <rotation value="{rotation}" />
      <nameHash>{name}</nameHash>
      <txdHash>{asset}</txdHash>
      <txtHash>{texture}</txtHash>
      <zone>{zone}</zone>
      <type>{kind}</type>
      <faction>FM</faction>
      <garment>All</garment>
      <gender>{gender}</gender>
      <award />
      <awardLevel />{tint}
    </Item>
"#
    ))
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Design {
    pub png: String,
    pub template: String,
    pub entry: usize,
    pub spec: TattooSpec,
}

pub fn apply_matching(designs: &mut [Design], source: &TattooSpec, facing: bool) -> usize {
    let (code, value) = if facing {
        (source.durty_facing, &source.facing)
    } else {
        (source.durty_update_group, &source.update_group)
    };
    let (Some(code), Some(value)) = (code, value) else {
        return 0;
    };
    if source.badge
        || value.is_empty()
        || !value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
    {
        return 0;
    }
    let mut changed = 0;
    for design in designs {
        let spec = &mut design.spec;
        if spec.badge {
            continue;
        }
        let (candidate, field) = if facing {
            (spec.durty_facing, &mut spec.facing)
        } else {
            (spec.durty_update_group, &mut spec.update_group)
        };
        if candidate == Some(code) && field.is_none() {
            *field = Some(value.clone());
            changed += 1;
        }
    }
    changed
}

#[test]
fn matching_codes_fill_only_unset_placement_fields() {
    let source = TattooSpec {
        durty_facing: Some(0),
        durty_update_group: Some(18),
        facing: Some("TATTOO_LEFT".into()),
        update_group: Some("customGroup".into()),
        ..Default::default()
    };
    let mut rows = vec![
        Design {
            png: String::new(),
            template: String::new(),
            entry: 0,
            spec: TattooSpec {
                facing: None,
                update_group: None,
                ..source.clone()
            },
        };
        5
    ];
    rows[1].spec.facing = Some("TATTOO_BACK".into());
    rows[2].spec.durty_update_group = None;
    rows[3].spec.durty_facing = Some(1);
    rows[4].spec.badge = true;
    assert_eq!(apply_matching(&mut rows, &source, true), 2);
    assert_eq!(apply_matching(&mut rows, &source, false), 3);
    assert_eq!(apply_matching(&mut rows, &source, false), 0);
    assert_eq!(rows[1].spec.facing.as_deref(), Some("TATTOO_BACK"));
    assert!(rows[2].spec.update_group.is_none());
    assert!(rows[3].spec.facing.is_none());
    assert!(rows[4].spec.update_group.is_none());
    assert_eq!(shop_placement(&rows[0].spec), shop_placement(&source));
}

// Companion snippet for illenium-appearance/shared/tattoos.lua. Never
// register this as a script in the clothing resource.
fn shop_configs(
    designs: &[Design],
    assets: &[String],
    format: Option<Output>,
) -> Result<Vec<(&'static str, String)>> {
    let mut rcore = Vec::new();
    let mut rcore_names = String::new();
    let mut rcore_keys = std::collections::BTreeSet::new();
    let mut rows = Vec::new();
    let mut overlays = std::collections::BTreeMap::<(bool, &str), String>::new();
    let mut esx = String::from(
        r#"-- Append after Config.TattooCategories and Config.TattooList in client/tattooList.lua.
do
    local additions = {
"#,
    );
    use std::fmt::Write;
    let mut out = String::from(
        r#"-- Append after Config.Tattoos in illenium-appearance/shared/tattoos.lua.
do
    local additions = {
"#,
    );
    for (spec, asset) in designs
        .iter()
        .map(|d| &d.spec)
        .zip(assets)
        .filter(|(spec, _)| {
            !spec.badge
                && (spec.shop || spec.configs_only)
                && format.is_none_or(|f| {
                    spec.companion_formats
                        .as_ref()
                        .is_none_or(|set| set.0.contains(&f))
                })
        })
    {
        let name = spec.name.trim().to_ascii_lowercase();
        let collection = spec.checked_collection()?;
        let key = crate::catalog::tattoo_key(asset);
        let label = spec
            .labels
            .get("en")
            .filter(|s| !s.trim().is_empty())
            .or_else(|| spec.labels.values().find(|s| !s.trim().is_empty()))
            .cloned()
            .unwrap_or_else(|| name.replace('_', " "));
        let caption = label
            .chars()
            .map(|c| {
                if c.is_control() || matches!(c, '\u{fffe}' | '\u{ffff}') {
                    ' '
                } else {
                    c
                }
            })
            .collect::<String>()
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
            .replace('\'', "&apos;");
        writeln!(
            overlays
                .entry((spec.female, spec.zone.game_name()))
                .or_default(),
            r#"        <OVERLAY collection="{collection}" name="{name}" caption="{caption}" />"#
        )?;
        let mut escaped = String::new();
        for ch in label.chars() {
            match ch {
                '"' | '\\' => {
                    escaped.push('\\');
                    escaped.push(ch);
                }
                c if c.is_ascii_control() => write!(escaped, "\\{:03}", c as u32).unwrap(),
                c => escaped.push(c),
            }
        }
        let (male, female) = if spec.female {
            ("", name.as_str())
        } else {
            (name.as_str(), "")
        };
        // rcore persists the name in purchases. Asset filenames may change
        // when another collection gains a preset with the same name.
        let (group, preset) = spec.identity();
        let stable = format!(
            "VCT_{:08X}_{:08X}",
            crate::pack::hash(&group),
            crate::pack::hash(&preset)
        );
        ensure!(
            rcore_keys.insert(stable.clone()),
            "Duplicate rcore tattoo key {stable}"
        );
        writeln!(rcore_names, r#"["{stable}"] = "{escaped}","#).unwrap();
        rcore.push(serde_json::json!({
            "collection":collection,"hashFemale":female,"hashMale":male,
            "permissions":{"jobs":[],"identifiers":[]},
            "name":stable,"price":spec.cost,"zone":spec.zone.game_name()
        }));
        rows.push(serde_json::json!({
            "Collection":collection.clone(),"Name":key,
            "HashNameMale":male,"HashNameFemale":female,
            "Zone":spec.zone.game_name(),"Price":spec.cost
        }));
        // ESX uses ped-relative camera presets, independent of texture UVs.
        let (x, y, z, yaw) = match spec.zone {
            TattooZone::Head => (0., 0.6, 0.65, 180.),
            TattooZone::Torso => (0., 0.85, 0.25, 180.),
            TattooZone::LeftArm => (-0.85, 0.1, 0.25, -97.),
            TattooZone::RightArm => (0.85, 0.1, 0.25, 97.),
            TattooZone::LeftLeg => (-0.25, 0.8, -0.5, -163.),
            TattooZone::RightLeg => (0.25, 0.8, -0.5, 163.),
        };
        let gender = if spec.female { "F" } else { "M" };
        writeln!(esx,r#"        {{ name = "{escaped} ({gender})", value = "{collection}", item = {{ nameHash = "{name}", addedX = {x:.2}, addedY = {y:.2}, addedZ = {z:.2}, rotZ = {yaw:.1}, price = {} }} }},"#,spec.cost).unwrap();
        writeln!(out,r#"        {{ name = "{key}", label = "{escaped}", hashMale = "{male}", hashFemale = "{female}", zone = "{}", collection = "{collection}" }},"#,spec.zone.game_name()).unwrap();
    }
    out.push_str(r#"    }
    local seen = {}
    local function identity(t)
        if type(t.collection) == "string" and type(t.hashMale) == "string" and type(t.hashFemale) == "string" then
            return string.format("%q%q%q", t.collection, t.hashMale, t.hashFemale)
        end
    end
    for _, tattoo in ipairs(additions) do
        local zone = Config.Tattoos[tattoo.zone] or {}
        Config.Tattoos[tattoo.zone] = zone
        local keys = seen[zone]
        if not keys then
            keys = {}
            seen[zone] = keys
            for _, existing in ipairs(zone) do
                local key = identity(existing)
                if key then keys[key] = true end
            end
        end
        local key = identity(tattoo)
        if not keys[key] then
            zone[#zone + 1] = tattoo
            keys[key] = true
        end
    end
end
"#);
    esx.push_str(
        r#"    }
    local categories = {}
    for _, category in pairs(Config.TattooCategories) do
        categories[category.value] = true
    end
    local seen = {}
    for _, entry in ipairs(additions) do
        local key = entry.value
        local list = Config.TattooList[key] or {}
        Config.TattooList[key] = list
        local names = seen[list]
        if not names then
            names = {}
            seen[list] = names
            for _, existing in ipairs(list) do
                if type(existing.nameHash) == "string" then names[existing.nameHash] = true end
            end
        end
        if not names[entry.item.nameHash] then
            table.insert(list, entry.item)
            names[entry.item.nameHash] = true
        end
        if not categories[key] then
            table.insert(Config.TattooCategories, {name = entry.name, value = key})
            categories[key] = true
        end
    end
end
"#,
    );
    let mut xml = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<PedDecalOverlays>\n");
    for (female, ped) in [(true, "mp_f_freemode_01"), (false, "mp_m_freemode_01")] {
        if !overlays.keys().any(|(f, _)| *f == female) {
            continue;
        }
        writeln!(
            xml,
            r#"  <Ped hash="0x{:08x}" name="{ped}">"#,
            crate::pack::hash(ped)
        )?;
        xml.push_str("    <TYPE_TATTOO>\n");
        for zone in TattooZone::ALL.map(TattooZone::game_name) {
            if let Some(entries) = overlays.get(&(female, zone)) {
                writeln!(xml, "      <{zone}>\n{entries}      </{zone}>")?;
            }
        }
        xml.push_str("    </TYPE_TATTOO>\n  </Ped>\n");
    }
    xml.push_str("</PedDecalOverlays>\n");
    Ok(vec![
        (
            "rcoreAddonTattoos_vcloth.json",
            serde_json::to_string_pretty(&rcore)?,
        ),
        ("rcore-tattooNames.lua.txt", rcore_names),
        ("PedDecalOverlays.xml", xml),
        ("illenium-tattoos.lua.txt", out),
        ("esx-tattooshop.lua.txt", esx),
        ("AllTattoos.json", serde_json::to_string_pretty(&rows)?),
    ])
}

#[test]
fn facing_override_roundtrip_preserves_import_codes() {
    let mut spec = TattooSpec {
        zone: TattooZone::LeftArm,
        durty_facing: Some(0),
        durty_update_group: Some(18),
        ..Default::default()
    };
    for facing in ["FRONT", "RIGHT", "BACK", "LEFT", "LEFT"] {
        spec.cycle_facing();
        spec = serde_json::from_slice(&serde_json::to_vec(&spec).unwrap()).unwrap();
        assert_eq!(shop_placement(&spec).0, format!("TATTOO_{facing}"));
    }
    assert!(spec.facing.is_none());
    assert_eq!(
        (spec.durty_facing, spec.durty_update_group),
        (Some(0), Some(18))
    );
}

fn shop_placement(spec: &TattooSpec) -> (String, &str) {
    let (facing, group) = match spec.zone {
        TattooZone::Head => ("FRONT", ""),
        TattooZone::Torso => ("FRONT", "CHEST_FULL"),
        TattooZone::LeftArm => ("LEFT", "ARM_LEFT_FULL_SLEEVE"),
        TattooZone::RightArm => ("RIGHT", "ARM_RIGHT_FULL_SLEEVE"),
        TattooZone::LeftLeg => ("FRONT", "LEG_LEFT_LOWER_FRONT"),
        TattooZone::RightLeg => ("FRONT", "LEG_RIGHT_LOWER_FRONT"),
    };
    let default_facing = format!("TATTOO_{facing}");
    let facing = spec.facing.as_deref().unwrap_or(&default_facing);
    let group = spec.update_group.as_deref().unwrap_or(group);
    (facing.to_owned(), group)
}

fn shop_item(spec: &TattooSpec, name: &str, id: u32, asset: &str) -> String {
    let collection = spec.collection_name();
    let (facing, group) = shop_placement(spec);
    let zone = spec.zone.game_name().replace("ZONE_", "PDZ_");
    let faction = if spec.female {
        "TATTOO_MP_FM_F"
    } else {
        "TATTOO_MP_FM"
    };
    let label = crate::catalog::tattoo_key(asset);
    format!(
        r#"<Item>
  <id value="{id}" />
  <cost value="{}" />
  <textLabel>{label}</textLabel>
  <collection>{collection}</collection>
  <preset>{name}</preset>
  <zone>{zone}</zone>
  <eFacing>{facing}</eFacing>
  <updateGroup>{group}</updateGroup>
  <eFaction>{faction}</eFaction>
  <lockHash />
</Item>
"#,
        spec.cost
    )
}

impl Design {
    /// Keep the generated source alive until the managed copy has been saved.
    pub fn prepare_template(&mut self) -> Result<Option<tempfile::TempDir>> {
        if !self.template.is_empty() {
            return Ok(None);
        }
        ensure!(
            self.entry == 0,
            "Automatic tattoo dictionaries have only entry zero"
        );
        let temp = tempfile::tempdir()?;
        self.generate_template(&temp.path().join("tattoo.ytd"))?;
        Ok(Some(temp))
    }
    pub(crate) fn generate_template(&mut self, output: &Path) -> Result<()> {
        let name = format!(
            "ink_{:08x}",
            crate::pack::hash(&self.spec.name.to_ascii_lowercase())
        );
        crate::texture::write_alpha_ytd(Path::new(&self.png), &name, output)?;
        self.template = output
            .to_str()
            .context("Invalid temporary template path")?
            .to_owned();
        Ok(())
    }
}

pub(crate) enum FolderImport {
    Resource(Recovered),
    Pngs(Vec<Design>),
}

impl FolderImport {
    pub(crate) fn append_to(self, project: &mut crate::project::Project) -> usize {
        let designs = match self {
            Self::Resource(mut ink) => {
                project.tattoo_outputs.merge_formats(
                    &mut project.tattoos,
                    &mut ink.designs,
                    ink.outputs,
                );
                project.tattoos_dump |= ink.dump;
                ink.designs
            }
            Self::Pngs(designs) => designs,
        };
        let count = designs.len();
        project.tattoos.extend(designs);
        count
    }
}

/// Copy the complete input set into a single temporary directory before
/// changing the project. Callers retain it until publication or undo.
pub(crate) fn import_folder(
    folder: &Path,
    defaults: &TattooSpec,
    current: &[Design],
) -> Result<(FolderImport, tempfile::TempDir)> {
    ensure!(
        crate::project::store::unlinked(folder)?.is_some_and(|m| m.is_dir()),
        "Choose an artwork folder"
    );
    if folder.join("fxmanifest.lua").is_file() || folder.join("__resource.lua").is_file() {
        let temp = tempfile::tempdir()?;
        let mut ink = crate::pack::recover::tattoo_folder(folder, temp.path())?;
        let all = current
            .iter()
            .chain(&ink.designs)
            .cloned()
            .collect::<Vec<_>>();
        validate_identities(&all)?;
        for (n, design) in ink.designs.iter_mut().enumerate() {
            crate::progress::checkpoint()?;
            let template = temp.path().join(format!("dictionary_{n}.ytd"));
            std::fs::copy(&design.template, &template)?;
            design.template = template
                .to_str()
                .context("Invalid temporary path")?
                .to_owned();
            validate(design)?;
        }
        return Ok((FolderImport::Resource(ink), temp));
    }
    let mut files = Vec::new();
    for entry in walkdir::WalkDir::new(folder)
        .follow_links(false)
        .into_iter()
        .filter_entry(crate::project::source_entry)
    {
        crate::progress::checkpoint()?;
        let entry = entry?;
        if entry.file_type().is_file()
            && entry
                .path()
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("png"))
        {
            files.push(entry.into_path());
        }
    }
    ensure!(!files.is_empty(), "No tattoo PNGs found");
    files.sort();
    let tmp = tempfile::tempdir()?;
    let mut all = current.to_vec();
    for (idx, file) in files.iter().enumerate() {
        let mut spec = defaults.clone();
        spec.reset_artwork();
        spec.name = file
            .file_stem()
            .and_then(|n| n.to_str())
            .context("Invalid PNG filename")?
            .to_ascii_lowercase();
        let mut gender = None;
        let mut zone = None;
        for part in file
            .strip_prefix(folder)?
            .parent()
            .context("Missing artwork folder")?
            .iter()
        {
            let key = part
                .to_string_lossy()
                .to_ascii_lowercase()
                .replace([' ', '_', '-'], "");
            match key.as_str() {
                "female" | "male" => ensure!(
                    gender.replace(key == "female").is_none(),
                    "Nested gender folders in {}",
                    file.display()
                ),
                _ => {
                    if let Some(z) = TattooZone::ALL
                        .into_iter()
                        .find(|z| z.label().to_ascii_lowercase().replace(' ', "") == key)
                    {
                        ensure!(
                            zone.replace(z).is_none(),
                            "Nested zone folders in {}",
                            file.display()
                        );
                    }
                }
            }
        }
        if let Some(v) = gender {
            spec.female = v;
        }
        if let Some(v) = zone {
            spec.set_zone(v);
        }
        spec.checked_collection()?;
        overlay(&spec, &spec.name, "preview", "preview")
            .with_context(|| format!("Invalid tattoo {}", file.display()))?;
        let path = |ext: &str| {
            tmp.path()
                .join(format!("design_{idx}.{ext}"))
                .to_str()
                .map(str::to_owned)
                .context("Invalid temporary path")
        };
        all.push(Design {
            png: path("png")?,
            template: path("ytd")?,
            entry: 0,
            spec,
        });
    }
    validate_identities(&all)?;
    let mut designs = all.split_off(current.len());
    for (idx, (file, d)) in files.iter().zip(&mut designs).enumerate() {
        crate::progress::checkpoint()?;
        crate::progress::report(format_args!(
            "Tattoo {} of {} · {}",
            idx + 1,
            files.len(),
            d.spec.name
        ));
        ensure!(
            crate::project::store::unlinked(file)?.is_some_and(|m| m.is_file()),
            "Invalid artwork path"
        );
        fs::copy(file, &d.png)?;
        let output = std::path::PathBuf::from(&d.template);
        d.generate_template(&output)
            .with_context(|| format!("Creating tattoo {}", file.display()))?;
    }
    Ok((FolderImport::Pngs(designs), tmp))
}

#[test]
fn folder_placement_and_duplicates() -> Result<()> {
    let root = tempfile::tempdir()?;
    let dir = root.path().join("Female/Left_Arm");
    fs::create_dir_all(&dir)?;
    let image = image::RgbaImage::from_fn(32, 32, |x, _| {
        image::Rgba([20, 20, 20, if x < 16 { 255 } else { 0 }])
    });
    image.save(dir.join("wave.png"))?;
    let defaults = TattooSpec {
        name: "old".into(),
        dictionary: Some("original".into()),
        source_preset: Some("Old".into()),
        durty_facing: Some(42),
        durty_update_group: Some(10),
        shop_id: Some(123456),
        ..Default::default()
    };
    let (import, _tmp) = import_folder(root.path(), &defaults, &[])?;
    let mut project = crate::project::Project {
        tattoo_outputs: Outputs([Output::Esx].into()),
        tattoos_dump: true,
        ..Default::default()
    };
    assert_eq!(import.append_to(&mut project), 1);
    assert_eq!(project.tattoo_outputs, Outputs([Output::Esx].into()));
    assert!(project.tattoos_dump);
    assert!(project.tattoos[0].spec.female);
    assert_eq!(project.tattoos[0].spec.zone, TattooZone::LeftArm);
    let mut draft = project.tattoos[0].spec.clone();
    assert!(draft.dictionary.is_none() && draft.source_preset.is_none());
    assert!(draft.durty_facing.is_none() && draft.durty_update_group.is_none());
    assert!(draft.shop_id.is_none());
    assert_eq!(asset_names(&project.tattoos)?, ["wave"]);
    draft.name = " WAVE ".into();
    assert_eq!(draft.saved_index(&project.tattoos), Some(0));
    draft.collection = Some("other".into());
    assert_eq!(draft.saved_index(&project.tattoos), None);
    validate(&project.tattoos[0])?;
    assert!(import_folder(root.path(), &defaults, &project.tattoos).is_err());
    image.save(root.path().join("Wave.PNG"))?;
    assert!(import_folder(root.path(), &defaults, &[]).is_err());
    Ok(())
}

pub fn validate(d: &Design) -> Result<()> {
    d.spec.checked_collection()?;
    let tmp = tempfile::tempdir()?;
    encode(
        Path::new(&d.png),
        Path::new(&d.template),
        d.entry,
        tmp.path(),
        &d.spec,
        "preview",
    )?;
    Ok(())
}

pub(crate) fn resolved_shop_id(spec: &TattooSpec, asset: &str) -> u32 {
    use sha2::{Digest, Sha256};
    spec.shop_id.unwrap_or_else(|| {
        let bytes = Sha256::digest(asset.as_bytes());
        100000 + u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) % 900000
    })
}

pub fn validate_identities(designs: &[Design]) -> Result<()> {
    let assets = asset_names(designs)?;
    let mut ids = std::collections::HashSet::new();
    for (d, asset) in designs.iter().zip(assets) {
        if d.spec.shop {
            let id = resolved_shop_id(&d.spec, asset.as_str());
            ensure!(ids.insert(id), "Shop ID {id} is already assigned.");
        }
    }
    Ok(())
}

/// Reuse the validated collection and shop files without shipping FiveM scripts
/// or framework snippets in the other platforms' packs.
pub(crate) fn stage_overlays(
    designs: &[Design],
    root: &Path,
) -> Result<std::collections::BTreeMap<String, String>> {
    let mut metadata = std::collections::BTreeMap::new();
    if designs.is_empty() {
        return Ok(metadata);
    }
    let stage = tempfile::tempdir_in(root)?;
    let built = stage.path().join("tattoos");
    build_many(designs, &built)?;
    let stream = root.join("stream");
    fs::create_dir_all(&stream)?;
    for asset in asset_names(designs)? {
        let name = format!("{asset}.ytd");
        let dest = stream.join(&name);
        ensure!(!dest.try_exists()?, "Duplicate tattoo asset {name}");
        fs::rename(built.join("stream").join(&name), dest)?;
    }
    for line in fs::read_to_string(built.join("fxmanifest.lua"))?
        .lines()
        .filter(|line| line.starts_with("data_file "))
    {
        let mut fields = line.split('\'').skip(1).step_by(2);
        let kind = fields.next().context("Missing tattoo metadata type")?;
        let name = fields.next().context("Missing tattoo metadata path")?;
        ensure!(
            matches!(kind, "PED_OVERLAY_FILE" | "TATTOO_SHOP_DLC_FILE")
                && crate::package::safe_component(name),
            "Unexpected tattoo registration {line}"
        );
        let dest = root.join(name);
        ensure!(!dest.try_exists()?, "Duplicate tattoo metadata {name}");
        fs::rename(built.join(name), dest)?;
        metadata.insert(name.to_owned(), kind.to_owned());
    }
    ensure!(
        metadata.values().any(|v| v == "PED_OVERLAY_FILE"),
        "Missing tattoo collection registration"
    );
    Ok(metadata)
}

pub fn build_many(designs: &[Design], destination: &Path) -> Result<String> {
    build_selected(designs, destination, &Outputs::default())
}

pub fn build_selected(designs: &[Design], destination: &Path, outputs: &Outputs) -> Result<String> {
    ensure!(!designs.is_empty(), "Add at least one tattoo");
    ensure!(!destination.try_exists()?, "Choose a new output directory");
    let source = tempfile::tempdir()?;
    let assets = asset_names(designs)?;
    let mut ids = std::collections::BTreeSet::new();
    let mut shop = String::new();
    let mut keys = std::collections::BTreeSet::new();
    let mut collections = std::collections::BTreeMap::<String, (String, String)>::new();
    for (index, d) in designs.iter().enumerate() {
        crate::progress::checkpoint()?;
        crate::progress::report(format_args!(
            "Encoding tattoo {} of {}",
            index + 1,
            designs.len()
        ));
        let name = d.spec.name.trim().to_ascii_lowercase();
        let asset = &assets[index];
        let collection = d.spec.checked_collection()?;
        let xml = encode(
            Path::new(&d.png),
            Path::new(&d.template),
            d.entry,
            source.path(),
            &d.spec,
            asset,
        )?;
        collections
            .entry(collection.to_ascii_lowercase())
            .or_insert_with(|| (collection, String::new()))
            .1
            .push_str(&xml);
        if d.spec.shop {
            let id = resolved_shop_id(&d.spec, asset.as_str());
            ensure!(
                ids.insert(id),
                "Shop ID {id} is already assigned. Choose another ID for {name}"
            );
            ensure!(
                keys.insert(crate::pack::hash(&crate::catalog::tattoo_key(asset))),
                "Tattoo label collision. Rename {name}"
            );
            shop.push_str(&shop_item(&d.spec, &name, id, asset));
        }
    }
    for (key, (collection, presets)) in collections {
        let xml = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<PedDecorationCollection>
  <bRequiredForSync value="true" />
  <presets>
{presets}  </presets>
  <nameHash>{collection}</nameHash>
</PedDecorationCollection>
"#
        );
        let filename = if key.ends_with("_overlays") {
            format!("{key}.xml")
        } else {
            format!("collection_{key}.xml")
        };
        ensure!(
            !source.path().join(&filename).exists(),
            "Conflicting overlay filename {filename}"
        );
        fs::write(source.path().join(filename), xml)?;
    }
    if !shop.is_empty() {
        fs::write(
            source.path().join("shop_tattoo.meta"),
            format!(
                "<TattooShopItemArray><TattooShopItems>\n{shop}</TattooShopItems></TattooShopItemArray>"
            ),
        )?;
    }
    let mut configs = if outputs.0.is_empty()
        || (shop.is_empty() && !designs.iter().any(|d| d.spec.configs_only && !d.spec.badge))
    {
        Vec::new()
    } else if designs.iter().any(|d| d.spec.companion_formats.is_some()) {
        let mut files = Vec::new();
        for &format in &outputs.0 {
            if designs.iter().any(|d| {
                !d.spec.badge
                    && (d.spec.shop || d.spec.configs_only)
                    && d.spec
                        .companion_formats
                        .as_ref()
                        .is_none_or(|set| set.0.contains(&format))
            }) {
                files.extend(
                    shop_configs(designs, &assets, Some(format))?
                        .into_iter()
                        .filter(|&(file, _)| Outputs::FILES.contains(&(file, format))),
                );
            }
        }
        files
    } else {
        shop_configs(designs, &assets, None)?
            .into_iter()
            .filter(|(file, _)| outputs.includes(file))
            .collect()
    };
    if let Some(settings) = companions::settings(designs, outputs)? {
        configs.push(settings);
    }
    extras::build_with_shop(source.path(), destination, &configs)
}

#[cfg(test)]
pub fn build(
    png: &Path,
    ytd_template: &Path,
    entry: usize,
    destination: &Path,
    spec: &TattooSpec,
) -> Result<String> {
    build_many(
        &[Design {
            png: png.to_str().context("Invalid PNG path")?.to_owned(),
            template: ytd_template
                .to_str()
                .context("Invalid template path")?
                .to_owned(),
            entry,
            spec: spec.clone(),
        }],
        destination,
    )
}

pub(crate) fn texture_entry(names: &[String], name: &str) -> Result<usize> {
    ensure!(!name.trim().is_empty(), "Missing decoration texture name");
    let mut matches = names
        .iter()
        .enumerate()
        .filter(|(_, n)| n.eq_ignore_ascii_case(name));
    let (index, _) = matches
        .next()
        .with_context(|| format!("Missing decoration texture {name}"))?;
    ensure!(
        matches.next().is_none(),
        "Ambiguous decoration texture {name}"
    );
    Ok(index)
}

fn encode(
    png: &Path,
    ytd_template: &Path,
    entry: usize,
    source: &Path,
    spec: &TattooSpec,
    asset: &str,
) -> Result<String> {
    ensure!(
        ytd_template
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("ytd")),
        "Select a Legacy YTD texture template"
    );
    // Validate and publish the same snapshot even if a linked file changes.
    let staged = tempfile::tempdir_in(source)?;
    let snapshot = staged.path().join("template.ytd");
    fs::copy(ytd_template, &snapshot)?;
    let entries = TextureEditor::entries(&snapshot)?;
    let texture = entries
        .get(entry)
        .context("Texture template entry is unavailable")?;
    texture_entry(&entries, texture)?;
    let name = spec.name.trim().to_ascii_lowercase();
    let xml = overlay(spec, &name, texture, asset)?;
    let mut editor = TextureEditor::open_entry(&snapshot, entry)?;
    let original = editor.original();
    let (width, height) = original.dimensions();
    editor
        .reload_external_png(png)
        .with_context(|| format!("Use a PNG that matches the {width} × {height} template entry"))?;
    let image = editor.image();
    ensure!(
        image.pixels().any(|pixel| pixel.0[3] < 255) && image.pixels().any(|pixel| pixel.0[3] > 0),
        "Use tattoo artwork with both visible and transparent pixels"
    );

    let dictionary = source.join(format!("{asset}.ytd"));
    if image == original {
        fs::rename(snapshot, dictionary)?;
        return Ok(xml);
    }
    drop(original);
    drop(image);
    editor.save(&dictionary)?;
    drop(editor);
    let saved = TextureEditor::open_entry(&dictionary, entry)?.original();
    ensure!(
        saved.pixels().any(|pixel| pixel.0[3] < 255) && saved.pixels().any(|pixel| pixel.0[3] > 0),
        "Choose a YTD template entry that preserves the artwork's transparency"
    );
    Ok(xml)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn tattoo_folder_recovers_mixed_resource_settings() -> Result<()> {
        let root = tempfile::tempdir()?;
        let png = root.path().join("art.png");
        image::RgbaImage::from_fn(16, 16, |x, _| {
            image::Rgba([4, 8, 12, if x < 8 { 255 } else { 0 }])
        })
        .save(&png)?;
        let mut shop = Design {
            png: png.display().to_string(),
            template: String::new(),
            entry: 0,
            spec: TattooSpec {
                collection: Some("ink_overlays".into()),
                name: "Rose".into(),
                cost: 60,
                shop_id: Some(41),
                labels: [("fr".into(), "Rose rouge".into())].into(),
                companion_formats: Some(Outputs([Output::Esx].into())),
                ..Default::default()
            },
        };
        let _template = shop.prepare_template()?;
        let mut configs = shop.clone();
        configs.spec = TattooSpec {
            collection: shop.spec.collection.clone(),
            name: "Sun".into(),
            shop: false,
            configs_only: true,
            cost: 125,
            labels: [("en".into(), "Sunrise".into())].into(),
            companion_formats: Some(Outputs([Output::Illenium].into())),
            facing: Some("TATTOO_BACK".into()),
            update_group: Some("BACK_FULL".into()),
            ..Default::default()
        };
        let designs = [shop, configs];
        let outputs = Outputs([Output::Esx, Output::Illenium].into());
        let resource = root.path().join("resource");
        build_selected(&designs, &resource, &outputs)?;
        write_dump(&designs, &resource)?;

        // The native price may have changed since the companion file was written.
        let meta = resource.join("shop_tattoo.meta");
        let native = fs::read_to_string(&meta)?;
        fs::write(
            meta,
            native.replace(r#"cost value="60""#, r#"cost value="85""#),
        )?;
        let xml = resource.join("ink_overlays.xml");
        let mixed = fs::read_to_string(&xml)?
            .replace("<presets>", "<presets><Item><type>TYPE_HAIR</type></Item>");
        fs::write(&xml, &mixed)?;

        let mut warnings = Vec::new();
        let mut recovered = Vec::new();
        crate::pack::recover::apply(
            &resource,
            &mut [],
            &mut warnings,
            Some((root.path(), &mut recovered)),
        )?;
        assert_eq!(recovered.len(), 2);
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(warnings[0].contains("unsupported decoration"));

        let (import, temp) = import_folder(&resource, &TattooSpec::default(), &[])?;
        let mut project = crate::project::Project::default();
        assert_eq!(import.append_to(&mut project), 2);
        assert_eq!(project.tattoo_outputs, outputs);
        assert!(project.tattoos_dump);
        for (actual, expected) in project.tattoos.iter().zip(&designs) {
            assert_eq!(actual.spec.labels, expected.spec.labels);
            assert_eq!(
                actual.spec.companion_formats,
                expected.spec.companion_formats
            );
            assert_eq!(
                actual.spec.source_preset.as_ref(),
                Some(&expected.spec.name)
            );
            assert!(Path::new(&actual.template).starts_with(temp.path()));
        }
        let shop = &project.tattoos[0].spec;
        assert!(shop.shop && !shop.configs_only);
        assert_eq!((shop.cost, shop.shop_id), (85, Some(41)));
        let configs = &project.tattoos[1].spec;
        assert!(!configs.shop && configs.configs_only);
        assert_eq!(configs.cost, 125);
        assert_eq!(configs.facing, designs[1].spec.facing);
        assert_eq!(configs.update_group, designs[1].spec.update_group);

        // A broken tattoo in the same collection must still stop the whole import.
        fs::write(&xml, mixed.replace("<txdHash>sun", "<txdHash>gone"))?;
        let error = import_folder(&resource, &TattooSpec::default(), &[])
            .err()
            .context("Imported a tattoo without its dictionary")?;
        assert!(error.to_string().contains("Missing gone.ytd"), "{error:#}");
        Ok(())
    }

    #[test]
    #[ignore = "Set VCLOTH_TATTOO_TEMPLATE to an owned Legacy YTD with an alpha-capable entry"]
    fn legacy_tattoo_sample() -> Result<()> {
        let template = std::path::PathBuf::from(std::env::var("VCLOTH_TATTOO_TEMPLATE")?);
        let root = tempfile::tempdir()?;
        let (width, height) = TextureEditor::open(&template)?.original().dimensions();
        let png = root.path().join("ink.png");
        let image = image::RgbaImage::from_fn(width, height, |x, y| {
            let ink = x > width / 4 && x < width / 2 && y > height / 4 && y < height / 2;
            image::Rgba([14, 26, 36, if ink { 255 } else { 0 }])
        });
        image.save(&png)?;
        let destination = root.path().join("resource");
        let info = build(
            &png,
            &template,
            0,
            &destination,
            &TattooSpec {
                name: "sample_ink".into(),
                ..TattooSpec::default()
            },
        )?;
        assert_eq!(extras::inspect(&destination)?, info);
        Ok(())
    }

    #[test]
    fn tattoo_artwork_builds_registered_overlay() -> Result<()> {
        let root = tempfile::tempdir()?;
        let template = root.path().join("template.ytd");
        let mut data = vec![0; 1024];
        for (at, pointer) in [
            (48, 0x50000040u32),
            (64, 0x50000050),
            (120, 0x500000f0),
            (192, 0x60000000),
        ] {
            data[at..at + 4].copy_from_slice(&pointer.to_le_bytes());
        }
        data[56] = 1;
        data[160] = 4;
        data[162] = 4;
        data[166] = 16;
        data[168] = 21;
        data[173] = 1;
        data[240..244].copy_from_slice(b"mark");
        let mut header = b"RSC7\x0d\0\0\0\0\0\0\x08\0\0\0\xd8".to_vec();
        let mut zip = flate2::write::DeflateEncoder::new(&mut header, Default::default());
        zip.write_all(&data)?;
        zip.finish()?;
        fs::write(&template, &header)?;
        let png = root.path().join("ink.png");
        let image = image::RgbaImage::from_fn(4, 4, |x, _| {
            image::Rgba([14, 26, 36, if x > 1 { 120 } else { 0 }])
        });
        image.save(&png)?;
        let destination = root.path().join("resource");
        let spec = TattooSpec {
            name: "New_Ink".into(),
            zone: TattooZone::LeftArm,
            female: true,
            ..TattooSpec::default()
        };
        assert!(
            build(&png, &template, 0, &destination, &spec)?.contains("new_ink_overlays/new_ink")
        );
        let collision = build(&png, &template, 0, &destination, &spec).unwrap_err();
        assert_eq!(collision.to_string(), "Choose a new output directory");
        crate::extras::inspect(&destination)?;
        let (project, warnings) =
            crate::project::from_resource(&destination, &root.path().join("recovered"))?;
        assert!(warnings.is_empty(), "{warnings:?}");
        let recovered = crate::project::open(&project)?;
        assert!(recovered.items.is_empty());
        assert_eq!(recovered.tattoos.len(), 1);
        let d = &recovered.tattoos[0];
        assert_eq!(d.spec.zone, TattooZone::LeftArm);
        assert!(d.spec.female && d.spec.shop);
        assert_eq!(d.spec.cost, 50);
        let mut left = d.clone();
        left.spec.collection = Some("shared_ink".into());
        left.spec.shop_id = Some(701);
        left.spec.uses_tint_color = true;
        left.spec.facing = Some("TATTOO_BACK".into());
        left.spec.update_group = Some("ARM_LEFT_UPPER".into());
        let mut right = left.clone();
        right.spec.name = "second_ink".into();
        right.spec.shop_id = Some(702);
        let grouped = root.path().join("grouped");
        build_many(&[left.clone(), right.clone()], &grouped)?;
        let (file, notes) =
            crate::project::from_resource(&grouped, &root.path().join("regrouped"))?;
        assert!(notes.is_empty(), "{notes:?}");
        let back = crate::project::open(&file)?;
        assert_eq!(back.tattoos.len(), 2);
        for (n, design) in back.tattoos.iter().enumerate() {
            assert_eq!(design.spec.collection.as_deref(), Some("shared_ink"));
            assert_eq!(design.spec.shop_id, Some(701 + n as u32));
            assert!(design.spec.uses_tint_color);
            assert_eq!(design.spec.facing, left.spec.facing);
            assert_eq!(design.spec.update_group, left.spec.update_group);
            let mut moved = design.spec.clone();
            moved.set_zone(TattooZone::Head);
            assert!(moved.facing.is_none() && moved.update_group.is_none());
        }
        let mut alt = left.clone();
        alt.spec.collection = Some("other_ink".into());
        alt.spec.shop_id = Some(703);
        let mut artwork = image.clone();
        artwork.get_pixel_mut(3, 2).0 = [185, 10, 105, 255];
        let second = root.path().join("second.png");
        artwork.save(&second)?;
        alt.png = second.display().to_string();
        let paired = root.path().join("two_collections");
        let pair = [left.clone(), alt.clone()];
        let mut reverse = asset_names(&[alt.clone(), left.clone()])?;
        reverse.reverse();
        assert_eq!(reverse, asset_names(&pair)?);
        build_many(&pair, &paired)?;
        let (file, warnings) = crate::project::from_resource(&paired, &root.path().join("both"))?;
        assert!(warnings.is_empty(), "{warnings:?}");
        let p = crate::project::open(&file)?;
        assert_eq!(p.tattoos.len(), 2);
        for design in p.tattoos {
            let other = design.spec.collection_name() == "other_ink";
            assert_eq!(design.spec.shop_id, Some(if other { 703 } else { 701 }));
            assert_eq!(
                &image::open(&design.png)?.to_rgba8(),
                if other { &artwork } else { &image }
            );
        }
        alt.spec.collection = Some("SHARED_INK".into());
        assert!(asset_names(&[left.clone(), alt]).is_err());
        right.spec.shop_id = Some(701);
        let invalid = root.path().join("invalid");
        assert!(build_many(&[left, right], &invalid).is_err());
        assert!(!invalid.exists());
        assert_eq!(image::open(&d.png)?.to_rgba8(), image);
        assert!(!Path::new(&d.template).starts_with(&destination));
        let ytd = destination.join("stream/new_ink.ytd");
        assert_eq!(TextureEditor::open(&ytd)?.original(), image);
        assert_eq!(fs::read(&template)?, header);
        let xml = fs::read_to_string(destination.join("new_ink_overlays.xml"))?;
        assert!(xml.contains("<txtHash>mark</txtHash>"));
        assert!(xml.contains("<gender>GENDER_FEMALE</gender>"));
        assert!(xml.contains("<zone>ZONE_LEFT_ARM</zone>"));
        let manifest = fs::read_to_string(destination.join("fxmanifest.lua"))?;
        assert!(manifest.contains("data_file 'PED_OVERLAY_FILE' 'new_ink_overlays.xml'"));
        assert!(manifest.contains("data_file 'TATTOO_SHOP_DLC_FILE' 'shop_tattoo.meta'"));
        let shop = fs::read_to_string(destination.join("shop_tattoo.meta"))?;
        assert!(shop.contains("<eFaction>TATTOO_MP_FM_F</eFaction>"));
        assert!(shop.contains("<zone>PDZ_LEFT_ARM</zone>"));
        assert!(shop.contains("<cost value=\"50\""));
        let design = Design {
            spec: spec.clone(),
            png: png.to_str().unwrap().into(),
            template: template.to_str().unwrap().into(),
            entry: 0,
        };
        let duplicate = root.path().join("invalid");
        assert!(build_many(&[design.clone(), design.clone()], &duplicate).is_err());
        assert!(!duplicate.exists());
        let mut private = design.clone();
        private.spec.badge = true;
        assert!(validate(&private).is_err());
        private.spec.shop = false;
        private.spec.name = "hidden".into();
        let mut project = crate::project::Project {
            tattoos: vec![design, private],
            ..Default::default()
        };
        let saved = root.path().join("ink.vcloth");
        crate::project::save(&saved, &project)?;
        let package = root.path().join("project.zip");
        crate::package::export_project(&package, &project, None)?;
        fs::remove_file(&png)?;
        fs::remove_file(&template)?;
        let restored = crate::package::import_project(&package, &root.path().join("import"))?;
        for path in [saved, restored] {
            let copy = crate::project::open(&path)?;
            assert_eq!(copy.tattoos.len(), 2);
            assert!(!copy.tattoos[1].spec.shop);
            assert!(copy.tattoos[1].spec.badge);
            validate(&copy.tattoos[0])?;
            project = copy;
        }
        let model = root.path().join("jbib_000_u.ydd");
        fs::write(&model, b"fixture")?;
        project.items.push(crate::pack::Item {
            slot: "jbib".into(),
            gender: "male".into(),
            model: model.to_str().unwrap().into(),
            ..Default::default()
        });
        project.addon = true;
        let resource = crate::publish::export_project(root.path(), "mixed", &project, false)?;
        let report = crate::verify::verify_pack(&resource)?;
        assert!(report.errors.is_empty(), "{:?}", report.errors);
        let port = crate::pack::port_resource(&resource, root.path(), "mixed_port")?;
        assert!(port.join("new_ink_overlays.xml").exists());
        assert!(crate::verify::verify_pack(&port)?.errors.is_empty());
        let shop_path = resource.join("shop_tattoo.meta");
        let text = fs::read_to_string(&shop_path)?;
        fs::write(
            &shop_path,
            text.replace("<preset>new_ink", "<preset>unknown"),
        )?;
        assert!(
            crate::verify::verify_pack(&resource)?
                .errors
                .iter()
                .any(|e| e.contains("Unknown tattoo shop reference"))
        );
        assert!(resource.join("stream/hidden.ytd").exists());
        assert!(!fs::read_to_string(resource.join("shop_tattoo.meta"))?.contains("hidden"));
        let manifest = fs::read_to_string(resource.join("fxmanifest.lua"))?;
        assert_eq!(manifest.matches("fx_version").count(), 1);
        assert_eq!(manifest.matches("PED_OVERLAY_FILE").count(), 2);
        assert!(manifest.contains("SHOP_PED_APPAREL_META_FILE"));
        let archive = root.path().join("resource.zip");
        crate::package::export_resource(&archive, "mixed", &project, false)?;
        let mut zip = zip::ZipArchive::new(fs::File::open(archive)?)?;
        assert!(zip.by_name("stream/new_ink.ytd").is_ok());
        let mut text = String::new();
        std::io::Read::read_to_string(&mut zip.by_name("illenium-tattoos.lua.txt")?, &mut text)?;
        assert!(text.contains(r#"hashMale = "", hashFemale = "new_ink", zone = "ZONE_LEFT_ARM", collection = "new_ink_overlays""#));
        assert!(!text.contains("hidden"));
        assert!(!manifest.contains("illenium"));
        let json: serde_json::Value = serde_json::from_reader(zip.by_name("AllTattoos.json")?)?;
        assert_eq!(json.as_array().unwrap().len(), 1);
        assert_eq!(json[0]["HashNameFemale"], "new_ink");
        assert_eq!(json[0]["Price"], 50);
        assert!(!manifest.contains("AllTattoos"));
        let list: serde_json::Value =
            serde_json::from_reader(zip.by_name("rcoreAddonTattoos_vcloth.json")?)?;
        assert_eq!(list.as_array().unwrap().len(), 1);
        assert_eq!(list[0]["hashFemale"], "new_ink");
        assert!(zip.by_name("rcore-tattooNames.lua.txt").is_ok());
        assert!(!manifest.contains("rcore"));
        let mut esx = String::new();
        std::io::Read::read_to_string(&mut zip.by_name("esx-tattooshop.lua.txt")?, &mut esx)?;
        assert!(esx.contains("new_ink_overlays") && !esx.contains("hidden"));
        assert!(!manifest.contains("esx-tattooshop"));
        let mut menyoo = String::new();
        std::io::Read::read_to_string(&mut zip.by_name("PedDecalOverlays.xml")?, &mut menyoo)?;
        let doc = roxmltree::Document::parse(&menyoo)?;
        assert!(doc.root_element().has_tag_name("PedDecalOverlays"));
        assert_eq!(
            doc.descendants()
                .filter(|n| n.has_tag_name("OVERLAY"))
                .count(),
            1
        );
        assert!(!menyoo.contains("hidden"));
        assert!(!manifest.contains("PedDecalOverlays"));
        Ok(())
    }
}
