use super::{State, body_slot, pack, session_file, slot_name};
use anyhow::{Context, Result, ensure};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

#[derive(serde::Serialize, serde::Deserialize)]
struct Choice {
    model: PathBuf,
    texture: Option<PathBuf>,
    #[serde(default)]
    model_hash: Option<[u8; 32]>,
    #[serde(default)]
    texture_hash: Option<[u8; 32]>,
}

fn digest(path: &Path) -> Result<[u8; 32]> {
    use sha2::{Digest, Sha256};
    let mut hash = Sha256::new();
    std::io::copy(&mut fs::File::open(path)?, &mut hash)?;
    Ok(hash.finalize().into())
}

// Portable outfits extract into fresh folders and rename their textures.
// Never reopen a path from preferences, only inspect the loaded candidates.
fn locate(
    paths: &[PathBuf],
    candidates: impl Iterator<Item = usize> + Clone,
    saved: &Path,
    hash: Option<[u8; 32]>,
) -> Option<usize> {
    if let Some(index) = candidates
        .clone()
        .find(|&n| paths[n] == saved && paths[n].is_file())
    {
        return Some(index);
    }
    let hash = hash?;
    let mut matches = candidates.filter(|&n| digest(&paths[n]).is_ok_and(|h| h == hash));
    let index = matches.next()?;
    matches.next().is_none().then_some(index)
}

type Defaults = BTreeMap<String, Choice>;

fn settings() -> Result<PathBuf> {
    Ok(session_file()
        .context("Local settings unavailable")?
        .with_file_name("ped-defaults.json"))
}

fn read(path: &Path) -> Result<Defaults> {
    if !path.try_exists()? {
        return Ok(Defaults::new());
    }
    Ok(serde_json::from_reader(fs::File::open(path)?)?)
}

fn key(gender: &str, slot: &str) -> String {
    format!("{}:{slot}", gender.to_ascii_lowercase())
}

fn write(path: &Path, defaults: &Defaults) -> Result<()> {
    let parent = path.parent().context("Missing settings folder")?;
    fs::create_dir_all(parent)?;
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    serde_json::to_writer(&mut file, defaults)?;
    file.persist(path)?;
    Ok(())
}

fn replace_gender(path: &Path, gender: &str, slots: Defaults) -> Result<usize> {
    ensure!(
        gender.eq_ignore_ascii_case("female") || gender.eq_ignore_ascii_case("male"),
        "Choose a male or female ped first."
    );
    let mut defaults = read(path)?;
    let before = defaults.len();
    let prefix = key(gender, "");
    defaults.retain(|name, _| !name.starts_with(&prefix));
    let removed = before - defaults.len();
    if removed > 0 || !slots.is_empty() {
        defaults.extend(slots);
        write(path, &defaults)?;
    }
    Ok(removed)
}

impl State {
    pub(super) fn save_visible_defaults(&self, gender: &str) -> Result<String> {
        self.save_visible(&settings()?, gender)
    }

    pub(super) fn clear_body_defaults(&self, gender: &str) -> Result<String> {
        let count = replace_gender(&settings()?, gender, Defaults::new())?;
        Ok(format!("Cleared {count} {gender} slot defaults"))
    }

    fn save_visible(&self, path: &Path, gender: &str) -> Result<String> {
        let mut slots = Defaults::new();
        for (idx, model) in self.base.iter().enumerate() {
            let Some((sex, slot)) = body_slot(model) else {
                continue;
            };
            if self.hidden_bodies.contains(&idx)
                || (!sex.is_empty() && !sex.eq_ignore_ascii_case(gender))
            {
                continue;
            }
            let name = key(gender, slot);
            ensure!(
                !slots.contains_key(&name),
                "Show only one {} mesh before saving defaults.",
                slot_name(slot)
            );
            slots.insert(name, self.body_choice(idx, model)?);
        }
        let count = slots.len();
        ensure!(count > 0, "Show a numbered {gender} ped mesh first.");
        replace_gender(path, gender, slots)?;
        Ok(format!("Saved {count} {gender} slot defaults"))
    }

    pub(super) fn save_body_default(&self, idx: usize, gender: &str) -> Result<String> {
        self.save_slot(&settings()?, idx, gender)
    }

    pub(super) fn clear_slot_default(&self, idx: usize, gender: &str) -> Result<String> {
        self.clear_slot(&settings()?, idx, gender)
    }

    fn clear_slot(&self, path: &Path, idx: usize, gender: &str) -> Result<String> {
        let model = self.base.get(idx).context("Missing body mesh")?;
        let (sex, slot) = body_slot(model).context("Choose a numbered ped mesh")?;
        let sex = if sex.is_empty() { gender } else { sex };
        let mut defaults = read(path)?;
        if defaults.remove(&key(sex, slot)).is_none() {
            return Ok(format!("No saved {sex} {} default", slot_name(slot)));
        }
        write(path, &defaults)?;
        Ok(format!("Cleared {sex} {} default", slot_name(slot)))
    }

