use super::{Project, Studio, preview::TextureQuality};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn portable_settings_exclude_identity_and_reject_assets() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("preset.json");
        let mut source = Project {
            texture_limit: Some(1024),
            map_limits: [Some(512), None, Some(4096)],
            mute_ytd_advice: true,
            mute_embedded_advice: true,
            addon: true,
            group_folders: true,
            review_duplicates: true,
            auto_compress_imports: true,
            ..Default::default()
        };
        source.details.author = "Creator".into();
        source.details.notes = "private notes".into();
        source.collection_name = "secret_pack".into();
        source.items.push(crate::pack::Item {
            model: "C:/private/model.ydd".into(),
            ..Default::default()
        });
        let preset = Preset {
            version: 1,
            settings: source.new_from_settings(),
            quality: TextureQuality::Adaptive,
            samples: 4,
            budget_mib: 512,
            auto_budget: true,
            native_motion: true,
            backdrop: crate::preview::Backdrop::Gray,
            transparent: true,
            uhd: true,
        };
        preset.save(&file)?;
        assert!(preset.save(&file).is_err());
        let text = std::fs::read_to_string(&file)?;
        assert!(!text.contains("private") && !text.contains("secret_pack"));
        let read = Preset::read(&file)?;
        assert!(read.auto_budget && read.native_motion);
        assert_eq!(read.settings.texture_limit, Some(1024));
        assert_eq!(read.settings.map_limits, [Some(512), None, Some(4096)]);
        assert!(read.settings.mute_ytd_advice && read.settings.mute_embedded_advice);
        assert_eq!(read.settings.details.author, "Creator");
        assert!(read.settings.auto_compress_imports);
        assert!(read.settings.group_folders && read.settings.review_duplicates);
        assert_eq!(read.backdrop, crate::preview::Backdrop::Gray);
        assert_eq!(read.quality, TextureQuality::Adaptive);
        for (field, value) in [
            ("settings", serde_json::to_value(source)?),
            ("version", serde_json::json!(2)),
            ("samples", serde_json::json!(3)),
            ("budget_mib", serde_json::json!(0)),
            ("token", serde_json::json!("secret")),
        ] {
            let mut input = serde_json::to_value(&preset)?;
            input[field] = value;
            std::fs::write(&file, serde_json::to_vec(&input)?)?;
            assert!(Preset::read(&file).is_err(), "{field}");
        }
        let mut bytes = serde_json::to_vec(&preset)?;
        bytes.resize(65536, b' ');
        std::fs::write(&file, &bytes)?;
        Preset::read(&file)?;
        bytes.push(b' ');
        std::fs::write(&file, bytes)?;
        let error = Preset::read(&file)
            .err()
            .context("Accepted oversized preset")?;
        assert_eq!(error.to_string(), "Editor preset exceeds 64 KiB.");
        Ok(())
    }
}
use std::{
    io::Read,
    path::{Path, PathBuf},
};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Preset {
    version: u8,
    settings: Project,
    quality: TextureQuality,
    samples: u32,
    budget_mib: u32,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    auto_budget: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    native_motion: bool,
    #[serde(default)]
    backdrop: crate::preview::Backdrop,
    transparent: bool,
    uhd: bool,
}

impl Preset {
    pub fn capture(studio: &Studio) -> Self {
        Self::from_project(&studio.p, &studio.renderer, studio.transparent, studio.uhd)
    }

    pub(super) fn from_project(
        project: &Project,
        renderer: &crate::DesktopRenderer,
        transparent: bool,
        uhd: bool,
    ) -> Self {
        Self {
            version: 1,
            settings: project.new_from_settings(),
            quality: renderer.quality,
            samples: renderer.samples,
            budget_mib: renderer.budget_mib,
            auto_budget: renderer.auto_budget,
            native_motion: renderer.native_motion,
            backdrop: renderer.backdrop,
            transparent,
            uhd,
        }
    }

    pub(super) fn into_settings(self) -> Project {
        self.settings
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        ensure!(
            path.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("json")),
            "Choose a .json filename."
        );
        let mut temp =
            tempfile::NamedTempFile::new_in(path.parent().context("Missing preset folder")?)?;
        serde_json::to_writer_pretty(&mut temp, self)?;
        temp.as_file().sync_all()?;
        temp.persist_noclobber(path)
            .context("Choose a new preset filename")?;
        Ok(())
    }

    pub fn read(path: &Path) -> Result<Self> {
        let mut bytes = Vec::new();
        std::fs::File::open(path)?
            .take(65537)
            .read_to_end(&mut bytes)?;
        ensure!(bytes.len() <= 65536, "Editor preset exceeds 64 KiB.");
        let mut preset: Self = serde_json::from_slice(&bytes).context("Invalid editor preset")?;
        ensure!(preset.version == 1, "Unsupported editor preset version.");
        ensure!(
            matches!(preset.samples, 1 | 2 | 4)
                && matches!(preset.budget_mib, 128 | 256 | 512 | 1024),
            "Unsupported GPU settings."
        );
        // Project deserialization is data-only. Filter before resolving any paths.
        let clean = preset.settings.new_from_settings();
        ensure!(
            serde_json::to_value(&clean)? == serde_json::to_value(&preset.settings)?,
            "Editor presets cannot contain project assets or identity."
        );
        clean.details.validate()?;
        preset.settings = clean;
        Ok(preset)
    }

    pub fn create(self, studio: &mut Studio, path: PathBuf) -> Result<()> {
        studio.open_or_create(path, Some(self.settings))?;
        studio.renderer.quality = self.quality;
        studio.renderer.samples = self.samples;
        studio.renderer.budget_mib = self.budget_mib;
        studio.renderer.auto_budget = self.auto_budget;
        studio.renderer.native_motion = self.native_motion;
        studio.renderer.backdrop = self.backdrop;
        studio.transparent = self.transparent;
        studio.uhd = self.uhd;
        studio.message = "Preset applied. Import a clothing folder.".into();
        Ok(())
    }
}
