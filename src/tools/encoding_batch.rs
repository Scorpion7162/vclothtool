#[cfg(test)]
use super::{Action, project};
use super::{BTreeMap, Path, Studio, Tool, pack, progress};
use anyhow::{Context, Result, ensure};

fn merged(old: Option<&pack::Encoding>, value: pack::Encoding) -> pack::Encoding {
    let old = old.copied().unwrap_or_default();
    pack::Encoding {
        compression: value.compression.or(old.compression),
        dimensions: value.dimensions.or(old.dimensions),
        mip_levels: value.mip_levels.or(old.mip_levels),
    }
}

fn variation(item: &pack::Item, index: usize) -> bool {
    !item.reserved_textures.contains(&index)
        && item.textures.get(index).is_some_and(|path| {
            Path::new(path)
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("ytd"))
        })
}

impl Studio {
    pub(super) fn copy_encoding(&mut self, action: Tool) -> Result<()> {
        let source = self.p.items.get(self.index).context("Select a garment.")?;
        ensure!(!source.reserved_drawable, "Select a real garment.");
        let all = matches!(action, Tool::CopyAllVariations);
        let mut rows = self.tools.selected.clone();
        if all && rows.is_empty() {
            rows.insert(self.index);
        }
        ensure!(!rows.is_empty(), "Mark garments first.");
        let mut named = Vec::new();
        let mut slots = Vec::new();
        let mut skipped = 0;
        if matches!(action, Tool::CopyEmbedded) {
            ensure!(
                super::encoding_model(source, self.tools.alt).is_some_and(|m| self
                    .tools
                    .lod_model
                    .as_ref()
                    == Some(m)),
                "Choose a valid model."
            );
            let name = self
                .tools
                .embedded_names
                .get(self.tools.embedded_entry)
                .context("Choose an embedded texture.")?;
            let value = *super::embedded_encoding(source, self.tools.alt, name)
                .context("Set a format, size or mip count first.")?;
            let mut cache = BTreeMap::new();
            for idx in rows {
                progress::checkpoint()?;
                let item = self.p.items.get(idx).context("Mark garments again.")?;
                if item.reserved_drawable {
                    skipped += 1;
                    continue;
                }
                let model = if self.tools.alt == 0 {
                    &item.model
                } else {
                    item.alternates.get(self.tools.alt - 1).context(
                        "Marked garment is missing the chosen alternate slot. Nothing changed.",
                    )?
                };
                let key = if let Some(key) = cache.get(model) {
                    String::clone(key)
                } else {
                    let entries = crate::texture::TextureEditor::entries(Path::new(model))?;
                    let mut names = entries.into_iter().filter(|n| n.eq_ignore_ascii_case(name));
                    let key = names.next().with_context(|| {
                        format!("Garment {} has no {name}. Nothing changed.", idx + 1)
                    })?;
                    ensure!(
                        names.next().is_none(),
                        "Garment {} has duplicate {name} entries. Nothing changed.",
                        idx + 1
                    );
                    cache.insert(model, key.clone());
                    key
                };
                let old = super::embedded_encoding(item, self.tools.alt, &key);
                let next = merged(old, value);
                if old != Some(&next) {
                    named.push((idx, key, next));
                }
            }
        } else {
            ensure!(variation(source, self.texture), "Select a YTD variation.");
            let value = *source
                .build_ytd_encoding
                .get(&self.texture)
                .context("Set a format, size or mip count first.")?;
            for idx in rows {
                progress::checkpoint()?;
                let item = self.p.items.get(idx).context("Mark garments again.")?;
                if item.reserved_drawable {
                    skipped += 1;
                    continue;
                }
                let range = if all {
                    0..item.textures.len()
                } else {
                    ensure!(
                        variation(item, self.texture),
                        "Garment {} needs a YTD at variation {}. Nothing changed.",
                        idx + 1,
                        self.texture + 1
                    );
                    self.texture..self.texture + 1
                };
                for t in range {
                    if !variation(item, t) {
                        skipped += 1;
                        continue;
                    }
                    let old = item.build_ytd_encoding.get(&t);
                    let next = merged(old, value);
                    if old != Some(&next) {
                        slots.push((idx, t, next));
                    }
                }
            }
        }
        let count = slots.len() + named.len();
        if count == 0 {
            self.message = format!("No encoding changes. Skipped {skipped}.");
            return Ok(());
        }
        progress::begin_commit()?;
        self.edit();
        for (idx, key, value) in named {
            if self.tools.alt == 0 {
                self.p.items[idx].build_embedded_encoding.insert(key, value);
            } else {
                self.p.items[idx]
                    .build_alternate_encoding
                    .entry(self.tools.alt - 1)
                    .or_default()
                    .insert(key, value);
            }
        }
        for (idx, key, value) in slots {
            self.p.items[idx].build_ytd_encoding.insert(key, value);
        }
        self.message = format!("Applied encoding to {count} textures. Skipped {skipped}.");
        Ok(())
    }
}

