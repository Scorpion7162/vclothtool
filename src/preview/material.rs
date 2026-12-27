//! Legacy ShaderFX and ShaderParametersBlock layout checked against CodeWalker
//! CodeWalker.Core/GameFiles/Resources/Drawable.cs and a local Legacy garment.
use super::Resource;
use anyhow::{Context, Result, ensure};
use std::{io::Write, path::Path};

pub struct Material {
    pub values: Vec<[f32; 2]>,
    header: [u8; 16],
    resource: Resource,
    slots: Vec<[usize; 2]>,
}

// Jenkins hashes of specularIntensityMult and specularFalloffMult (lowercase).
const HASHES: [usize; 2] = [0xf418334f, 0x87744680];

type ShaderParameters = (Vec<[f32; 2]>, Vec<[usize; 2]>);

pub(super) fn parameters(file: &Resource, header: [u8; 16]) -> Result<ShaderParameters> {
    ensure!(
        header[4..8] == 165u32.to_le_bytes(),
        "Shader editing requires Legacy YDD version 165"
    );
    let b = file.buffers();
    let mut slots = Vec::new();
    let mut values = Vec::new();
    for drawable in b.list(0x30)? {
        let group = b.ptr(drawable + 0x10)?;
        for shader in b.list(group + 0x10)? {
            ensure!(slots.len() < 512, "Too many shaders");
            let start = b.ptr(shader)?;
            let n = b.read::<1>(shader + 16)?[0] as usize;
            let hashes = start + b.short(shader + 20)?;
            ensure!(
                hashes + 4 * n <= file.1 && hashes >= start + n * 16,
                "Invalid Legacy parameter block"
            );
            let mut slot = [0; 2];
            let mut cursor = start + 16 * n;
            for i in 0..n {
                let at = start + i * 16;
                let count = b.read::<1>(at)?[0] as usize;
                let hash = b.word(hashes + 4 * i)?;
                if let Some(k) = HASHES.iter().position(|&h| h == hash) {
                    ensure!(
                        slot[k] == 0
                            && count == 1
                            && b.ptr(at + 8)? == cursor
                            && cursor + 16 <= hashes,
                        "Unsupported specular parameter layout"
                    );
                    slot[k] = cursor;
                }
                cursor += 16 * count;
            }
            ensure!(
                cursor == hashes && !slot.contains(&0),
                "Shader lacks supported specular parameters"
            );
            let pair = [b.float(slot[0])?, b.float(slot[1])?];
            ensure!(
                !slots
                    .iter()
                    .any(|prev: &[usize; 2]| prev.contains(&slot[0]) || prev.contains(&slot[1])),
                "Shared shader data cannot be edited separately"
            );
            values.push(pair);
            slots.push(slot);
        }
    }
    ensure!(!values.is_empty(), "No Legacy shader found");
    Ok((values, slots))
}

impl Material {
    pub fn open(path: &Path) -> Result<Self> {
        let (resource, header) = Resource::with_header(path)?;
        let (values, slots) = parameters(&resource, header)?;
        Ok(Self {
            resource,
            header,
            slots,
            values,
        })
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        ensure!(
            path.extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("ydd")),
            "Choose a YDD output"
        );
        ensure!(
            self.values.len() == self.slots.len(),
            "Shader count changed. Reload the model."
        );
        let mut data = self.resource.0.clone();
        for (&[a, b], &[intensity, falloff]) in self.slots.iter().zip(&self.values) {
            ensure!(
                (0.0..1e12).contains(&intensity) && (0.0..1e12).contains(&falloff),
                "Invalid specular values"
            );
            data[a..a + 4].copy_from_slice(&intensity.to_le_bytes());
            data[b..b + 4].copy_from_slice(&falloff.to_le_bytes());
        }
        let mut out =
            tempfile::NamedTempFile::new_in(path.parent().context("Missing YDD folder")?)?;
        out.write_all(&self.header)?;
        let mut writer =
            flate2::write::DeflateEncoder::new(&mut out, flate2::Compression::default());
        writer.write_all(&data)?;
        writer.finish()?;
        out.persist_noclobber(path)
            .context("Save as a new YDD, keeping originals intact")?;
        Ok(())
    }
}

#[test]
#[ignore = "Set VCLOTH_YDD to an owned Legacy version 165 garment with multiple shaders"]
fn legacy_specular() -> Result<()> {
    use super::Preview;
    let path = std::path::PathBuf::from(std::env::var_os("VCLOTH_YDD").context("Set VCLOTH_YDD")?);
    let original = std::fs::read(&path)?;
    let mut m = Material::open(&path)?;
    let before = Preview::load(&path, None)?.render(0., 0., 1., 256, 256);
    assert!(m.values.len() > 1);
    m.values[0][0] += 1.;
    m.values[0][1] = if m.values[0][1] == 8. { 16. } else { 8. };
    let dir = tempfile::tempdir()?;
    let dest = dir.path().join("edited.ydd");
    m.save(&dest)?;
    assert!(m.save(&dest).is_err());
    let mut reopened = Material::open(&dest)?;
    assert_eq!(m.values, reopened.values);
    assert_eq!(m.header, reopened.header);
    for offset in m.slots[0] {
        reopened.resource.0[offset..offset + 4].copy_from_slice(&m.resource.0[offset..offset + 4]);
    }
    assert_eq!(m.resource.0, reopened.resource.0);
    let view = Preview::load(&dest, None)?;
    assert_eq!(view.shine_values, m.values);
    assert!(before != view.render(0., 0., 1., 256, 256));
    assert!(std::fs::read(path)? == original);
    Ok(())
}
