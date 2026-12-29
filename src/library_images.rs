//! Small previews of the base drawable and selected texture. Only visible rows
//! submit work. The next repaint chooses the next request after a scroll.
use super::*;
use std::{collections::VecDeque, time::Instant};

const CAPACITY: usize = 128;
const EDGE: usize = 160;

#[derive(Debug)]
struct SourceChanged;

// Catalogue tiles and comparison angles share the same default character.
// Keep one bounded layer cache separate from the live viewport. Workers
// already decoding an older revision retain their own Arc across refresh.
#[derive(Default)]
struct CharacterLayers {
    current: Option<(Instant, Arc<preview::layer_cache::LayerCache>)>,
}

impl CharacterLayers {
    fn for_epoch(&mut self, epoch: Instant) -> Arc<preview::layer_cache::LayerCache> {
        if let Some((active, layers)) = &self.current
            && *active == epoch
        {
            return layers.clone();
        }
        let layers = Arc::new(preview::layer_cache::LayerCache::default());
        self.current = Some((epoch, layers.clone()));
        layers
    }
}

// Character tiles must distinguish shared assets with different fit settings.
// Plain garment thumbnails do not include the character or its adjustments.
#[derive(PartialEq)]
struct Character {
    gender: String,
    slot: String,
    fit: Option<f32>,
}

impl Character {
    fn new(item: &pack::Item) -> Self {
        Self {
            gender: item.gender.clone(),
            slot: item.slot.clone(),
            fit: item.hair_scale().or_else(|| item.heel_height()),
        }
    }

    fn matches(&self, item: &pack::Item) -> bool {
        self.gender == item.gender
            && self.slot == item.slot
            && self.fit == item.hair_scale().or_else(|| item.heel_height())
    }

    fn garment(&self, model: &str) -> Option<pack::Item> {
        let mut item = pack::Item {
            model: model.to_owned(),
            gender: self.gender.clone(),
            slot: self.slot.clone(),
            ..Default::default()
        };
        match self.slot.as_str() {
            "p_head" => item.set_hair_scale(self.fit).ok()?,
            "feet" => item.set_heel_height(self.fit).ok()?,
            _ => {}
        }
        Some(item)
    }

    fn stamp(&self, hash: &mut sha2::Sha256) {
        use sha2::Digest;
        hash.update(b"catalogue-v2");
        for label in [&self.gender, &self.slot] {
            hash.update(label.len().to_le_bytes());
            hash.update(label.as_bytes());
        }
        hash.update([u8::from(self.fit.is_some())]);
        if let Some(amount) = self.fit {
            hash.update(amount.to_le_bytes());
        }
    }
}

#[derive(PartialEq)]
struct Key {
    angle: Option<u8>,
    body: Option<Character>,
    model: String,
    texture: Option<String>,
    epoch: Instant,
}

impl Key {
    fn matches(
        &self,
        item: &pack::Item,
        texture: Option<&String>,
        body: bool,
        epoch: Instant,
    ) -> bool {
        self.epoch == epoch
            && self.model == item.model
            && self.texture.as_ref() == texture
            && match &self.body {
                Some(character) => body && character.matches(item),
                None => !body,
            }
    }

    fn cached_render(&self) -> Result<Option<image::RgbaImage>, SourceChanged> {
        let revision = self.revision();
        // Large comparison views have a separate bounded memory cache. They
        // must still reject replacements made during a slow decode.
        let Some((file, key)) = revision.and_then(|key| self.cache_path(key)) else {
            return self.checked_image(revision, self.render());
        };
        if let Some(img) = Self::read_tile(&file, key) {
            // The tile matches the lookup key, but a source may have changed
            // while reading the tile from disk.
            return self.checked_image(Some(key), Some(img));
        }
        self.finish_render(&file, key, self.render())
    }

    fn read_tile(path: &Path, key: [u8; 32]) -> Option<image::RgbaImage> {
        use std::io::Read;
        // Slots are shared. Reject collisions before allocating or reading the pixels.
        let mut file = std::fs::File::open(path).ok()?;
        let mut stored = [0; 32];
        if file.metadata().ok()?.len() != (EDGE * EDGE * 4 + stored.len()) as u64 {
            return None;
        }
        file.read_exact(&mut stored).ok()?;
        if stored != key {
            return None;
        }
        let mut img = image::RgbaImage::new(EDGE as u32, EDGE as u32);
        file.read_exact(img.as_mut()).ok()?;
        Some(img)
    }

