use crate::{pack, preview::Resource};
use anyhow::{Context, Result, ensure};
use std::{fs, io::Read, path::Path};

// CodeWalker: Meta.cs (MetaDataBlock, Array_StructurePointer, MetaPOINTER)
// and MetaTypes.cs (CMapTypes, CBaseArchetypeDef, eAssetType).
const MAP_TYPES: u32 = 3_649_811_809;
const BASE_ARCHETYPE: u32 = 2_195_127_427;
const POINTER_BLOCK: u32 = 7;
const ASSET_TYPE_DRAWABLE: u32 = 2;

fn region(data: &[u8], offset: usize, length: usize) -> Result<&[u8]> {
    data.get(offset..offset.saturating_add(length))
        .context("Truncated YTYP META data")
}

fn word(data: &[u8], offset: usize) -> Result<u32> {
    Ok(u32::from_le_bytes(region(data, offset, 4)?.try_into()?))
}

fn short(data: &[u8], offset: usize) -> Result<usize> {
    Ok(u16::from_le_bytes(region(data, offset, 2)?.try_into()?) as usize)
}

fn address(data: &[u8], offset: usize) -> Result<usize> {
    let pointer = u64::from_le_bytes(region(data, offset, 8)?.try_into()?);
    ensure!(pointer >> 28 == 5, "Invalid YTYP META system pointer");
    Ok((pointer & 0x0fff_ffff) as usize)
}

struct Blocks<'a> {
    system: &'a [u8],
    table: &'a [[u8; 16]],
}

impl<'a> Blocks<'a> {
    fn read(system: &'a [u8]) -> Result<Self> {
        ensure!(
            region(system, 16, 4)? == b"0DRP",
            "Expected a Legacy META YTYP"
        );
        let table = address(system, 48)?;
        let count = short(system, 76)?;
        Ok(Self {
            system,
            table: region(system, table, count * 16)?.as_chunks::<16>().0,
        })
    }

    fn entry(&self, id: usize) -> Result<(u32, &'a [u8])> {
        let row = id
            .checked_sub(1)
            .and_then(|index| self.table.get(index))
            .context("Invalid YTYP META block ID")?;
        let data = region(self.system, address(row, 8)?, word(row, 4)? as usize)?;
        Ok((word(row, 0)?, data))
    }

    fn resolve(&self, pointer: u32, minimum_length: usize) -> Result<(u32, &'a [u8])> {
        let (kind, data) = self.entry((pointer & 0xfff) as usize)?;
        Ok((
            kind,
            region(data, (pointer >> 12) as usize, minimum_length)?,
        ))
    }
}

fn archetype_resource(archetypes: &Path) -> Result<Resource> {
    let mut header = [0; 8];
    fs::File::open(archetypes)?.read_exact(&mut header)?;
    ensure!(
        &header[..4] == b"RSC7" && word(&header, 4)? == 2,
        "Expected Legacy resource version 2 for {}",
        archetypes.display()
    );
    let resource = Resource::open(archetypes)
        .with_context(|| format!("Reading YTYP {}", archetypes.display()))?;
    Ok(resource)
}

fn archetype_records(resource: &Resource) -> Result<(Blocks<'_>, &[u8])> {
    let system = &resource.0[..resource.1];
    let blocks = Blocks::read(system)?;
    let (kind, root) = blocks.entry(word(system, 28)? as usize)?;
    ensure!(kind == MAP_TYPES, "Expected a CMapTypes YTYP root");
    let count = short(root, 32)?;
    ensure!(
        count > 0 && count == short(root, 34)?,
        "Invalid YTYP archetype array count"
    );
    let (kind, pointers) = blocks.resolve(word(root, 24)?, count * 8)?;
    ensure!(
        kind == POINTER_BLOCK,
        "Invalid YTYP archetype pointer block"
    );

    Ok((blocks, pointers))
}

// Index the declared names independently of the filename. Full type, asset
// and texture validation still runs before a candidate can be attached.
pub(crate) fn archetype_names(path: &Path) -> Result<Vec<u32>> {
    let resource = archetype_resource(path)?;
    let (blocks, pointers) = archetype_records(&resource)?;
    pointers
        .as_chunks::<8>()
        .0
        .iter()
        .map(|pointer| {
            let (_, record) = blocks.resolve(word(pointer, 0)?, 92)?;
            word(record, 88)
        })
        .collect()
}

pub(crate) fn fps_mask_dictionary(archetypes: &Path, model: &str) -> Result<u32> {
    let resource = archetype_resource(archetypes)?;
    let (blocks, pointers) = archetype_records(&resource)?;
    let model_hash = pack::hash(&model.to_ascii_lowercase());
    let mut match_record = None;
    for pointer in pointers.as_chunks::<8>().0 {
        // The name field at offset 88 is shared by base, time and MLO records.
        let (kind, record) = blocks.resolve(word(pointer, 0)?, 92)?;
        if word(record, 88)? != model_hash {
            continue;
        }
        ensure!(
            kind == BASE_ARCHETYPE,
            "First-person mask {model} must use a base YTYP archetype"
        );
        let (_, record) = blocks.resolve(word(pointer, 0)?, 144)?;
        ensure!(
            match_record.replace(record).is_none(),
            "Duplicate YTYP archetype for first-person mask {model}"
        );
    }
    let record = match_record.with_context(|| format!("YTYP has no archetype named {model}"))?;
    ensure!(
        word(record, 108)? == ASSET_TYPE_DRAWABLE && word(record, 100)? == 0,
        "YTYP archetype {model} must use a standalone drawable (.ydr)"
    );
    ensure!(
        word(record, 112)? == model_hash,
        "YTYP archetype {model} links a different drawable asset"
    );
    word(record, 92)
}