    fn save_slot(&self, path: &Path, idx: usize, gender: &str) -> Result<String> {
        let model = self.base.get(idx).context("Missing body mesh")?;
        let (sex, slot) = body_slot(model).context("Choose a numbered ped mesh")?;
        let sex = if sex.is_empty() { gender } else { sex };
        let mut defaults = read(path)?;
        defaults.insert(key(sex, slot), self.body_choice(idx, model)?);
        write(path, &defaults)?;
        Ok(format!("Saved {sex} {} default", slot_name(slot)))
    }

    fn body_choice(&self, idx: usize, model: &Path) -> Result<Choice> {
        let texture = self.body_textures.get(&idx).and_then(|files| {
            files
                .get(self.body_choices.get(&idx).copied().unwrap_or(0))
                .cloned()
        });
        Ok(Choice {
            model_hash: Some(digest(model)?),
            texture_hash: texture.as_deref().map(digest).transpose()?,
            model: model.to_owned(),
            texture,
        })
    }

    pub(super) fn restore_body_defaults(
        &mut self,
        items: &[pack::Item],
        index: usize,
    ) -> Result<String> {
        self.restore_slots(read(&settings()?)?, items, index)
    }

    fn restore_slots(
        &mut self,
        defaults: Defaults,
        items: &[pack::Item],
        index: usize,
    ) -> Result<String> {
        let active = items.get(index).context("Select a garment first")?;
        let mut worn = self.preview_rows();
        worn.insert(index);
        let mut applied = 0;
        let mut missing = Vec::new();
        let mut kept = 0;
        for slot in pack::SLOTS {
            let Some(choice) = defaults.get(&key(&active.gender, slot)) else {
                continue;
            };
            let variants = self
                .base
                .iter()
                .enumerate()
                .filter_map(|(idx, path)| {
                    let (gender, component) = body_slot(path)?;
                    (component == slot
                        && (gender.is_empty() || gender.eq_ignore_ascii_case(&active.gender)))
                    .then_some(idx)
                })
                .collect::<Vec<_>>();
            if worn.iter().filter_map(|&i| items.get(i)).any(|item| {
                !item.reserved_drawable && item.gender == active.gender && item.slot == slot
            }) {
                self.hidden_bodies.extend(variants);
                kept += 1;
                continue;
            }
            // Preferences only select among meshes and dictionaries already supplied.
            let Some(idx) = locate(
                &self.base,
                variants.iter().copied(),
                &choice.model,
                choice.model_hash,
            ) else {
                missing.push(format!("{} mesh", slot_name(slot)));
                continue;
            };
            if let Some(texture) = &choice.texture {
                let Some(n) = self
                    .body_textures
                    .get(&idx)
                    .and_then(|files| locate(files, 0..files.len(), texture, choice.texture_hash))
                else {
                    missing.push(format!("{} texture", slot_name(slot)));
                    continue;
                };
                self.body_choices.insert(idx, n);
            } else {
                self.body_choices.remove(&idx);
            }
            self.hidden_bodies.extend(variants);
            self.hidden_bodies.remove(&idx);
            applied += 1;
        }
        ensure!(
            applied + kept + missing.len() > 0,
            "Set a slot default for this gender first."
        );
        if applied > 0 {
            self.only_active = false;
        }
        let mut summary = format!(
            "{applied} restored · {kept} equipped · {} missing",
            missing.len()
        );
        if !missing.is_empty() {
            summary.push_str(" · ");
            summary.push_str(&missing.join(", "));
        }
        Ok(summary)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visible_defaults_replace_and_clear_one_gender_only() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("defaults.json");
        let mut state = State::default();
        let models = [
            "mp_m_freemode_01^hair_001_u.ydd",
            "mp_f_freemode_01^hair_002_u.ydd",
            "mp_f_freemode_01^hair_003_u.ydd",
            "p_head_001.ydd",
            "custom.obj",
            "uppr_001_u.ydd",
        ]
        .map(|name| dir.path().join(name));
        for model in &models {
            fs::write(model, b"mesh")?;
        }
        state.add_bodies(models.to_vec())?;
        let skins = ["red.ytd", "blue.ytd"].map(|name| dir.path().join(name));
        fs::write(&skins[1], b"blue")?;
        state.body_textures.insert(1, skins.to_vec());
        state.body_choices.insert(1, 1);
        state.save_slot(&path, 0, "male")?;
        state.save_slot(&path, 5, "female")?;
        state.hidden_bodies.insert(5);
        state.save_visible(&path, "Female")?;
        let saved = read(&path)?;
        assert_eq!(saved.len(), 3);
        assert_eq!(saved["male:hair"].model, models[0]);
        assert_eq!(saved["female:hair"].model, models[1]);
        assert_eq!(saved["female:hair"].texture.as_ref(), Some(&skins[1]));
        assert_eq!(saved["female:p_head"].model, models[3]);
        assert_eq!(replace_gender(&path, "female", Defaults::new())?, 2);
        let remaining = read(&path)?;
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining["male:hair"].model, models[0]);
        Ok(())
    }

    #[test]
    fn clear_slot_preserves_other_defaults_and_missing_file() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("defaults.json");
        let mut state = State::default();
        let models = ["hair_001_u.ydd", "uppr_001_u.ydd"].map(|n| dir.path().join(n));
        for model in &models {
            fs::write(model, b"mesh")?;
        }
        state.add_bodies(models.to_vec())?;
        state.clear_slot(&path, 0, "female")?;
        assert!(!path.exists());
        state.save_slot(&path, 0, "female")?;
        state.save_slot(&path, 1, "female")?;
        state.save_slot(&path, 0, "male")?;
        state.clear_slot(&path, 0, "female")?;
        let remaining = read(&path)?;
        assert!(!remaining.contains_key("female:hair"));
        assert!(remaining.contains_key("female:uppr"));
        assert!(remaining.contains_key("male:hair"));
        let before = fs::read(&path)?;
        assert!(state.clear_slot(&path, 99, "female").is_err());
        assert_eq!(fs::read(&path)?, before);
        Ok(())
    }

    #[test]
    fn failed_visible_save_leaves_previous_defaults_intact() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("defaults.json");
        let mut state = State::default();
        let models =
            ["hair_001_u.ydd", "mp_f_freemode_01^hair_002_u.ydd"].map(|name| dir.path().join(name));
        for model in &models {
            fs::write(model, b"mesh")?;
        }
        state.add_bodies(models.to_vec())?;
        state.save_slot(&path, 0, "female")?;
        let before = fs::read(&path)?;
        assert!(state.save_visible(&path, "female").is_err());
        state.hidden_bodies = [0, 1].into();
        assert!(state.save_visible(&path, "female").is_err());
        state.hidden_bodies.remove(&0);
        state
            .body_textures
            .insert(0, vec![dir.path().join("missing.ytd")]);
        assert!(state.save_visible(&path, "female").is_err());
        assert_eq!(fs::read(&path)?, before);
        Ok(())
    }

    #[test]
    fn defaults_restore_free_slots_and_preserve_worn_top() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("defaults.json");
        let mut state = State::default();
        state.add_bodies(
            [
                "hair_001_u.ydd",
                "hair_002_u.ydd",
                "uppr_000_u.ydd",
                "p_head_001.ydd",
                "jbib_004_u.ydd",
            ]
            .map(|name| dir.path().join(name))
            .to_vec(),
        )?;
        state
            .body_textures
            .insert(0, vec![dir.path().join("a.ytd"), dir.path().join("b.ytd")]);
        for file in state.base.iter().chain(&state.body_textures[&0]) {
            fs::write(file, file.to_string_lossy().as_bytes())?;
        }
        state.body_choices.insert(0, 1);
        for idx in [0, 2, 3, 4] {
            state.save_slot(&path, idx, "female")?;
        }
        state.hidden_bodies = [0, 2, 3].into();
        state.body_choices.insert(0, 0);
        state.selected.insert(1);
        state.variations.insert(1, 1);
        let items = ["lowr", "jbib"].map(|slot| pack::Item {
            slot: slot.into(),
            gender: "female".into(),
            textures: vec!["red".into(), "blue".into()],
            ..Default::default()
        });
        state.restore_slots(read(&path)?, &items, 0)?;
        assert_eq!(state.hidden_bodies, [1, 4].into());
        assert_eq!(state.body_choices[&0], 1);
        assert_eq!(state.preview_variation(&items, 1), 1);
        assert!(state.selected.contains(&1));
        Ok(())
    }

    #[test]
    fn reloaded_look_recovers_unique_model_and_renamed_texture() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("defaults.json");
        let mut state = State::default();
        let first = tempfile::tempdir()?;
        let model = first.path().join("hair_001_u.ydd");
        let skin = first.path().join("brown.ytd");
        fs::write(&model, b"hair")?;
        fs::write(&skin, b"brown")?;
        state.add_bodies(vec![model])?;
        state.body_textures.insert(0, vec![skin]);
        state.save_slot(&path, 0, "female")?;
        drop(first);

        let mut reloaded = State::default();
        let model = dir.path().join("hair_001_u.ydd");
        fs::write(&model, b"hair")?;
        reloaded.add_bodies(vec![model])?;
        let files = ["texture-0-0.ytd", "texture-0-1.ytd"].map(|name| dir.path().join(name));
        fs::write(&files[0], b"black")?;
        fs::write(&files[1], b"brown")?;
        reloaded.body_textures.insert(0, files.to_vec());
        let items = [pack::Item {
            gender: "female".into(),
            slot: "jbib".into(),
            ..Default::default()
        }];
        reloaded.restore_slots(read(&path)?, &items, 0)?;
        assert_eq!(reloaded.body_choices[&0], 1);
        fs::write(&files[0], b"brown")?;
        reloaded.body_choices.insert(0, 0);
        reloaded.hidden_bodies.insert(0);
        let status = reloaded.restore_slots(read(&path)?, &items, 0)?;
        assert!(status.contains("1 missing · Hair texture"));
        assert_eq!(reloaded.body_choices[&0], 0);
        assert!(reloaded.hidden_bodies.contains(&0));
        Ok(())
    }
}