    fn render(&self) -> Option<image::RgbaImage> {
        let edge = if self.angle.is_some() { 512 } else { EDGE };
        let tex = self.texture.as_deref().map(Path::new);
        let view = if let Some(character) = &self.body {
            let item = character.garment(&self.model)?;
            static LAYERS: std::sync::Mutex<CharacterLayers> =
                std::sync::Mutex::new(CharacterLayers { current: None });
            let mut state = tools::State::default();
            state.layer_cache = LAYERS
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .for_epoch(self.epoch);
            state
                .compose(std::slice::from_ref(&item), 0, &item, tex, 1., None)
                .ok()?
        } else {
            preview::Preview::load(Path::new(&self.model), tex).ok()?
        };
        if !view.has_geometry() {
            return None;
        }
        let mut pixels = view.render(
            f32::from(self.angle.unwrap_or_default()) * std::f32::consts::FRAC_PI_2,
            0.,
            0.95,
            edge,
            edge,
        );
        for pixel in pixels.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
        }
        image::RgbaImage::from_raw(edge as u32, edge as u32, pixels)
    }

    fn checked_image(
        &self,
        revision: Option<[u8; 32]>,
        image: Option<image::RgbaImage>,
    ) -> Result<Option<image::RgbaImage>, SourceChanged> {
        // A missing source can reappear during the request. Discard transient
        // failures as well as stale pixels so a visible row retries immediately.
        if self.revision() != revision {
            return Err(SourceChanged);
        }
        Ok(image)
    }

    fn finish_render(
        &self,
        file: &Path,
        key: [u8; 32],
        image: Option<image::RgbaImage>,
    ) -> Result<Option<image::RgbaImage>, SourceChanged> {
        let image = self.checked_image(Some(key), image)?;
        if let Some(pixels) = &image
            && let Some(dir) = file.parent()
            && std::fs::create_dir_all(dir).is_ok()
        {
            use std::io::Write;
            if let Ok(mut tmp) = tempfile::NamedTempFile::new_in(dir)
                && tmp.write_all(&key).is_ok()
                && tmp.write_all(pixels.as_raw()).is_ok()
            {
                let _ = tmp.persist(file);
            }
        }
        Ok(image)
    }
    fn stamp(hash: &mut sha2::Sha256, path: &Path) -> Option<()> {
        use sha2::Digest;
        let meta = crate::project::store::asset_stamp(path).ok()?;
        let modified = meta.modified.duration_since(std::time::UNIX_EPOCH).ok()?;
        hash.update(meta.size.to_le_bytes());
        if let Some((volume, file, change)) = meta.version {
            hash.update([1]);
            hash.update(volume.to_le_bytes());
            hash.update(file.to_le_bytes());
            hash.update(change.to_le_bytes());
        } else {
            hash.update([0]);
        }
        hash.update(modified.as_nanos().to_le_bytes());
        Some(())
    }

    fn revision(&self) -> Option<[u8; 32]> {
        use sha2::{Digest, Sha256};
        let mut hash = Sha256::new();
        hash.update(b"garment-tiles-v6");
        if let Some(character) = &self.body {
            let sources = tools::catalogue_sources(character.gender == "female")?;
            character.stamp(&mut hash);
            for source in sources {
                let path = source.to_str()?;
                hash.update(path.len().to_le_bytes());
                hash.update(path.as_bytes());
                Self::stamp(&mut hash, &source)?;
            }
        }
        for path in std::iter::once(&self.model).chain(self.texture.iter()) {
            hash.update(path.as_bytes());
            Self::stamp(&mut hash, Path::new(path))?;
        }
        Some(hash.finalize().into())
    }

    fn cache_path(&self, key: [u8; 32]) -> Option<(PathBuf, [u8; 32])> {
        if cfg!(test) || self.angle.is_some() {
            return None;
        }
        // Direct-mapped slots keep even a 100k garment project below 400 MiB.
        let slot = u16::from_le_bytes([key[0], key[1]]) % 4096;
        let file = session_file()?
            .with_file_name("tiles-v1")
            .join(format!("{slot:04x}.tile"));
        Some((file, key))
    }
}

