use super::Item;
use anyhow::{Context, Result, ensure};
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Asset {
    Model,
    AddAlternate,
    AddTexture,
    Texture(usize),
    Alternate(usize),
    Physics,
}

/// Change only the requested file reference. Slot numbers and variation links
/// depend on the existing order, including the ordering of alternate models.
pub(crate) fn replace(item: &mut Item, asset: Asset, path: &Path) -> Result<()> {
    assign(item, asset, path, false)
}

impl Item {
    /// Keep the returned directory alive until the project has copied its assets.
    pub(crate) fn replace_variation(
        &mut self,
        index: usize,
        path: &Path,
        entry: Option<usize>,
    ) -> Result<Option<tempfile::TempDir>> {
        use crate::texture::TextureEditor;
        let template = Path::new(
            self.textures
                .get(index)
                .context("Texture slot out of range")?,
        );
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        if ext == "ytd" {
            ensure!(
                entry.is_none(),
                "A YTD replaces the entire dictionary. Omit entry."
            );
            replace(self, Asset::Texture(index), path)?;
            return Ok(None);
        }
        ensure!(
            matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "dds"),
            "Choose a YTD, PNG, JPEG or DDS."
        );
        let entries = TextureEditor::entries(template)
            .context("Open the current texture dictionary or replace it with a YTD.")?;
        ensure!(
            entry.is_some() || entries.len() == 1,
            "Multiple textures in this YTD. Select an entry in Texture or supply entry in replace_texture."
        );
        let entry = entry.unwrap_or(0);
        ensure!(entry < entries.len(), "Texture entry out of range");
        let generated = tempfile::tempdir()?;
        let output = generated.path().join(format!("variation_{index:03}.ytd"));
        TextureEditor::import_variation(template, entry, path, &output)?;
        replace(self, Asset::Texture(index), &output)?;
        Ok(Some(generated))
    }

    pub fn attach_variation(
        &mut self,
        path: &Path,
        fill: bool,
        allow_split: bool,
    ) -> Result<usize> {
        if fill && let Some(&idx) = self.reserved_textures.first() {
            replace(self, Asset::Texture(idx), path)?;
            return Ok(idx);
        }
        let index = self.textures.len();
        append_variation(self, path, allow_split)?;
        Ok(index)
    }
}

pub(crate) fn append_variation(item: &mut Item, path: &Path, addon: bool) -> Result<()> {
    assign(item, Asset::AddTexture, path, addon)
}

fn assign(item: &mut Item, asset: Asset, path: &Path, allow_split: bool) -> Result<()> {
    let ext = match asset {
        Asset::AddAlternate => {
            ensure!(item.alternates.len() < 255, "Too many alternate models");
            ensure!(
                item.alternates.is_empty() || !item.slot.starts_with("p_"),
                "Props support only one alternate"
            );
            "ydd"
        }
        Asset::AddTexture => {
            ensure!(
                allow_split || item.textures.len() < 26,
                "Replacement garments support at most 26 textures."
            );
            "ytd"
        }
        Asset::Model => "ydd",
        Asset::Texture(i) => {
            ensure!(i < item.textures.len(), "Texture variation out of range");
            "ytd"
        }
        Asset::Alternate(i) => {
            ensure!(i < item.alternates.len(), "Alternate model out of range");
            "ydd"
        }
        Asset::Physics => "yld",
    };
    let absolute = std::path::absolute(path)?;
    ensure!(absolute.is_file(), "Choose an existing .{ext} file");
    let name = absolute.to_str().context("Invalid replacement path")?;
    crate::audit::resource(name, ext)?;
    let resolved = absolute.canonicalize()?;
    for current in std::iter::once(&item.model)
        .chain(&item.alternates)
        .chain(&item.textures)
        .chain(&item.physics)
    {
        // A missing old reference must remain repairable.
        ensure!(
            !Path::new(current)
                .canonicalize()
                .is_ok_and(|p| p == resolved),
            "This file is already assigned to the garment"
        );
    }
    match asset {
        Asset::Model | Asset::AddAlternate | Asset::Alternate(_) => {
            ensure!(
                !crate::preview::Preview::available_lods(&absolute)?.is_empty(),
                "No drawable levels in this YDD"
            );
        }
        Asset::AddTexture | Asset::Texture(_) => {
            ensure!(
                !crate::texture::TextureEditor::entries(&absolute)?.is_empty(),
                "Empty texture dictionary"
            );
        }
        Asset::Physics => {
            // The app copies cloth simulation files without interpreting their records.
            crate::preview::Resource::open(&absolute)?;
        }
    }

    match asset {
        Asset::AddTexture => item.textures.push(name.to_owned()),
        Asset::AddAlternate => item.alternates.push(name.to_owned()),
        Asset::Model => {
            item.model = name.to_owned();
            item.reserved_drawable = false;
        }
        Asset::Texture(i) => {
            item.textures[i] = name.to_owned();
            item.reserved_textures.remove(&i);
            item.texture_gaps.remove(&i);
        }
        Asset::Alternate(i) => item.alternates[i] = name.to_owned(),
        Asset::Physics => item.physics = Some(name.to_owned()),
    }
    Ok(())
}

