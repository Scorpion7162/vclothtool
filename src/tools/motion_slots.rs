//! Self-contained fitting shortcuts and named motion presets. Each file contains
//! the clip index, normalised playback phase and the original dictionary or a versioned built-in pose identifier.
use crate::preview::animation::{AnimationLibrary, FittingPose};
use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::Arc,
};

const LIMIT: u64 = 256 << 20;
const MAGIC: &[u8; 4] = b"VMS1";

#[derive(Clone)]
pub(crate) struct Source {
    data: Arc<Vec<u8>>,
    pub female: Option<bool>,
}

pub(super) fn location(female: bool, pose: FittingPose) -> Result<PathBuf> {
    let gender = if female { "female" } else { "male" };
    let name = match pose {
        FittingPose::Crouch => "crouch",
        FittingPose::Sit => "sit",
        _ => {
            anyhow::bail!("This pose uses named presets")
        }
    };
    Ok(crate::session_file()
        .context("Local settings unavailable")?
        .with_file_name(format!("{gender}-{name}.motion")))
}

pub(super) fn directory(female: bool) -> Result<PathBuf> {
    let path = crate::session_file()
        .context("Local settings unavailable")?
        .with_file_name("Motions")
        .join(if female { "Female" } else { "Male" });
    fs::create_dir_all(&path)?;
    Ok(path)
}

// Read directory metadata once when the picker opens. A preset can hold a
// 256 MiB dictionary, so only open and validate the selected file.
pub(super) struct Preset {
    pub label: String,
    pub path: PathBuf,
    modified: Option<std::time::SystemTime>,
}

pub(super) fn catalogue(directory: &Path) -> Result<Vec<Preset>> {
    let mut entries = Vec::new();
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let path = entry.path();
        if !path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("vmotion"))
            || !entry.file_type()?.is_file()
        {
            continue;
        }
        let label = path
            .file_stem()
            .context("Missing preset name")?
            .to_string_lossy()
            .into_owned();
        entries.push(Preset {
            label,
            path,
            modified: entry.metadata()?.modified().ok(),
        });
    }
    entries.sort_by(|a, b| {
        b.modified
            .cmp(&a.modified)
            .then_with(|| a.label.cmp(&b.label))
    });
    Ok(entries)
}

pub(super) fn search<'a>(entries: &'a [Preset], query: &str) -> Vec<(&'a str, usize)> {
    let query = query.trim().to_lowercase();
    let words: Vec<_> = query.split_whitespace().collect();
    let mut results = Vec::new();
    for (index, entry) in entries.iter().enumerate() {
        let name = entry.label.to_lowercase();
        if words.iter().all(|w| name.contains(w)) {
            results.push((entry.label.as_str(), index));
        }
    }
    if !query.is_empty() {
        results.sort_by_key(|(name, _)| {
            let name = name.to_lowercase();
            (name != query, !name.starts_with(&query))
        });
    }
    results
}

fn preset_magic(female: bool) -> &'static [u8; 4] {
    if female { b"VMF1" } else { b"VMM1" }
}

pub(super) fn reset(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        result => Ok(result?),
    }
}

pub(crate) struct Saved {
    pub source: Source,
    pub library: AnimationLibrary,
    pub index: usize,
    pub phase: f32,
}

fn digest(header: &[u8], data: &[u8]) -> [u8; 32] {
    Sha256::new()
        .chain_update(header)
        .chain_update(data)
        .finalize()
        .into()
}

const FITTING: [(FittingPose, &[u8]); 7] = [
    (FittingPose::Crouch, b"VCT-pose1:crouch"),
    (FittingPose::Sit, b"VCT-pose1:sit"),
    (FittingPose::ReachForward, b"VCT-pose1:reach-forward"),
    (FittingPose::ReachOverhead, b"VCT-pose1:reach-overhead"),
    (FittingPose::TorsoTwist, b"VCT-pose1:torso-twist"),
    (FittingPose::CrouchedIdle, b"VCT-pose1:crouched-idle"),
    (FittingPose::SeatedIdle, b"VCT-pose1:seated-idle"),
];

impl Source {
    pub fn fitting(female: bool, pose: FittingPose) -> Self {
        let (_, tag) = FITTING
            .iter()
            .find(|(kind, _)| *kind == pose)
            .expect("registered pose");
        Self {
            data: Arc::new(tag.to_vec()),
            female: Some(female),
        }
    }

    pub fn bundled(female: bool) -> Self {
        Self {
            data: Arc::new(AnimationLibrary::bundled_bytes(female).to_vec()),
            female: Some(female),
        }
    }