#[derive(Default)]
pub(super) struct Cache {
    entries: VecDeque<(Key, Option<Arc<RenderImage>>)>,
    running: bool,
}

impl Cache {
    fn discard_stale(&mut self, epoch: Instant, mut release: impl FnMut(Arc<RenderImage>)) {
        // Only completions for the current Studio epoch enter the cache.
        if self
            .entries
            .front()
            .is_some_and(|(key, _)| key.epoch != epoch)
        {
            for (_, image) in self.entries.drain(..) {
                if let Some(image) = image {
                    release(image);
                }
            }
        }
    }
}

fn placeholder(item: &pack::Item, index: usize) -> Option<(&'static str, &'static str)> {
    if item.texture_gaps.contains(&index) {
        Some(("Gap", "Missing texture"))
    } else if item.reserved_textures.contains(&index) {
        Some(("Res", "Reserved texture"))
    } else {
        None
    }
}

fn catalogue_variation(item: &pack::Item, selected: usize) -> usize {
    // Both catalogue and comparison resolve the index with textures.get().
    // An all-reserved garment must render without a dummy external dictionary.
    let count = item.textures.len();
    if selected < count && placeholder(item, selected).is_none() {
        selected
    } else {
        (0..count).find(|&i| placeholder(item, i).is_none()).unwrap_or(count)
    }
}

impl Studio {
    pub(super) fn browser_variation(&self, row: usize) -> usize {
        let item = &self.p.items[row];
        let n = if row == self.index {
            self.texture
        } else {
            self.tools.preview_variation(&self.p.items, row)
        };
        catalogue_variation(item, n)
    }

    pub(super) fn browser_texture(&self, row: usize) -> Option<&String> {
        self.p
            .items
            .get(row)?
            .textures
            .get(self.browser_variation(row))
    }
}

pub(super) fn tile(
    body: bool,
    texture: Option<&String>,
    cache: &Entity<Cache>,
    item: &pack::Item,
    epoch: Instant,
    window: &mut Window,
    cx: &mut Context<Studio>,
) -> Div {
    let base = div()
        .size(px(42.))
        .flex_none()
        .rounded(px(3.))
        .overflow_hidden()
        .bg(rgb(0x515761))
        .flex()
        .items_center()
        .justify_center()
        .text_xs()
        .text_color(rgb(MUTED));
    if item.reserved_drawable {
        return base.child("Res");
    }
    let entry = request(cache, item, texture, (body, None), epoch, window, cx);
    match entry {
        Some(Some(image)) => base.child(img(image).size_full().object_fit(ObjectFit::Contain)),
        Some(None) => base.child("N/A"),
        None => base.child("…"),
    }
}

struct VariationHint {
    image: Option<Arc<RenderImage>>,
    label: String,
}
impl Render for VariationHint {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        col()
            .gap_1()
            .bg(rgb(PANEL))
            .text_color(rgb(0xffffff))
            .p_2()
            .rounded(px(3.))
            .items_center()
            .when_some(self.image.clone(), |d, image| {
                d.child(img(image).size(px(108.)).object_fit(ObjectFit::Contain))
            })
            .child(div().text_sm().child(self.label.clone()))
    }
}

