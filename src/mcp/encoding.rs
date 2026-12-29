use super::*;
use std::collections::{BTreeMap, BTreeSet};

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Edit {
    project: String,
    destination: std::path::PathBuf,
    items: Vec<usize>,
    auto_compress: Option<bool>,
    apply_map_limits: Option<bool>,
    texture: Option<usize>,
    embedded: Option<String>,
    alternate: Option<usize>,
    compression: Option<pack::Compression>,
    dimensions: Option<[u32; 2]>,
    mip_levels: Option<u8>,
    limit: Option<u32>,
    #[serde(default)]
    reset: bool,
    #[serde(default)]
    repair_missing: bool,
}

impl Edit {
    fn validate(&self) -> Result<()> {
        ensure!(
            !self.items.is_empty()
                && self.items.iter().collect::<BTreeSet<_>>().len() == self.items.len(),
            "Choose one or more distinct garments"
        );
        ensure!(
            self.texture.is_none() || self.embedded.is_none(),
            "Choose a variation or an embedded texture"
        );
        ensure!(
            self.embedded
                .as_ref()
                .is_none_or(|name| !name.trim().is_empty()),
            "Expected an embedded texture name"
        );
        ensure!(
            self.alternate.is_none()
                || (self.texture.is_none()
                    && (self.embedded.is_some() || self.limit.is_some() || self.reset)),
            "Choose a model limit or embedded entry for an alternate"
        );
        if self.repair_missing {
            ensure!(
                !self.reset
                    && self.auto_compress.is_none()
                    && self.apply_map_limits.is_none()
                    && self.texture.is_none()
                    && self.embedded.is_none()
                    && self.alternate.is_none()
                    && self.limit.is_none()
                    && self.compression.is_none()
                    && self.dimensions.is_none()
                    && self.mip_levels.is_none(),
                "Repair missing texture overrides separately from other edits"
            );
            return Ok(());
        }
        let encoding =
            self.compression.is_some() || self.dimensions.is_some() || self.mip_levels.is_some();
        ensure!(
            !self.reset || !encoding,
            "Reset cannot be combined with new encoding values"
        );
        let targeted = self.texture.is_some() || self.embedded.is_some();
        ensure!(
            targeted
                || (!encoding
                    && (!self.reset || (self.alternate.is_some() && self.limit.is_none()))),
            "Choose a texture for encoding edits"
        );
        ensure!(
            encoding
                || self.reset
                || self.limit.is_some()
                || (!targeted && (self.auto_compress.is_some() || self.apply_map_limits.is_some())),
            "Choose a texture export setting"
        );
        ensure!(
            self.limit
                .is_none_or(|v| matches!(v, 0 | 512 | 1024 | 2048)),
            "Limit must be 0, 512, 1024 or 2048"
        );
        ensure!(
            self.mip_levels.is_none_or(|n| (1..=15).contains(&n)),
            "Expected 1 to 15 mip levels"
        );
        ensure!(
            self.dimensions
                .is_none_or(|size| size.iter().all(|n| (1..=4096).contains(n))),
            "Expected dimensions from 1 to 4096"
        );
        Ok(())
    }

    fn apply<K: Ord + Clone>(
        &self,
        key: K,
        encodings: &mut BTreeMap<K, pack::Encoding>,
        limits: &mut BTreeMap<K, u32>,
    ) {
        if let Some(limit) = self.limit {
            if limit == 0 {
                limits.remove(&key);
            } else {
                limits.insert(key.clone(), limit);
            }
        }
        if self.reset {
            encodings.remove(&key);
        } else if self.compression.is_some()
            || self.dimensions.is_some()
            || self.mip_levels.is_some()
        {
            let e = encodings.entry(key).or_default();
            e.compression = self.compression.or(e.compression);
            e.dimensions = self.dimensions.or(e.dimensions);
            e.mip_levels = self.mip_levels.or(e.mip_levels);
        }
    }
}

pub(super) fn validate(args: &Value) -> Result<()> {
    serde_json::from_value::<Edit>(args.clone())?.validate()
}