#[test]
#[ignore = "Requires Windows GPUI and VCLOTH_SAMPLE with an embedded model"]
fn batch_encoding_workflow() {
    use gpui::Application;
    let model = std::env::var("VCLOTH_REPLACE_SAMPLE").unwrap();
    let name = std::env::var("VCLOTH_REPLACE_NAME").unwrap();
    let (items, _) =
        pack::scan_paths(&[std::env::var("VCLOTH_SAMPLE").unwrap().into()], "female").unwrap();
    let mut first = items
        .into_iter()
        .find(|i| Path::new(&i.model) == Path::new(&model))
        .unwrap();
    first.textures.truncate(1);
    assert!(variation(&first, 0));
    let mut second = first.clone();
    second.index += 1;
    second.textures.push(first.textures[0].clone());
    second.build_ytd_encoding.insert(
        0,
        pack::Encoding {
            mip_levels: Some(4),
            ..Default::default()
        },
    );
    let complete = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let passed = complete.clone();
    Application::new().run(move |cx| {
        let mut s = Studio::blank(cx.focus_handle());
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("settings.vcloth");
        s.set_project(file.clone(), true).unwrap();
        s.p.items = vec![first, second];
        let value = pack::Encoding {
            compression: Some(pack::Compression::Dxt5),
            ..Default::default()
        };
        s.p.items[0].build_ytd_encoding.insert(0, value);
        s.tools.selected.extend([0, 1]);
        s.run(Action::Tool(Tool::CopyVariation)).unwrap();
        let target = s.p.items[1].build_ytd_encoding[&0];
        assert_eq!(target.compression, value.compression);
        assert_eq!(target.mip_levels, Some(4));
        assert!(!s.p.items[1].build_ytd_encoding.contains_key(&1));
        let before = s.undo.len();
        s.run(Action::Tool(Tool::CopyVariation)).unwrap();
        assert_eq!(s.undo.len(), before);
        s.run(Action::Tool(Tool::CopyAllVariations)).unwrap();
        assert_eq!(s.p.items[1].build_ytd_encoding[&1], value);
        s.run(Action::Undo).unwrap();
        assert!(!s.p.items[1].build_ytd_encoding.contains_key(&1));
        s.tools.selected.extend([0, 1]);
        s.index = 0;
        s.texture = 0;
        s.p.items[1].reserved_textures.insert(0);
        let before = s.undo.len();
        assert!(s.run(Action::Tool(Tool::CopyVariation)).is_err());
        assert_eq!(s.undo.len(), before);
        s.p.items[1].reserved_textures.clear();
        s.tools.lod_model = Some(model);
        s.tools.embedded_names = vec![name.clone()];
        s.tools.embedded_entry = 0;
        s.p.items[0]
            .build_embedded_encoding
            .insert(name.clone(), value);
        s.run(Action::Tool(Tool::CopyEmbedded)).unwrap();
        assert_eq!(s.p.items[1].build_embedded_encoding[&name], value);
        s.run(Action::Save).unwrap();
        let saved = project::open(&file).unwrap();
        assert_eq!(saved.items[1].build_embedded_encoding[&name], value);
        assert_eq!(saved.items[1].build_ytd_encoding[&0], target);
        for item in &mut s.p.items {
            item.alternates.push(item.model.clone());
        }
        s.tools.alt = 1;
        s.p.items[0].build_ydd_limit = Some(2048);
        s.p.items[0].build_embedded_limits.insert(name.clone(), 512);
        s.run(Action::Tool(Tool::BuildYddLimit(true))).unwrap();
        s.run(Action::Tool(Tool::BuildEmbeddedLimit(true))).unwrap();
        assert_eq!(s.p.items[0].build_alternate_limits[&0].model, Some(1024));
        assert_eq!(s.p.items[0].build_alternate_limits[&0].entries[&name], 1024);
        s.run(Action::Tool(Tool::BuildYddLimit(false))).unwrap();
        assert!(s.p.items[0].build_alternate_limits.is_empty());
        assert_eq!(s.p.items[0].build_ydd_limit, Some(2048));
        assert_eq!(s.p.items[0].build_embedded_limits[&name], 512);
        let alt_value = pack::Encoding {
            mip_levels: Some(2),
            ..Default::default()
        };
        s.run(Action::Tool(Tool::Encode(true, alt_value))).unwrap();
        s.run(Action::Tool(Tool::CopyEmbedded)).unwrap();
        for item in &s.p.items {
            assert_eq!(item.build_alternate_encoding[&0][&name], alt_value);
            assert_eq!(item.build_embedded_encoding[&name], value);
        }
        s.run(Action::Tool(Tool::Encode(true, Default::default())))
            .unwrap();
        assert!(s.p.items[0].build_alternate_encoding.is_empty());
        s.run(Action::Undo).unwrap();
        assert_eq!(s.p.items[0].build_alternate_encoding[&0][&name], alt_value);
        s.p.items[0]
            .build_embedded_limits
            .insert("lost".into(), 512);
        s.p.items[1]
            .build_alternate_encoding
            .entry(0)
            .or_default()
            .insert("lost".into(), value);
        s.tools.selected.extend([0, 1]);
        s.run(Action::Tool(Tool::RepairOverrides)).unwrap();
        assert!(!s.p.items[0].build_embedded_limits.contains_key("lost"));
        assert!(!s.p.items[1].build_alternate_encoding[&0].contains_key("lost"));
        assert_eq!(s.p.items[1].build_alternate_encoding[&0][&name], alt_value);
        s.run(Action::Undo).unwrap();
        assert_eq!(s.p.items[0].build_embedded_limits["lost"], 512);
        assert_eq!(s.p.items[1].build_alternate_encoding[&0]["lost"], value);
        passed.store(true, std::sync::atomic::Ordering::SeqCst);
        cx.quit();
    });
    assert!(complete.load(std::sync::atomic::Ordering::SeqCst));
}