pub(super) fn variation(
    cache: &Entity<Cache>,
    item: &pack::Item,
    index: usize,
    active: bool,
    epoch: Instant,
    window: &mut Window,
    cx: &mut Context<Studio>,
) -> Stateful<Div> {
    let texture = &item.textures[index];
    let slot = placeholder(item, index);
    let entry = if slot.is_some() {
        None
    } else {
        request(cache, item, Some(texture), (false, None), epoch, window, cx)
    };
    let hint = entry.clone().flatten();
    let name = slot.map_or_else(|| filename(texture), |(_, name)| name.to_owned());
    let label = format!("{} · {name}", index + 1);
    let tile = div()
        .size(px(30.))
        .flex_none()
        .rounded_sm()
        .overflow_hidden()
        .flex()
        .items_center()
        .justify_center()
        .text_xs();
    div()
        .id(("texture-variation", index))
        .accessible_name(format!(
            "Texture variation {} of {}, {name}{}",
            index + 1,
            item.textures.len(),
            if active { ", selected" } else { "" }
        ))
        .tooltip(move |_, cx| {
            cx.new(|_| VariationHint {
                image: hint.clone(),
                label: label.clone(),
            })
            .into()
        })
        .child(match entry {
            Some(Some(image)) => tile.child(img(image).size_full().object_fit(ObjectFit::Contain)),
            Some(None) => tile.child("N/A"),
            None => tile.child(slot.map_or("…", |(short, _)| short)),
        })
        .child(
            div()
                .text_xs()
                .line_height(px(14.))
                .child((index + 1).to_string()),
        )
}

pub(super) fn comparison(
    cache: &Entity<Cache>,
    item: &pack::Item,
    texture: Option<&String>,
    view: (bool, u8),
    epoch: Instant,
    window: &mut Window,
    cx: &mut Context<Studio>,
) -> Div {
    let base = div()
        .flex_1()
        .min_h_0()
        .flex()
        .items_center()
        .justify_center()
        .bg(rgb(0x292d32))
        .text_xs();
    match request(
        cache,
        item,
        texture,
        (view.0, Some(view.1)),
        epoch,
        window,
        cx,
    ) {
        Some(Some(image)) => base.child(img(image).size_full().object_fit(ObjectFit::Contain)),
        Some(None) => base.child("Preview unavailable"),
        None => base.child("Rendering…"),
    }
}

// None is waiting for the worker. Some(None) caches a failed decode.
fn request(
    cache: &Entity<Cache>,
    item: &pack::Item,
    texture: Option<&String>,
    (body, angle): (bool, Option<u8>),
    epoch: Instant,
    window: &mut Window,
    cx: &mut Context<Studio>,
) -> Option<Option<Arc<RenderImage>>> {
    let (entry, start) = cache.update(cx, |cache, _| {
        cache.discard_stale(epoch, |image| {
            let _ = window.drop_image(image);
        });
        if let Some(i) = cache
            .entries
            .iter()
            .position(|(key, _)| key.angle == angle && key.matches(item, texture, body, epoch))
        {
            let pair = cache.entries.remove(i).unwrap();
            let image = pair.1.clone();
            cache.entries.push_front(pair);
            return (Some(image), false);
        }
        if cache.running {
            return (None, false);
        }
        if cache.entries.len() >= if angle.is_some() { 12 } else { CAPACITY }
            && let Some((_, Some(old))) = cache.entries.pop_back()
        {
            let _ = window.drop_image(old);
        }
        cache.running = true;
        (None, true)
    });
    if start {
        let key = Key {
            angle,
            body: body.then(|| Character::new(item)),
            model: item.model.clone(),
            texture: texture.cloned(),
            epoch,
        };
        let task = cx.background_spawn(async move {
            let pixels = std::panic::catch_unwind(|| key.cached_render()).unwrap_or(Ok(None));
            (key, pixels)
        });
        let cache = cache.clone();
        cx.spawn(async move |this, cx| {
            let (key, pixels) = task.await;
            let _ = this.update(cx, |studio, cx| {
                cache.update(cx, |cache, _| {
                    cache.running = false;
                    if key.epoch != studio.thumbnail_epoch {
                        return;
                    }
                    // The next repaint retries just this tile if still visible.
                    let Ok(pixels) = pixels else { return };
                    let image = pixels
                        .map(|rgba| Arc::new(RenderImage::new(vec![image::Frame::new(rgba)])));
                    cache.entries.push_front((key, image));
                });
                cx.notify();
            });
        })
        .detach();
    }
    entry
}