pub(super) fn run(args: &Value) -> Result<Value> {
    let edit: Edit = serde_json::from_value(args.clone())?;
    edit.validate()?;
    let source = project_file(&edit.project)?;
    let mut p = project::open(&source)?;
    let map_limits = edit
        .apply_map_limits
        .filter(|enabled| *enabled)
        .map(|_| p.check_limits().0);
    let mut check = crate::override_check::OverrideCheck::default();
    let mut repaired = 0usize;
    for &idx in &edit.items {
        let i = p
            .items
            .get_mut(idx)
            .with_context(|| format!("Unknown garment {idx}"))?;
        ensure!(!i.reserved_drawable, "Garment {idx} is reserved");
        if edit.repair_missing {
            for setting in check.stale(i)? {
                setting.clear(i);
                repaired += 1;
            }
            continue;
        }
        if let Some(enabled) = edit.auto_compress {
            i.auto_compress = enabled;
        }
        if edit.apply_map_limits.is_some() {
            i.build_map_limits = map_limits;
        }
        if let Some(t) = edit.texture {
            let file = i
                .textures
                .get(t)
                .with_context(|| format!("Garment {idx} has no variation {t}"))?;
            ensure!(
                !i.reserved_textures.contains(&t)
                    && Path::new(file)
                        .extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("ytd")),
                "Expected a non-reserved YTD on garment {idx}"
            );
            edit.apply(t, &mut i.build_ytd_encoding, &mut i.build_ytd_limits);
        } else if let Some(name) = &edit.embedded {
            let model = if let Some(alternate) = edit.alternate {
                i.alternates
                    .get(alternate)
                    .with_context(|| format!("Garment {idx} has no alternate {alternate}"))?
            } else {
                &i.model
            };
            let entries = crate::texture::TextureEditor::entries(Path::new(model))?;
            let mut matches = entries.into_iter().filter(|s| s.eq_ignore_ascii_case(name));
            let key = matches
                .next()
                .with_context(|| format!("Missing embedded texture {name} on garment {idx}"))?;
            ensure!(
                matches.next().is_none(),
                "Ambiguous embedded texture {name} on garment {idx}"
            );
            if let Some(alternate) = edit.alternate {
                let encodings = i.build_alternate_encoding.entry(alternate).or_default();
                let limits = i.build_alternate_limits.entry(alternate).or_default();
                edit.apply(key, encodings, &mut limits.entries);
                if limits.is_empty() {
                    i.build_alternate_limits.remove(&alternate);
                }
                if encodings.is_empty() {
                    i.build_alternate_encoding.remove(&alternate);
                }
            } else {
                edit.apply(
                    key,
                    &mut i.build_embedded_encoding,
                    &mut i.build_embedded_limits,
                );
            }
        } else if let Some(index) = edit.alternate {
            ensure!(
                index < i.alternates.len(),
                "Garment {idx} has no alternate {index}"
            );
            if edit.reset {
                i.build_alternate_limits.remove(&index);
            } else if let Some(limit) = edit.limit {
                let limits = i.build_alternate_limits.entry(index).or_default();
                limits.model = (limit != 0).then_some(limit);
                if limits.is_empty() {
                    i.build_alternate_limits.remove(&index);
                }
            }
        } else if let Some(limit) = edit.limit {
            i.build_ydd_limit = (limit != 0).then_some(limit);
        }
    }
    create_directory(&edit.destination, |stage| {
        project::stage_revision(stage, p, &source)
    })?;
    Ok(
        json!({"project":edit.destination.join("pack.vcloth"),"garments":edit.items.len(),"repaired":repaired}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alternate_accepts_model_or_entry_limits_but_no_ytd() {
        let base = json!({"project":"source.vcloth","destination":"copy","items":[0],"alternate":0,"embedded":"diff","compression":"Dxt1"});
        let edit: Edit = serde_json::from_value(base.clone()).unwrap();
        assert!(edit.validate().is_ok());
        for field in ["limit", "texture"] {
            let mut args = base.clone();
            args[field] = json!(0);
            let edit: Edit = serde_json::from_value(args).unwrap();
            assert_eq!(edit.validate().is_ok(), field == "limit");
        }
        let mut args = base;
        args.as_object_mut().unwrap().remove("embedded");
        let mut model = args.clone();
        model.as_object_mut().unwrap().remove("compression");
        model["limit"] = json!(512);
        let limit: Edit = serde_json::from_value(model).unwrap();
        assert!(limit.validate().is_ok());
        let edit: Edit = serde_json::from_value(args).unwrap();
        assert!(edit.validate().is_err());
    }

    #[test]
    fn map_limits_follow_garment_setting_validation() {
        for enabled in [true, false] {
            let mut args = json!({
                "project": "source.vcloth", "destination": "copy", "items": [0],
                "apply_map_limits": enabled
            });
            let edit: Edit = serde_json::from_value(args.clone()).unwrap();
            assert!(edit.validate().is_ok());
            args["texture"] = json!(0);
            let edit: Edit = serde_json::from_value(args.clone()).unwrap();
            assert!(edit.validate().is_err());
            args["limit"] = json!(512);
            let edit: Edit = serde_json::from_value(args).unwrap();
            assert!(edit.validate().is_ok());
        }
    }
}