/// Check that an authored Legacy YTYP declares a static drawable and its YTD
/// with the names the pack streams. Embedded textures use an empty YTYP
/// texture-dictionary hash.
pub(crate) fn validate_fps_mask_archetype(
    archetypes: &Path,
    model: &str,
    texture: Option<&Path>,
) -> Result<()> {
    let dictionary = fps_mask_dictionary(archetypes, model)?;
    if let Some(texture) = texture {
        let name = texture
            .file_stem()
            .and_then(|stem| stem.to_str())
            .context("Invalid mask YTD filename")?;
        ensure!(
            texture
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("ytd"))
                && dictionary == pack::hash(&name.to_ascii_lowercase()),
            "YTYP archetype {model} does not reference texture dictionary {name}"
        );
    } else {
        ensure!(
            dictionary == 0,
            "YTYP archetype {model} references external texture dictionary {dictionary:#010x}. Attach the matching YTD."
        );
    }
    Ok(())
}

#[cfg(test)]
fn fixture_system(model: &str, texture: Option<&str>) -> Vec<u8> {
    let mut data = vec![0; 1024];
    let mut put = |offset: usize, value: u32| {
        data[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    };
    put(16, u32::from_le_bytes(*b"0DRP"));
    put(28, 2); // root is the second META block
    put(48, 0x5000_0080);
    put(76, 3); // three 16-byte descriptors
    for (id, kind, size, address) in [
        (0, POINTER_BLOCK, 32, 176),
        (1, MAP_TYPES, 80, 208),
        (2, BASE_ARCHETYPE, 160, 288),
    ] {
        let offset = 128 + 16 * id;
        put(offset, kind);
        put(offset + 4, size);
        put(offset + 8, 0x5000_0000 + address);
    }
    put(208 + 24, (16 << 12) | 1);
    put(208 + 32, 0x0001_0001);
    put(176 + 16, (16 << 12) | 3);
    let record = 288 + 16;
    put(record + 88, pack::hash(model));
    put(record + 92, texture.map_or(0, pack::hash));
    put(record + 108, ASSET_TYPE_DRAWABLE);
    put(record + 112, pack::hash(model));
    data
}

#[cfg(test)]
fn fixture_resource(data: &[u8]) -> Result<Vec<u8>> {
    use std::io::Write;
    let mut header = b"RSC7".to_vec();
    for value in [2u32, 0x0400_0000, 0x2000_0000] {
        header.extend(value.to_le_bytes());
    }
    let mut encoder = flate2::write::DeflateEncoder::new(header, Default::default());
    encoder.write_all(data)?;
    Ok(encoder.finish()?)
}

#[cfg(test)]
pub(crate) fn fps_mask_archetype_fixture(model: &str, texture: Option<&str>) -> Result<Vec<u8>> {
    fixture_resource(&fixture_system(model, texture))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ytyp_validates_names_resource_type_and_texture_reference() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let ytyp = dir.path().join("mask.ytyp");
        fs::write(
            &ytyp,
            fps_mask_archetype_fixture("visor", Some("visor_tex"))?,
        )?;
        validate_fps_mask_archetype(&ytyp, "Visor", Some(Path::new("VISOR_TEX.YTD")))?;
        for (model, texture, message) in [
            ("wrong", Some("visor_tex.ytd"), "no archetype named wrong"),
            (
                "visor",
                Some("wrong.ytd"),
                "does not reference texture dictionary wrong",
            ),
            ("visor", None, "Attach the matching YTD"),
        ] {
            let error =
                validate_fps_mask_archetype(&ytyp, model, texture.map(Path::new)).unwrap_err();
            assert!(format!("{error:#}").contains(message));
        }
        fs::write(&ytyp, fps_mask_archetype_fixture("visor", None)?)?;
        validate_fps_mask_archetype(&ytyp, "visor", None)?;
        Ok(())
    }

    #[test]
    fn ytyp_rejects_broken_archetype_links_and_meta_pointers() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let ytyp = dir.path().join("mask.ytyp");
        let record = 288 + 16;
        for (offset, value, message) in [
            (record + 108, 3u32, "standalone drawable"),
            (
                record + 112,
                pack::hash("other"),
                "links a different drawable asset",
            ),
            (176 + 16, 0, "Invalid YTYP META block ID"),
            (176 + 16, (0x200 << 12) | 3, "Truncated YTYP META data"),
        ] {
            let mut data = fixture_system("visor", None);
            data[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
            fs::write(&ytyp, fixture_resource(&data)?)?;
            let error = validate_fps_mask_archetype(&ytyp, "visor", None).unwrap_err();
            assert!(format!("{error:#}").contains(message));
        }
        Ok(())
    }

    #[test]
    #[ignore = "Set VCLOTH_MASK_YTYP, VCLOTH_MASK_MODEL and optional VCLOTH_MASK_YTD to authored Legacy assets"]
    fn verifies_existing_legacy_ytyp() -> Result<()> {
        let ytyp = std::env::var("VCLOTH_MASK_YTYP")?;
        let model = std::env::var("VCLOTH_MASK_MODEL")?;
        let texture = std::env::var("VCLOTH_MASK_YTD").ok();
        validate_fps_mask_archetype(Path::new(&ytyp), &model, texture.as_deref().map(Path::new))
    }
}