#[cfg(test)]
mod tests {
    use super::{Instant, Key, PathBuf, Result, pack};
    #[test]
    fn tile_reader_rejects_collisions_and_wrong_sizes() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let tile = tmp.path().join("cache.tile");
        let mut data = vec![42; 32 + super::EDGE * super::EDGE * 4];
        data[..32].fill(1);
        std::fs::write(&tile, &data)?;
        assert_eq!(
            Key::read_tile(&tile, [1; 32]).unwrap().as_raw(),
            &data[32..]
        );
        assert!(Key::read_tile(&tile, [2; 32]).is_none());
        data.pop();
        std::fs::write(&tile, &data)?;
        assert!(Key::read_tile(&tile, [1; 32]).is_none());
        Ok(())
    }

    #[test]
    fn catalogue_and_comparison_reuse_character_layers_until_refresh() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let mesh = tmp.path().join("head.ydd");
        let texture = tmp.path().join("head.ytd");
        std::fs::write(&mesh, b"mesh")?;
        std::fs::write(&texture, b"skin")?;
        let mut layers = super::CharacterLayers::default();
        let epoch = Instant::now();
        let calls = std::cell::Cell::new(0);
        let load = |cache: &super::preview::layer_cache::LayerCache| {
            cache.load(&mesh, Some(&texture), 1., || {
                calls.set(calls.get() + 1);
                Ok(super::preview::Preview::default())
            })
        };
        let catalogue = layers.for_epoch(epoch);
        load(&catalogue)?;
        load(&layers.for_epoch(epoch))?;
        assert_eq!(calls.get(), 1);
        std::fs::write(&texture, b"new skin")?;
        load(&layers.for_epoch(epoch))?;
        assert_eq!(calls.get(), 2);
        let refreshed = layers.for_epoch(epoch + std::time::Duration::from_secs(1));
        load(&catalogue)?;
        load(&refreshed)?;
        assert_eq!(calls.get(), 3);
        Ok(())
    }

    #[test]
    fn replacing_a_texture_mid_render_discards_pixels_and_transient_failures() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let model = tmp.path().join("coat.ydd");
        let texture = tmp.path().join("coat.ytd");
        let tile = tmp.path().join("cache.tile");
        std::fs::write(&model, b"model")?;
        std::fs::write(&texture, b"old")?;
        let key = Key {
            angle: None,
            body: None,
            model: model.to_string_lossy().into_owned(),
            texture: Some(texture.to_string_lossy().into_owned()),
            epoch: Instant::now(),
        };
        let old = key.revision().unwrap();
        std::fs::write(&texture, b"replacement")?;
        let image = image::RgbaImage::new(super::EDGE as u32, super::EDGE as u32);
        assert!(key.finish_render(&tile, old, Some(image.clone())).is_err());
        assert!(key.finish_render(&tile, old, None).is_err());
        assert!(!tile.exists());
        let current = key.revision().unwrap();
        assert!(key.finish_render(&tile, current, None).unwrap().is_none());
        let published = key.finish_render(&tile, current, Some(image.clone())).unwrap();
        assert_eq!(published, Some(image));
        assert!(std::fs::read(tile)?.starts_with(&current));
        Ok(())
    }

    #[test]
    fn comparison_rejects_a_stale_frame_and_a_repaired_missing_source() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let model = tmp.path().join("coat.ydd");
        let key = Key {
            angle: Some(1),
            body: None,
            model: model.to_string_lossy().into_owned(),
            texture: None,
            epoch: Instant::now(),
        };
        let missing = key.revision();
        assert!(missing.is_none());
        std::fs::write(&model, b"restored")?;
        assert!(key.checked_image(missing, None).is_err());
        let restored = key.revision().unwrap();
        assert!(key.cache_path(restored).is_none());
        std::fs::write(&model, b"replacement")?;
        let frame = image::RgbaImage::new(512, 512);
        assert!(key.checked_image(Some(restored), Some(frame.clone())).is_err());
        let current = key.revision();
        assert!(current.is_some());
        assert_eq!(key.checked_image(current, Some(frame.clone())).unwrap(), Some(frame));
        Ok(())
    }

    #[test]
    fn catalogue_never_selects_a_gap_or_reserved_dictionary() {
        let mut item = pack::Item {
            textures: vec!["gap.ytd".into(), "reserved.ytd".into(), "a.ytd".into(), "b.ytd".into()],
            texture_gaps: [0].into(),
            reserved_textures: [0, 1].into(),
            ..Default::default()
        };
        for selected in [0, 1, 2, 99] {
            assert_eq!(super::catalogue_variation(&item, selected), 2);
        }
        assert_eq!(super::catalogue_variation(&item, 3), 3);
        item.textures.truncate(2);
        assert!(item.textures.get(super::catalogue_variation(&item, 1)).is_none());
    }

    #[cfg(all(feature = "ui-tests", debug_assertions))]
    #[gpui::test]
    fn accessible_variations_report_files_gaps_and_selection(cx: &mut gpui::TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let (_, view) = cx.add_window_view(|window, cx| {
            let mut studio = super::Studio::blank(cx.focus_handle());
            studio.focus.focus(window, cx);
            studio.set_project(dir.path().join("variations.vcloth"), true).unwrap();
            studio.p.items.push(pack::Item {
                model: "coat.ydd".into(),
                slot: "jbib".into(),
                gender: "female".into(),
                textures: vec!["folder/blue.ytd".into(), "gap.ytd".into(), "blank.ytd".into()],
                texture_gaps: [1].into(),
                reserved_textures: [1, 2].into(),
                ..Default::default()
            });
            studio.tools.page = 3;
            studio.tools.more_view = true;
            studio.tools.wire = true;
            studio
        });
        view.simulate_resize(gpui::size(gpui::px(1600.), gpui::px(1000.)));
        view.run_until_parked();
        let controls = view.update(|window, _| window.accessible_controls());
        for label in [
            "Texture variation 1 of 3, blue.ytd, selected",
            "Texture variation 2 of 3, Missing texture",
            "Texture variation 3 of 3, Reserved texture",
            "Previous texture variation",
            "Next texture variation",
        ] {
            assert!(controls.iter().any(|c| c.name.as_str() == label && c.invokable), "{label}");
        }
        assert!(controls.iter().any(|c| c.name.as_str() == "Wireframe" && c.checked == Some(true)));
    }

    #[test]
    fn character_views_keep_hat_and_shoe_fit_when_assets_are_shared() -> Result<()> {
        use sha2::{Digest, Sha256};
        let digest = |body: &super::Character| {
            let mut hash = Sha256::new();
            body.stamp(&mut hash);
            hash.finalize()
        };
        for slot in ["p_head", "feet"] {
            let mut item = pack::Item {
                model: "shared.ydd".into(),
                gender: "female".into(),
                slot: slot.into(),
                ..Default::default()
            };
            let original = super::Character::new(&item);
            if slot == "p_head" {
                item.set_hair_scale(Some(0.75))?;
            } else {
                item.set_heel_height(Some(1.25))?;
            }
            let fitted = super::Character::new(&item);
            let rendered = fitted.garment(&item.model).unwrap();
            assert_eq!(rendered.hair_scale(), item.hair_scale());
            assert_eq!(rendered.heel_height(), item.heel_height());
            assert_ne!(digest(&original), digest(&fitted));
            let epoch = Instant::now();
            for angle in [None, Some(1)] {
                let mut key = Key {
                    angle,
                    body: Some(super::Character::new(&item)),
                    model: item.model.clone(),
                    texture: None,
                    epoch,
                };
                assert!(key.matches(&item, None, true, epoch));
                assert!(!key.matches(&original.garment(&item.model).unwrap(), None, true, epoch));
                key.body = None;
                assert!(key.matches(&item, None, false, epoch));
            }
        }
        Ok(())
    }

    #[test]
    fn catalogue_cache_distinguishes_body_and_slot() {
        let epoch = Instant::now();
        let mut item = pack::Item {
            gender: "female".into(),
            slot: "jbib".into(),
            model: "shared.ydd".into(),
            ..Default::default()
        };
        let key = Key {
            angle: None,
            body: Some(super::Character::new(&item)),
            model: item.model.clone(),
            texture: None,
            epoch,
        };
        assert!(key.matches(&item, None, true, epoch));
        assert!(!key.matches(&item, None, false, epoch));
        item.gender = "male".into();
        assert!(!key.matches(&item, None, true, epoch));
        item.gender = "female".into();
        item.slot = "uppr".into();
        assert!(!key.matches(&item, None, true, epoch));
    }

    #[test]
    fn refresh_releases_images_and_forgets_failures() {
        let epoch = Instant::now();
        let mut cache = super::Cache::default();
        for model in ["valid", "broken"] {
            let key = Key {
                angle: None,
                body: None,
                model: model.into(),
                texture: None,
                epoch,
            };
            let image = (model == "valid").then(|| {
                super::Arc::new(super::RenderImage::new(vec![image::Frame::new(
                    image::RgbaImage::new(1, 1),
                )]))
            });
            cache.entries.push_front((key, image));
        }
        cache.discard_stale(epoch, |_| panic!("current image released"));
        assert_eq!(cache.entries.len(), 2);
        let mut released = 0;
        cache.discard_stale(epoch + std::time::Duration::from_secs(1), |_| released += 1);
        assert_eq!(released, 1);
        assert!(cache.entries.is_empty());
    }

    #[test]
    #[ignore = "Requires VCLOTH_RIG_SAMPLE"]
    fn comparison_renders_distinct_large_angles_without_writing_tiles() -> Result<()> {
        let mut key = Key {
            angle: None,
            body: None,
            model: std::env::var("VCLOTH_RIG_SAMPLE")?,
            texture: None,
            epoch: Instant::now(),
        };
        assert_eq!(key.render().unwrap().dimensions(), (160, 160));
        key.angle = Some(0);
        let front = key.render().unwrap();
        assert_eq!(front.dimensions(), (512, 512));
        key.angle = Some(1);
        let side = key.render().unwrap();
        assert!(
            front
                .pixels()
                .zip(side.pixels())
                .filter(|(a, b)| a != b)
                .count()
                > 1000
        );
        Ok(())
    }

    #[test]
    fn missing_asset_keeps_a_placeholder() {
        let root = tempfile::tempdir().unwrap();
        let key = Key {
            angle: None,
            body: None,
            model: root
                .path()
                .join("missing.ydd")
                .to_string_lossy()
                .into_owned(),
            texture: None,
            epoch: Instant::now(),
        };
        assert!(key.render().is_none());
    }

    #[test]
    #[ignore = "Requires VCLOTH_SAMPLE containing owned YDD and YTD files"]
    fn variation_images_use_their_own_dictionary() -> Result<()> {
        let root = PathBuf::from(std::env::var("VCLOTH_SAMPLE")?);
        let (items, _) = pack::scan_paths(&[root], "female")?;
        let item = items
            .iter()
            .find(|i| i.index == 0 && i.textures.len() > 1)
            .unwrap();
        let mut key = Key {
            angle: None,
            body: None,
            model: item.model.clone(),
            texture: Some(item.textures[0].clone()),
            epoch: Instant::now(),
        };
        let original = key.render().unwrap();
        key.texture = Some(item.textures[1].clone());
        let next = key.render().unwrap();
        let changed = original
            .pixels()
            .zip(next.pixels())
            .filter(|(a, b)| a != b)
            .count();
        assert!(
            changed > 10,
            "Expected different garment colors, got {changed} changed pixels"
        );
        key.texture = Some(item.textures[0].clone());
        assert_eq!(original, key.render().unwrap());
        Ok(())
    }
    #[test]
    #[ignore = "Requires VCLOTH_SAMPLE containing owned YDD and YTD files"]
    fn thumbnail_from_real_garment() -> Result<()> {
        let root = PathBuf::from(std::env::var("VCLOTH_SAMPLE")?);
        let (items, _) = pack::scan_paths(&[root], "female")?;
        let mut rendered = 0;
        for item in items.iter().filter(|i| !i.textures.is_empty()).take(4) {
            let key = Key {
                angle: None,
                body: None,
                model: item.model.clone(),
                texture: item.preview_texture().cloned(),
                epoch: Instant::now(),
            };
            let image = key.render().expect("render thumbnail");
            let visible = image.pixels().filter(|p| p[3] > 0).count();
            assert!(visible > 20, "Empty tile for {}", key.model);
            assert_eq!(image.dimensions(), (160, 160));
            rendered += 1;
        }
        assert_eq!(rendered, 4);
        Ok(())
    }
}