    pub fn import(path: &Path) -> Result<(AnimationLibrary, Option<Self>)> {
        let file = fs::File::open(path)?;
        // Keep ordinary playback available for unusually large dictionaries.
        if file.metadata()?.len() > LIMIT {
            return Ok((AnimationLibrary::open(path)?, None));
        }
        let mut data = Vec::new();
        file.take(LIMIT + 1).read_to_end(&mut data)?;
        ensure!(data.len() as u64 <= LIMIT, "Dictionary grew during import");
        let library = AnimationLibrary::from_dictionary(&data)?;
        Ok((
            library,
            Some(Self {
                data: Arc::new(data),
                female: None,
            }),
        ))
    }

    pub fn save(&self, path: &Path, index: usize, phase: f32) -> Result<()> {
        self.write(path, index, phase, MAGIC, true)
    }

    pub fn save_preset(&self, path: &Path, female: bool, index: usize, phase: f32) -> Result<()> {
        self.write(path, index, phase, preset_magic(female), true)
    }

    pub fn save_new(&self, path: &Path, female: bool, index: usize, phase: f32) -> Result<()> {
        self.write(path, index, phase, preset_magic(female), false)
    }

    fn write(
        &self,
        path: &Path,
        index: usize,
        phase: f32,
        magic: &[u8; 4],
        replace: bool,
    ) -> Result<()> {
        ensure!(
            magic == MAGIC
                || path
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("vmotion")),
            "Choose a .vmotion filename"
        );
        ensure!((0.0..=1.0).contains(&phase), "Invalid playback position");
        let parent = path.parent().context("Missing settings directory")?;
        if replace {
            fs::create_dir_all(parent)?;
        }
        let mut file = tempfile::NamedTempFile::new_in(parent)?;
        let mut header = [0u8; 12];
        header[..4].copy_from_slice(magic);
        header[4..8].copy_from_slice(&u32::try_from(index)?.to_le_bytes());
        header[8..12].copy_from_slice(&phase.to_le_bytes());
        file.write_all(&header)?;
        file.write_all(&digest(&header, &self.data))?;
        file.write_all(&self.data)?;
        file.as_file().sync_all()?;
        if replace {
            file.persist(path)?;
        } else {
            crate::progress::begin_commit()?;
            file.persist_noclobber(path)?;
        }
        Ok(())
    }

    pub fn recall(path: &Path, female: bool) -> Result<Option<Saved>> {
        Self::read(path, female, MAGIC)
    }

    pub fn open_preset(path: &Path, female: bool) -> Result<Saved> {
        Self::read(path, female, preset_magic(female))?.context("Motion preset no longer exists")
    }

    fn read(path: &Path, female: bool, magic: &[u8; 4]) -> Result<Option<Saved>> {
        let mut file = match fs::File::open(path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            other => other?,
        };
        let mut header = [0; 12];
        let mut expected = [0; 32];
        file.read_exact(&mut header)?;
        file.read_exact(&mut expected)?;
        if magic != MAGIC && &header[..4] == preset_magic(!female) {
            anyhow::bail!(
                "Select a {} garment to open this motion preset",
                if female { "male" } else { "female" }
            );
        }
        ensure!(&header[..4] == magic, "Unknown motion file");
        let mut data = Vec::new();
        file.take(LIMIT + 1).read_to_end(&mut data)?;
        ensure!(
            data.len() as u64 <= LIMIT && digest(&header, &data) == expected,
            "Damaged motion shortcut"
        );
        let index = u32::from_le_bytes(header[4..8].try_into()?) as usize;
        let phase = f32::from_le_bytes(header[8..12].try_into()?);
        let library = match FITTING.iter().find(|(_, tag)| *tag == data.as_slice()) {
            Some((pose, _)) if magic != MAGIC => AnimationLibrary::pose(*pose),
            _ => AnimationLibrary::from_dictionary(&data)?,
        };
        ensure!(
            index < library.clips().len() && (0.0..=1.0).contains(&phase),
            "Invalid motion shortcut"
        );
        Ok(Some(Saved {
            source: Self {
                data: Arc::new(data),
                female: Some(female),
            },
            library,
            index,
            phase,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn browse_saved_frames_by_name_and_revalidate_on_open() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let source = Source::fitting(true, FittingPose::SeatedIdle);
        for name in ["Jacket cuff", "Jacket cuff left", "Été_cuff-right"] {
            source.save_preset(&dir.path().join(format!("{name}.VMOTION")), true, 0, 0.375)?;
        }
        fs::create_dir(dir.path().join("folder.vmotion"))?;
        fs::write(dir.path().join("scratch.motion"), b"unrelated")?;
        let list = catalogue(dir.path())?;
        assert_eq!(list.len(), 3);
        assert_eq!(search(&list, "jacket cuff")[0].0, "Jacket cuff");
        assert_eq!(search(&list, "cuff ÉTÉ").len(), 1);
        let (_, index) = search(&list, "LEFT jacket")[0];
        let path = &list[index].path;
        assert_eq!(Source::open_preset(path, true)?.phase, 0.375);
        assert!(Source::open_preset(path, false).is_err());
        fs::remove_file(path)?;
        assert!(Source::open_preset(path, true).is_err());
        assert!(search(&catalogue(dir.path())?, "left").is_empty());
        Ok(())
    }

    #[test]
    fn fitting_frames_restore_the_right_cycle_without_a_dictionary() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("fit.vmotion");
        for female in [false, true] {
            for (pose, _) in FITTING {
                Source::fitting(female, pose).save_preset(&path, female, 0, 0.625)?;
                let saved = Source::open_preset(&path, female)?;
                assert_eq!(
                    saved.library.clips()[saved.index].fitting_pose(),
                    Some(pose)
                );
                assert_eq!(saved.phase, 0.625);
                assert!(Source::open_preset(&path, !female).is_err());
                assert!(Source::recall(&path, female).is_err());
            }
        }
        Ok(())
    }

    #[test]
    fn named_presets_restore_independent_frames_and_reject_wrong_gender() -> Result<()> {
        let temp = tempfile::tempdir()?;
        for female in [false, true] {
            let (library, index) = AnimationLibrary::bundled_library(female)?;
            let source = Source::bundled(female);
            for phase in [0.25, 0.875] {
                source.save_preset(
                    &temp.path().join(format!("{phase}.vmotion")),
                    female,
                    *index,
                    phase,
                )?;
            }
            for phase in [0.25, 0.875] {
                let path = temp.path().join(format!("{phase}.vmotion"));
                assert!(Source::open_preset(&path, !female).is_err());
                let saved = Source::open_preset(&path, female)?;
                assert_eq!(saved.phase, phase);
                assert_eq!(
                    saved.library.clips()[saved.index].name(),
                    library.clips()[*index].name()
                );
                let mut bytes = fs::read(&path)?;
                bytes[44] ^= 1;
                fs::write(&path, bytes)?;
                assert!(Source::open_preset(&path, female).is_err());
            }
            assert!(
                source
                    .save_preset(&temp.path().join("original.ycd"), female, *index, 0.5)
                    .is_err()
            );
        }
        Ok(())
    }

    #[test]
    fn saved_frame_survives_removed_source_and_switches_off_on_gender_change() -> Result<()> {
        let temp = tempfile::tempdir()?;
        for (female, _pose, file) in [
            (true, FittingPose::Crouch, "move_f@generic.ycd"),
            (false, FittingPose::Sit, "move_m@generic.ycd"),
        ] {
            let path = temp.path().join(file);
            fs::copy(Path::new("assets/motion").join(file), &path)?;
            let slot = temp.path().join("saved.motion");
            let (library, source) = Source::import(&path)?;
            let index = library
                .clips()
                .iter()
                .position(|clip| clip.name() == "run_up")
                .unwrap();
            let source = source.unwrap();
            source.save(&slot, index, 0.25)?;
            fs::remove_file(&path)?;
            source.save(&slot, index, 0.625)?;
            assert!(source.save(&slot, index, f32::NAN).is_err());
            let restored = Source::recall(&slot, female)?.unwrap();
            assert_eq!(restored.phase, 0.625);
            assert_eq!(restored.library.clips()[restored.index].name(), "run_up");
            let mut state = super::super::State {
                library: Some(restored.library),
                motion_source: Some(restored.source),
                phase: Some(restored.phase),
                clip: restored.index,
                ..Default::default()
            };
            let mut row = crate::pack::Item {
                gender: if female { "female" } else { "male" }.into(),
                ..Default::default()
            };
            state.sync_asset(&row, 0);
            assert_eq!(state.phase, Some(0.625));
            row.gender = if female { "male" } else { "female" }.into();
            state.sync_asset(&row, 0);
            assert!(state.phase.is_none() && state.library.is_none());
            let mut corrupt = fs::read(&slot)?;
            corrupt[9] ^= 1;
            fs::write(&slot, corrupt)?;
            assert!(Source::recall(&slot, female).is_err());
            reset(&slot)?;
            assert!(Source::recall(&slot, female)?.is_none());
        }
        Ok(())
    }
}