impl Item {
    pub fn reserve_texture(
        &mut self,
        template: usize,
        append: bool,
        dir: &Path,
        addon: bool,
    ) -> Result<usize> {
        let source = self
            .textures
            .get(template)
            .context("Attach a Legacy YTD first.")?;
        let idx = if append {
            self.textures.len()
        } else {
            template
        };
        ensure!(
            addon || idx < 26,
            "Replacement garments support at most 26 textures."
        );
        let dest = dir.join(format!("reserved_{}.ytd", uuid::Uuid::new_v4()));
        crate::texture::reserve_variation(Path::new(source), &dest)?;
        if append {
            append_variation(self, &dest, addon)?;
        } else {
            replace(self, Asset::Texture(idx), &dest)?;
            self.build_ytd_limits.remove(&idx);
            self.build_ytd_encoding.remove(&idx);
            self.set_first_person_timecycle(idx, None)?;
        }
        self.reserved_textures.insert(idx);
        Ok(idx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, path::PathBuf};

    #[test]
    fn invalid_replacements_leave_item_intact() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut item = Item {
            model: "lost.ydd".into(),
            textures: vec!["lost.ytd".into()],
            alternates: vec!["lost_alt.ydd".into()],
            ..Default::default()
        };
        let before = serde_json::to_value(&item)?;
        for (kind, ext) in [
            (Asset::Model, "ydd"),
            (Asset::Texture(0), "ytd"),
            (Asset::Alternate(0), "ydd"),
            (Asset::Physics, "yld"),
        ] {
            let path = dir.path().join(format!("bad.{ext}"));
            fs::write(&path, b"RSC7garbage payload")?;
            assert!(replace(&mut item, kind, &path).is_err());
            assert_eq!(serde_json::to_value(&item)?, before);
        }
        Ok(())
    }

    #[test]
    #[ignore = "Requires VCLOTH_MATERIAL_YDD and VCLOTH_MATERIAL_YTD"]
    fn replacement_keeps_indices_and_links() -> Result<()> {
        let model = PathBuf::from(std::env::var("VCLOTH_MATERIAL_YDD")?);
        let texture = PathBuf::from(std::env::var("VCLOTH_MATERIAL_YTD")?);
        let dir = tempfile::tempdir()?;
        let alternate = dir.path().join("alternate.ydd");
        fs::copy(&model, &alternate)?;
        let mut item = Item {
            gender: "male".into(),
            slot: "p_eyes".into(),
            index: 19,
            model: "missing.ydd".into(),
            textures: vec!["a.ytd".into(), "b.ytd".into()],
            alternates: vec!["first.ydd".into(), "lost.ydd".into()],
            ..Default::default()
        };
        item.set_first_person_timecycle(1, Some(("glasses_blue", 0.4)))?;
        let mut additions = Item::default();
        replace(&mut additions, Asset::AddTexture, &texture)?;
        replace(&mut additions, Asset::AddAlternate, &alternate)?;
        assert_eq!(additions.textures.len(), 1);
        assert_eq!(additions.alternates.len(), 1);
        additions.textures = vec!["lost.ytd".into(); 26];
        additions.alternates = vec!["lost.ydd".into(); 255];
        assert!(replace(&mut additions, Asset::AddTexture, &texture).is_err());
        assert!(replace(&mut additions, Asset::AddAlternate, &alternate).is_err());
        let mut expected = item.clone();
        item.reserved_drawable = true;
        replace(&mut item, Asset::Model, &model)?;
        assert!(!item.reserved_drawable);
        item.reserved_textures.insert(1);
        assert_eq!(item.attach_variation(&texture, true, false)?, 1);
        assert!(item.reserved_textures.is_empty());
        replace(&mut item, Asset::Alternate(1), &alternate)?;
        expected.model = std::path::absolute(&model)?.display().to_string();
        expected.textures[1] = std::path::absolute(&texture)?.display().to_string();
        expected.alternates[1] = std::path::absolute(&alternate)?.display().to_string();
        assert!(replace(&mut item, Asset::Texture(0), &texture).is_err());
        assert!(replace(&mut item, Asset::Alternate(0), &model).is_err());
        assert!(replace(&mut item, Asset::Model, &texture).is_err());
        assert!(replace(&mut item, Asset::Texture(2), &texture).is_err());
        assert_eq!(serde_json::to_value(item)?, serde_json::to_value(expected)?);
        Ok(())
    }
}
