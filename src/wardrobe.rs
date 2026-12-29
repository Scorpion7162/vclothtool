pub(crate) mod layouts;
use crate::advanced_duplicates::Kind;
pub(super) const SCANS: [(&str, Kind); 6] = [
    ("Exact duplicates", Kind::Exact),
    ("Shared geometry", Kind::Geometry),
    ("Similar meshes", Kind::Similar),
    ("Shared textures", Kind::Entries),
    ("Similar textures", Kind::Visual),
    ("Visual matches", Kind::Rendered),
];
use super::*;
use std::collections::BTreeSet;
#[derive(Clone, Copy, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub(super) enum Mode {
    #[default]
    List,
    Grid,
    Catalogue,
    Compare,
}
#[derive(Clone, Copy)]
pub(super) enum Change {
    Layout(Mode),
    Angle(u8),
    Variation(usize, bool),
    Character,
    Four,
    CloseComparison,
    Size,
    Favourite,
    Stars,
    Recent,
    Collection,
}
fn comparison_choices(item: &pack::Item) -> impl Iterator<Item = usize> + '_ {
    (0..item.textures.len())
        .filter(move |&i| usable(item, i))
}

struct FilterCache {
    revision: u64,
    count: usize,
    source: Option<Arc<Vec<usize>>>,
    marked: Option<Vec<usize>>,
    rows: Arc<Vec<usize>>,
}

// Several garments can share a YDD. Keep the row and texture indices as
// tie-breakers only, since either list can be reordered between sessions.
#[derive(serde::Serialize, serde::Deserialize)]
struct Selection {
    gender: String,
    slot: String,
    collection: String,
    source_id: u32,
    row: usize,
    texture: Option<(usize, String)>,
}

fn usable(item: &pack::Item, n: usize) -> bool {
    n < item.textures.len()
        && !item.texture_gaps.contains(&n)
        && !item.reserved_textures.contains(&n)
}

impl Selection {
    fn capture(item: &pack::Item, row: usize, texture: usize) -> Self {
        Self {
            gender: item.gender.clone(),
            slot: item.slot.clone(),
            collection: item.collection.clone(),
            source_id: item.index,
            row,
            texture: usable(item, texture).then(|| (texture, item.textures[texture].clone())),
        }
    }

    fn colour(&self, item: &pack::Item) -> Option<usize> {
        let (n, path) = self.texture.as_ref()?;
        if usable(item, *n) && item.textures[*n] == *path {
            return Some(*n);
        }
        (0..item.textures.len()).find(|&i| item.textures[i] == *path && usable(item, i))
    }
}

// Source IDs are scoped by gender, slot and collection. Model paths alone
// cannot distinguish two rows after Duplicate garment or a linked import.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, serde::Serialize, serde::Deserialize)]
struct Bookmark {
    model: String,
    gender: String,
    slot: String,
    collection: String,
    source_id: u32,
}

type Identity<'a> = (&'a str, &'a str, &'a str, &'a str, u32);

impl Bookmark {
    fn new(item: &pack::Item) -> Self {
        Self {
            model: item.model.clone(),
            gender: item.gender.clone(),
            slot: item.slot.clone(),
            collection: item.collection.clone(),
            source_id: item.index,
        }
    }

    fn key(&self) -> Identity<'_> {
        (&self.model, &self.gender, &self.slot, &self.collection, self.source_id)
    }
}

fn identity(item: &pack::Item) -> Identity<'_> {
    (&item.model, &item.gender, &item.slot, &item.collection, item.index)
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(super) struct Wardrobe {
    pub mode: Mode,
    #[serde(skip)]
    previous: Mode,
    #[serde(skip)]
    angle: u8,
    #[serde(skip)]
    character: bool,
    #[serde(skip)]
    four: bool,
    #[serde(skip)]
    cache: Option<FilterCache>,
    size: u8,
    #[serde(rename = "stars", skip_serializing)]
    legacy_stars: BTreeSet<String>,
    #[serde(rename = "recent", skip_serializing)]
    legacy_recent: Vec<String>,
    #[serde(rename = "favourite_garments")]
    stars: BTreeSet<Bookmark>,
    #[serde(rename = "recent_garments")]
    recent: Vec<Bookmark>,
    selected: String,
    selection: Option<Selection>,
    camera: Option<([f32; 3], [f32; 2])>,
    garment_focus: Option<bool>,
    camera_slot: usize,
    widths: Option<[f32; 2]>,
    layout: Option<layouts::Layout>,
    folded: [bool; 2],
    #[serde(skip)]
    only_stars: bool,
    #[serde(skip)]
    recent_view: Option<Vec<Bookmark>>,
    #[serde(skip)]
    collection: Option<String>,
}
impl Wardrobe {
    fn migrate_bookmarks(&mut self, items: &[pack::Item]) {
        if self.legacy_stars.is_empty() && self.legacy_recent.is_empty() {
            return;
        }
        // Older stars applied to every row using the file. Preserve those
        // stars, but allow each one to be removed independently from now on.
        let mut recent: std::collections::HashMap<_, _> = self.legacy_recent.iter()
            .map(|path| (path.as_str(), Vec::new())).collect();
        for item in items {
            if self.legacy_stars.contains(&item.model) {
                self.stars.insert(Bookmark::new(item));
            }
            if let Some(group) = recent.get_mut(item.model.as_str()) {
                group.push(item);
            }
        }
        for name in &self.legacy_recent {
            for item in recent.remove(name.as_str()).unwrap_or_default() {
                if self.recent.len() == 50 {
                    break;
                }
                let key = Bookmark::new(item);
                if !self.recent.contains(&key) {
                    self.recent.push(key);
                }
            }
        }
        self.legacy_stars.clear();
        self.legacy_recent.clear();
    }

    fn restore_selection(&self, items: &[pack::Item]) -> Option<(usize, Option<usize>)> {
        let Some(saved) = &self.selection else {
            // Older workspace files only stored the model path.
            return items.iter().position(|i| i.model == self.selected).map(|j| (j, None));
        };
        items.iter().enumerate()
            .filter(|(_, item)| {
                item.model == self.selected
                    && item.gender == saved.gender
                    && item.slot == saved.slot
                    && item.collection == saved.collection
            })
            .map(|(row, item)| (row, saved.colour(item)))
            .min_by_key(|&(row, colour)| {
                (colour.is_none(), items[row].index != saved.source_id, row != saved.row)
            })
    }

    fn restore_camera(&self, project_focus: bool) -> Option<(project::SavedCamera, usize)> {
        let (angles_zoom, pan) = self.camera?;
        let camera = project::SavedCamera {
            angles_zoom,
            pan,
            garment_focus: self.garment_focus.unwrap_or(project_focus),
        };
        let slot = if self.camera_slot <= 2 { self.camera_slot } else { 0 };
        (angles_zoom[2] > 0. && angles_zoom[2] < 100.).then_some((camera, slot))
    }

    pub(super) fn path(path: &Path) -> Option<PathBuf> {
        use sha2::{Digest, Sha256};
        if cfg!(test) {
            return None;
        }
        Some(session_file()?.with_file_name("workspace").join(format!(
            "{:x}.json",
            Sha256::digest(path.as_os_str().as_encoded_bytes())
        )))
    }
    pub(super) fn has_filter(&self) -> bool {
        self.only_stars || self.recent_view.is_some() || self.collection.is_some()
    }
    pub fn reset(&mut self) {
        self.cache = None;
        self.only_stars = false;
        self.recent_view = None;
        self.collection = None;
    }
    pub(super) fn rebind(&mut self, paths: &project::ManagedPaths) {
        if paths.is_empty() {
            return;
        }
        // Saving can relocate models without changing the project revision.
        if let Some(model) = paths.get(&self.selected) {
            self.selected.clone_from(model);
        }
        if let Some((_, texture)) = self.selection.as_mut().and_then(|s| s.texture.as_mut())
            && let Some(path) = paths.get(texture)
        {
            texture.clone_from(path);
        }
        self.remap_bookmarks(|key| paths.get(&key.model));
    }

    pub(super) fn rebind_rows<'a>(
        &mut self,
        rows: impl IntoIterator<Item = (&'a pack::Item, &'a String)>,
    ) {
        let changed: std::collections::HashMap<_, _> = rows.into_iter()
            .filter(|(before, after)| &before.model != *after)
            .map(|(before, after)| (identity(before), after))
            .collect();
        if !changed.is_empty() {
            self.remap_bookmarks(|key| changed.get(&key.key()).copied());
        }
    }

    fn remap_bookmarks<'a>(&mut self, replacement: impl Fn(&Bookmark) -> Option<&'a String>) {
        self.cache = None;
        let remap = |mut key: Bookmark| {
            if let Some(model) = replacement(&key) {
                key.model.clone_from(model);
            }
            key
        };
        self.stars = std::mem::take(&mut self.stars)
            .into_iter()
            .map(remap)
            .collect();
        // Multiple source paths can now point to one model. Keep its newest visit.
        for list in std::iter::once(&mut self.recent).chain(self.recent_view.iter_mut()) {
            let mut seen = BTreeSet::new();
            *list = std::mem::take(list)
                .into_iter()
                .map(remap)
                .filter(|name| seen.insert(name.clone()))
                .collect();
        }
    }
    fn toggle_recent(&mut self) {
        self.cache = None;
        // Browsing records visits without moving rows under the cursor.
        self.recent_view = self.recent_view.is_none().then(|| self.recent.clone());
    }
    pub fn visit(&mut self, item: &pack::Item) {
        let key = identity(item);
        if self.recent.first().is_some_and(|x| x.key() == key) {
            return;
        }
        self.recent.retain(|s| s.key() != key);
        self.recent.insert(0, Bookmark::new(item));
        self.recent.truncate(50);
    }
    pub fn cached_rows(
        &mut self,
        items: &[pack::Item],
        revision: u64,
        base: Option<Arc<Vec<usize>>>,
        marked: &BTreeSet<usize>,
    ) -> Option<Arc<Vec<usize>>> {
        // Undo and structural edits can clear marks without a browser action.
        if self.mode == Mode::Compare && marked.is_empty() {
            self.mode = self.previous;
            self.cache = None;
        }
        let comparing = self.mode == Mode::Compare;
        if !comparing && self.recent_view.is_none() && !self.only_stars && self.collection.is_none()
        {
            return base;
        }
        if let Some(cache) = &self.cache
            && cache.revision == revision
            && cache.count == items.len()
            && match &cache.marked {
                None => !comparing,
                Some(previous) => {
                    comparing && previous.len() == marked.len() && previous.iter().eq(marked.iter())
                }
            }
            && match (&cache.source, &base) {
                (None, None) => true,
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                _ => false,
            }
        {
            return Some(cache.rows.clone());
        }
        let rows = self.filter(items, base.clone(), marked)?;
        self.cache = Some(FilterCache {
            revision,
            count: items.len(),
            source: base,
            marked: comparing.then(|| marked.iter().copied().collect()),
            rows: rows.clone(),
        });
        Some(rows)
    }
    pub fn filter(
        &self,
        items: &[pack::Item],
        base: Option<Arc<Vec<usize>>>,
        marked: &BTreeSet<usize>,
    ) -> Option<Arc<Vec<usize>>> {
        let compare = self.mode == Mode::Compare;
        if !compare && self.recent_view.is_none() && !self.only_stars && self.collection.is_none() {
            return base;
        }
        let intersect = compare && base.is_some();
        // Bookmark's derived order matches key(), so the borrowed keys
        // already form a sorted index without a second tree.
        let stars = self.only_stars.then(|| self.stars.iter().map(Bookmark::key).collect::<Vec<_>>());
        let allow = |j: usize| {
            let i = &items[j];
            (!intersect || marked.contains(&j))
                && stars.as_ref().is_none_or(|keys| keys.binary_search(&identity(i)).is_ok())
                && self.collection.as_ref().is_none_or(|c| *c == i.collection)
        };
        // Visits are limited to 50 garments. Group once by visit position
        // instead of looking up the same filenames on every sort comparison.
        let mut rows = Vec::new();
        let mut recent = self.recent_view.as_ref().map(|paths| {
            let order: std::collections::HashMap<_, _> =
                paths.iter().enumerate().map(|(n, s)| (s.key(), n)).collect();
            (order, vec![Vec::new(); paths.len()])
        });
        let append = |j: usize| {
            if !allow(j) {
                return;
            }
            if let Some((order, groups)) = &mut recent {
                if let Some(&pos) = order.get(&identity(&items[j])) {
                    groups[pos].push(j);
                }
            } else {
                rows.push(j);
            }
        };
        match base {
            None if compare => marked
                .iter()
                .copied()
                .filter(|&j| j < items.len())
                .for_each(append),
            Some(indices) => indices.iter().copied().for_each(append),
            None => (0..items.len()).for_each(append),
        }
        if let Some((_, groups)) = recent {
            rows.extend(groups.into_iter().flatten());
        }
        Some(Arc::new(rows))
    }
    // Query, marked and issue filters preserve ascending project indices.
    // Recent visits are the only filter that reorders them.
    pub(super) fn row_position(&self, rows: &[usize], index: usize) -> Option<usize> {
        if self.recent_view.is_some() {
            rows.iter().position(|&row| row == index)
        } else {
            rows.binary_search(&index).ok()
        }
    }
    pub fn columns(&self, w: f32) -> usize {
        let width = match self.size {
            1 => 86.,
            2 => 176.,
            _ => 118.,
        };
        (((w - 26.) / width) as usize).clamp(1, 6)
    }
}
impl Studio {
    pub(super) fn library_page(&mut self, height: f32, width: f32, forward: bool) -> Option<usize> {
        let visible = self.filtered_rows();
        let mode = self.wardrobe.mode;
        if mode == Mode::List && self.group_by_category {
            let rows = self.library_rows(visible.as_ref());
            let pos = self.library_position(self.index);
            return page_target(rows.len(), pos, (height / 54.) as usize, forward, |i| {
                match &rows[i] {
                    LibraryRow::Item(j) => Some(*j),
                    _ => None,
                }
            });
        }
        let len = visible.as_ref().map_or(self.p.items.len(), |rows| rows.len());
        let pos = match &visible {
            Some(rows) => self.wardrobe.row_position(rows, self.index),
            None => (self.index < len).then_some(self.index),
        };
        let step = match mode {
            Mode::List => (height / 54.) as usize,
            Mode::Compare => if self.wardrobe.four { 4 } else { 2 },
            Mode::Grid | Mode::Catalogue => {
                let columns = self.wardrobe.columns(width);
                let row = ((width - 26.) / columns as f32).floor() + 24.;
                columns * ((height / row) as usize).max(1)
            }
        };
        page_target(len, pos, step, forward, |i| {
            Some(visible.as_ref().map_or(i, |rows| rows[i]))
        })
    }

    pub(super) fn save_workspace(&self) {
        let Some(file) = self.path.as_deref().and_then(Wardrobe::path) else {
            return;
        };
        let Some(dir) = file.parent() else { return };
        let Ok(mut v) = serde_json::to_value(&self.wardrobe) else {
            return;
        };
        v["layout"] = serde_json::json!(layouts::Layout::capture(self));
        v["widths"] = serde_json::json!([self.library_width, self.inspector_width]);
        v["folded"] = serde_json::json!([self.library_collapsed, self.inspector_collapsed]);
        if let Some(i) = self.p.items.get(self.index) {
            v["selected"] = serde_json::json!(i.model);
            v["selection"] = serde_json::json!(Selection::capture(i, self.index, self.texture));
            v["camera"] = serde_json::json!([self.camera, self.pan]);
            v["garment_focus"] = serde_json::json!(self.tools.garment_focus);
            v["camera_slot"] = serde_json::json!(self.camera_slot);
        } else {
            v["selected"] = serde_json::json!("");
            v["selection"] = serde_json::Value::Null;
            v["camera"] = serde_json::Value::Null;
            v["garment_focus"] = serde_json::Value::Null;
            v["camera_slot"] = serde_json::json!(0);
        }
        if std::fs::create_dir_all(dir).is_ok()
            && let Ok(mut tmp) = tempfile::NamedTempFile::new_in(dir)
            && serde_json::to_writer(&mut tmp, &v).is_ok()
        {
            let _ = tmp.persist(file);
        }
    }
    pub(super) fn load_workspace(&mut self) {
        if let Some(path) = self.path.as_deref().and_then(Wardrobe::path)
            && let Ok(data) = std::fs::read(path)
            && let Ok(mut w) = serde_json::from_slice::<Wardrobe>(&data)
        {
            if let Some([left, right]) = w.widths {
                self.library_width = layouts::library_width(left);
                self.inspector_width = layouts::inspector_width(right);
            }
            [self.library_collapsed, self.inspector_collapsed] = w.folded;
            if w.mode == Mode::Compare {
                w.mode = Mode::Grid;
            }
            w.migrate_bookmarks(&self.p.items);
            if let Some((j, colour)) = w.restore_selection(&self.p.items) {
                self.index = j;
                self.texture = colour.unwrap_or_else(|| {
                    let item = &self.p.items[j];
                    let preferred = self.tools.preview_variation(&self.p.items, j);
                    if usable(item, preferred) {
                        preferred
                    } else {
                        (0..item.textures.len()).find(|&i| usable(item, i)).unwrap_or(0)
                    }
                });
                if let Some((camera, slot)) = w.restore_camera(self.tools.garment_focus) {
                    self.camera = camera.angles_zoom;
                    self.pan = camera.pan;
                    self.tools.garment_focus = camera.garment_focus;
                    self.camera_slot = slot;
                }
            }
            let layout = w.layout.take();
            self.wardrobe = w;
            if let Some(layout) = layout {
                layout.apply(self);
            }
        }
    }
    pub(super) fn save_thumbnail(&self) {
        if self.awaiting_selection_frame || self.busy || self.quick.is_some() {
            return;
        }
        let Some(file) = self.path.as_deref().and_then(Wardrobe::path) else {
            return;
        };
        let Some(frame) = &self.frame else { return };
        let Some(bytes) = frame.as_bytes(0) else {
            return;
        };
        let size = frame.size(0);
        let (w, h) = (size.width.0 as usize, size.height.0 as usize);
        if w == 0 || h == 0 || bytes.len() != w * h * 4 {
            return;
        }
        let edge = w.min(h);
        let thumb = image::RgbaImage::from_fn(96, 96, |x, y| {
            let at = 4
                * ((y as usize * edge / 96 + (h - edge) / 2) * w
                    + (x as usize * edge / 96 + (w - edge) / 2));
            image::Rgba([bytes[at + 2], bytes[at + 1], bytes[at], bytes[at + 3]])
        });
        if let Some(dir) = file.parent()
            && let Ok(mut tmp) = tempfile::NamedTempFile::new_in(dir)
            && thumb.write_to(&mut tmp, image::ImageFormat::Png).is_ok()
        {
            let _ = tmp.persist(file.with_extension("png"));
        }
    }
    pub(super) fn change_browser(&mut self, c: Change) {
        let Some(i) = self.p.items.get(self.index) else {
            return;
        };
        let w = &mut self.wardrobe;
        if !matches!(
            c,
            Change::Variation(..) | Change::Angle(_) | Change::Character | Change::Four
        ) {
            w.cache = None;
        }
        match c {
            Change::Layout(mode) => {
                if mode == Mode::Compare && w.mode != Mode::Compare {
                    if self.tools.selected.is_empty() {
                        self.message = "Mark garments with Ctrl+click before comparing.".into();
                        return;
                    }
                    w.previous = w.mode;
                    w.character = w.mode == Mode::Catalogue;
                    w.angle = 0;
                    self.tools.playing = None;
                }
                w.mode = mode;
            }
            Change::CloseComparison => w.mode = w.previous,
            Change::Variation(j, previous) => {
                if w.mode != Mode::Compare
                    || !self.tools.selected.contains(&j)
                    || j >= self.p.items.len()
                {
                    return;
                }
                let choices: Vec<_> = comparison_choices(&self.p.items[j]).collect();
                if choices.len() < 2 {
                    return;
                }
                let current = self.browser_variation(j);
                let pos = choices.iter().position(|&v| v == current).unwrap_or(0);
                let step = if previous { choices.len() - 1 } else { 1 };
                let next = choices[(pos + step) % choices.len()];
                if j == self.index {
                    self.texture = next;
                }
                self.tools.remember(j, next);
                self.load_preview(true);
                return;
            }
            Change::Angle(angle) => w.angle = angle,
            Change::Character => w.character = !w.character,
            Change::Four => w.four = !w.four,
            Change::Size => w.size = (w.size % 3 + 1) % 3,
            Change::Favourite => {
                let key = Bookmark::new(i);
                if !w.stars.remove(&key) {
                    w.stars.insert(key);
                }
            }
            Change::Stars => w.only_stars = !w.only_stars,
            Change::Recent => w.toggle_recent(),
            Change::Collection => {
                w.collection = if w.collection.is_some() {
                    None
                } else {
                    Some(i.collection.clone())
                }
            }
        }
        self.save_workspace();
    }
    pub(super) fn library_disabled(&self) -> bool {
        self.busy
            || self.tools.label.is_some()
            || self.tools.editor.as_ref().is_some_and(|ed| !ed.layers().is_empty())
    }

    pub(super) fn library_keyboard_active(&self) -> bool {
        self.keyboard_region.is_none() && self.library_accepts_input()
    }

    pub(super) fn library_accepts_input(&self) -> bool {
        let t = &self.tools;
        self.palette.is_none()
            && self.file_menu.is_none()
            && self.context_menu.is_none()
            && !self.busy
            && !self.build_wizard
            && !t.tattoo_open
            && t.editor.is_none()
            && t.label.is_none()
            && t.size_draft.is_none()
            && t.hex.is_none()
            && t.tag.is_none()
            && t.rename.is_none()
            && t.mask_name.is_none()
            && t.collection_draft.is_none()
            && t.embedded_draft.is_none()
            && t.order_draft.is_none()
            && t.equip_edit.is_none()
            && t.cycle_name.is_none()
    }

    pub(super) fn library_item_focused(&self, j: usize) -> bool {
        j == self.index
            && self.library_keyboard_active()
            && !self.slot_picker_open
            && self.subfolder_draft.is_none()
            && !self.query.as_ref().is_some_and(|q| q.editing)
    }

    pub(super) fn library_item_name(&self, j: usize, title: &str) -> String {
        let item = &self.p.items[j];
        let health = match self.item_health(j) {
            Some(ui::Tone::Danger) => ", error",
            Some(ui::Tone::Warning) => ", warning",
            _ => "",
        };
        format!(
            "{title}, {} {}, ID {}, row {}, {} textures{}{}",
            item.gender,
            slot_name(&item.slot),
            item.index,
            j + 1,
            item.textures.len(),
            if j == self.index { ", selected" } else { "" },
            health
        )
    }

    pub(super) fn garment_mark(&self, j: usize, title: &str, cx: &Context<Self>) -> Stateful<Div> {
        let checked = self.tools.selected.contains(&j);
        div()
            .id(("check-item", j))
            .accessible_name(format!("Mark {title}, row {}", j + 1))
            .accessible_checked(checked)
            .accessible_disabled(self.busy || self.tools.editor.is_some() || self.tools.label.is_some())
            .flex_none()
            .p(px(4.))
            .child(ui::checkbox(checked))
            .on_click(cx.listener(move |s, e: &ClickEvent, _, cx| {
                cx.stop_propagation();
                let action = if e.modifiers().shift {
                    Action::SelectRowRange(j)
                } else {
                    Action::ToggleRowCheck(j)
                };
                s.act(action, cx);
            }))
    }

    pub(super) fn wardrobe_controls(&self, cx: &Context<Self>) -> Div {
        let w = &self.wardrobe;
        let favourite = self
            .p
            .items
            .get(self.index)
            .is_some_and(|i| !w.stars.is_empty() && w.stars.contains(&Bookmark::new(i)));
        let button = |title, action, selected| {
            let button = Self::button(title, Action::Browser(action), selected, cx)
                .accessible_disabled(self.library_disabled());
            match action {
                Change::Layout(_) if selected => button.accessible_name(format!("{title}, selected")),
                Change::Favourite => button
                    .accessible_name("Favourite current garment")
                    .accessible_checked(favourite),
                Change::Stars | Change::Recent | Change::Collection => button.accessible_checked(selected),
                Change::Size => button.accessible_name(match w.size {
                    1 => "Cycle thumbnail size, currently small",
                    2 => "Cycle thumbnail size, currently large",
                    _ => "Cycle thumbnail size, currently medium",
                }),
                _ => button,
            }
        };
        col()
            .gap_1()
            .child(
                row()
                    .flex_wrap()
                    .gap_1()
                    .child(button(
                        "List",
                        Change::Layout(Mode::List),
                        w.mode == Mode::List,
                    ))
                    .child(button(
                        "Grid",
                        Change::Layout(Mode::Grid),
                        w.mode == Mode::Grid,
                    ))
                    .child(button(
                        "Catalogue",
                        Change::Layout(Mode::Catalogue),
                        w.mode == Mode::Catalogue,
                    ))
                    .when(
                        !self.tools.selected.is_empty() || w.mode == Mode::Compare,
                        |r| {
                            r.child(button(
                                "Compare marked",
                                Change::Layout(Mode::Compare),
                                w.mode == Mode::Compare,
                            ))
                        },
                    )
                    .when(w.mode != Mode::List, |r| {
                        r.child(button(
                            match w.size {
                                1 => "S",
                                2 => "L",
                                _ => "M",
                            },
                            Change::Size,
                            false,
                        ))
                    }),
            )
            .child(
                row()
                    .gap_1()
                    .flex_wrap()
                    .child(button(
                        if favourite { "★" } else { "☆" },
                        Change::Favourite,
                        false,
                    ))
                    .child(button("Favourites", Change::Stars, w.only_stars))
                    .child(button("Recent", Change::Recent, w.recent_view.is_some()))
                    .child(button(
                        "Collection",
                        Change::Collection,
                        w.collection.is_some(),
                    )),
            )
    }
    pub(super) fn compare_marked(
        &self,
        rows: &[usize],
        cache: &Entity<library_images::Cache>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let w = &self.wardrobe;
        let per_page = if w.four { 4 } else { 2 };
        let start = w.row_position(rows, self.index).unwrap_or(0) / per_page * per_page;
        let end = (start + per_page).min(rows.len());
        let hidden = self.tools.selected.len().saturating_sub(rows.len());
        let button = |label, change, on| Self::button(label, Action::Browser(change), on, cx);
        let header = row()
            .id("garment-comparison-controls")
            .items_center()
            .flex_wrap()
            .gap_1()
            .children(
                ["Front", "Side", "Back"]
                    .into_iter()
                    .enumerate()
                    .map(|(n, label)| {
                        let selected = w.angle == n as u8;
                        button(label, Change::Angle(n as u8), selected)
                            .when(selected, |b| b.accessible_name(format!("{label}, selected")))
                    }),
            )
            .child(button("On character", Change::Character, w.character).accessible_checked(w.character))
            .child(button("2 × 2", Change::Four, w.four)
                .accessible_name("Compare four garments per page")
                .accessible_checked(w.four))
            .when(start > 0, |d| {
                d.child(Self::button(
                    "Previous",
                    Action::Select(rows[start - per_page]),
                    false,
                    cx,
                ).accessible_name("Previous comparison page"))
            })
            .when(end > 0, |d| {
                d.child(
                    div()
                        .text_xs()
                        .child(format!("{}–{} / {}", start + 1, end, rows.len())),
                )
            })
            .when(end < rows.len(), |d| {
                d.child(Self::button("Next", Action::Select(rows[end]), false, cx)
                    .accessible_name("Next comparison page"))
            })
            .when(hidden > 0, |d| {
                d.child(note(format!("{hidden} marked outside filters")).text_xs().text_color(rgb(ui::WARNING_TEXT)))
            })
            .child(button("Close", Change::CloseComparison, false).accessible_name("Close garment comparison"));
        let mut panel = col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .p_1()
            .gap_1()
            .child(header);
        if rows.is_empty() {
            return panel.child(
                div()
                    .text_sm()
                    .child("Close comparison and clear the library filters to see all marked garments."),
            );
        }
        for pair in rows[start..end].chunks(2) {
            let mut line = row().flex_1().min_h_0().items_stretch().gap_1();
            for &j in pair {
                let item = &self.p.items[j];
                let variation = self.browser_variation(j);
                let mut pos = 0;
                let mut count = 0;
                for choice in comparison_choices(item) {
                    if choice == variation {
                        pos = count;
                    }
                    count += 1;
                }
                let texture = item.textures.get(variation);
                let caption = format!("#{} · {}", j + 1, garment_title(item));
                let texture_label = item.texture_label(variation)
                    .map(str::to_owned)
                    .or_else(|| texture.map(|t| asset_leaf(t)))
                    .unwrap_or_else(|| "No external texture".to_string());
                let comparison_name = format!(
                    "Compare {caption}, {texture_label}{}",
                    if j == self.index { ", selected" } else { "" }
                );
                let details = match texture {
                    Some(file) => format!("{} · {}", filename(&item.model), filename(file)),
                    None => filename(&item.model),
                };
                let tile = library_images::comparison(
                    cache,
                    item,
                    texture,
                    (w.character, w.angle),
                    self.thumbnail_epoch,
                    window,
                    cx,
                );
                let button =
                    |label, change, on| Self::button(label, Action::Browser(change), on, cx);
                let footer = row()
                    .items_center()
                    .gap_1()
                    .px_1()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_xs()
                            .text_color(rgb(MUTED))
                            .truncate()
                            .child(texture_label),
                    )
                    .when(count > 1, |d| {
                        d.child(button("‹", Change::Variation(j, true), false)
                            .accessible_name(format!("Previous texture for {caption}")))
                            .child(
                                div()
                                    .text_xs()
                                    .child(format!("{}/{}", pos + 1, count)),
                            )
                            .child(button("›", Change::Variation(j, false), false)
                                .accessible_name(format!("Next texture for {caption}")))
                    });
                line = line.child(
                    col()
                        .id(("compare-garment", j))
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(move |s, e: &MouseDownEvent, _, cx| {
                                cx.stop_propagation();
                                s.context_menu = Some((MenuTarget::Garment(j), e.position));
                                cx.notify();
                            }),
                        )
                        .flex_1()
                        .min_w_0()
                        .border_1()
                        .border_color(rgb(if j == self.index {
                            ACTIVE
                        } else {
                            ui::BORDER_SUBTLE
                        }))
                        .child(
                            col()
                                .id("select")
                                .accessible_name(comparison_name)
                                .tooltip(move |_, cx| cx.new(|_| AssetHint(details.clone())).into())
                                .flex_1()
                                .min_h_0()
                                .cursor_pointer()
                                .child(tile)
                                .child(div().text_sm().px_2().truncate().child(caption))
                                .on_click(cx.listener(move |s, e: &ClickEvent, _, cx| {
                                    s.click_garment(j, e, cx)
                                })),
                        )
                        .child(footer),
                );
            }
            if pair.len() == 1 {
                line = line.child(div().flex_1().min_w_0());
            }
            panel = panel.child(line);
        }
        if w.four && end - start <= 2 {
            panel = panel.child(div().flex_1().min_h_0());
        }
        panel
    }

    pub(super) fn grid_row(
        &self,
        indices: &[usize],
        columns: usize,
        cache: &Entity<library_images::Cache>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let (width, _) = self.sidebar_widths(window.viewport_size().width.into());
        let edge = ((width - 26.) / columns as f32).floor() - 4.;
        let body = self.wardrobe.mode == Mode::Catalogue;
        row()
            .h(px(edge + 28.))
            .gap_1()
            .children(indices.iter().map(|&j| {
                let i = &self.p.items[j];
                let full = filename(&i.model);
                let title = garment_title(i);
                let selected = self.tools.selected.contains(&j);
                let tile = library_images::tile(
                    body,
                    self.browser_texture(j),
                    cache,
                    i,
                    self.thumbnail_epoch,
                    window,
                    cx,
                )
                .size(px(edge - 4.));
                col()
                    .id(("wardrobe", j))
                    .accessible_name(self.library_item_name(j, &title))
                    .accessible_disabled(self.library_disabled())
                    .accessible_focused(self.library_item_focused(j))
                    .tooltip(move |_, cx| cx.new(|_| AssetHint(full.clone())).into())
                    .w(px(edge))
                    .overflow_hidden()
                    .border_1()
                    .border_color(rgb(if j == self.index {
                        ACTIVE
                    } else {
                        ui::BORDER_SUBTLE
                    }))
                    .bg(rgb(if selected {
                        ui::ACCENT_SOFT
                    } else {
                        PANEL
                    }))
                    .hover(|s| s.bg(rgb(ui::BG_CONTROL_HOVER)))
                    .cursor_pointer()
                    .child(tile)
                    .child(
                        row().w_full().min_w_0()
                            .child(self.garment_mark(j, &title, cx))
                            .child(div().flex_1().min_w_0().text_xs().truncate().child(format!(
                                "{}{}",
                                if !self.wardrobe.stars.is_empty() && self.wardrobe.stars.contains(&Bookmark::new(i)) {
                                    "★ "
                                } else {
                                    ""
                                },
                                title
                            ))),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |s, e: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            s.context_menu = Some((MenuTarget::Garment(j), e.position));
                            cx.notify();
                        }),
                    )
                    .on_drag(
                        GarmentDrag {
                            tab: self.active,
                            revision: self.draft_revision,
                            from: j,
                        },
                        |drag, _, _, cx| cx.new(|_| *drag),
                    )
                    .on_drop(cx.listener(move |s, d: &GarmentDrag, _, cx| {
                        if !s.busy && s.active == d.tab && s.draft_revision == d.revision {
                            s.act(Action::MoveGarment(d.from, j), cx)
                        }
                    }))
                    .on_click(
                        cx.listener(move |s, e: &ClickEvent, _, cx| s.click_garment(j, e, cx)),
                    )
            }))
    }
    pub(super) fn click_garment(&mut self, j: usize, e: &ClickEvent, cx: &mut Context<Self>) {
        self.context_menu = None;
        let mods = e.modifiers();
        if mods.shift {
            self.act(Action::SelectRowRange(j), cx);
        } else if mods.control {
            self.act(Action::ToggleRowCheck(j), cx);
        } else if e.click_count() == 2 && self.index == j {
            self.act(Action::Tool(tools::Tool::EditName), cx);
        } else {
            self.tools.last_clicked_row = Some(j);
            self.act(Action::Select(j), cx);
        }
    }
}

// A page can land on a folder heading. Prefer the next garment in the
// requested direction and clamp to the last selectable row at either edge.
fn page_target(len: usize, pos: Option<usize>, step: usize, forward: bool,
               item: impl Fn(usize) -> Option<usize>) -> Option<usize> {
    let last = len.checked_sub(1)?;
    if forward {
        let start = pos.map_or(0, |i| i.saturating_add(step.max(1)).min(last));
        (start..len).chain((0..start).rev()).find_map(item)
    } else {
        let start = pos.map_or(last, |i| i.saturating_sub(step.max(1)).min(last));
        (0..=start).rev().chain(start + 1..len).find_map(item)
    }
}

#[cfg(test)]
mod tests {
    use super::{Arc, BTreeSet, Bookmark, Mode, Selection, Wardrobe, pack, page_target};

    #[cfg(feature = "ui-tests")]
    #[gpui::test]
    fn accessible_library_distinguishes_duplicate_names_and_focus(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            let mut studio = super::Studio::blank(cx.focus_handle());
            studio.p.items = vec![pack::Item::default(); 2];
            studio.index = 1;
            studio.tools.selected.insert(0);
            let marked = studio.library_item_name(0, "Jacket");
            let current = studio.library_item_name(1, "Jacket");
            assert!(marked.contains("row 1") && !marked.contains("selected"));
            assert!(current.contains("row 2") && current.contains("selected"));
            assert!(!studio.library_item_focused(0));
            assert!(studio.library_item_focused(1));
            studio.slot_picker_open = true;
            assert!(!studio.library_item_focused(1));
            studio.slot_picker_open = false;
            studio.query.get_or_insert_with(Default::default).editing = true;
            assert!(!studio.library_item_focused(1));
            studio.query = None;
            studio.keyboard_region = Some((0, 0));
            assert!(!studio.library_item_focused(1));
        });
    }

    fn key(name: &str) -> Bookmark {
        Bookmark::new(&pack::Item { model: name.into(), ..Default::default() })
    }

    fn visits(w: &Wardrobe) -> Vec<&str> {
        w.recent.iter().map(|k| k.model.as_str()).collect()
    }

    #[test]
    fn shared_models_keep_independent_favourites_and_recent_through_undo() {
        use crate::project::{Project, history::Snapshot};
        let mut p = Project::default();
        p.items = vec![pack::Item {
            model: "shared.ydd".into(),
            gender: "female".into(),
            slot: "jbib".into(),
            ..Default::default()
        }; 5];
        p.items[1].gender = "male".into();
        p.items[2].index = 1;
        p.items[3].collection = "summer".into();
        p.items[4].slot = "accs".into();
        let mut w = Wardrobe::default();
        w.stars.insert(Bookmark::new(&p.items[0]));
        w.visit(&p.items[1]);
        w.visit(&p.items[0]);
        w.visit(&p.items[2]);
        let mut w: Wardrobe = serde_json::from_slice(&serde_json::to_vec(&w).unwrap()).unwrap();
        w.toggle_recent();
        let check = |w: &mut Wardrobe, p: &Project| {
            w.only_stars = true;
            assert_eq!(w.filter(&p.items, None, &Default::default()).unwrap().as_slice(), [0]);
            w.only_stars = false;
            assert_eq!(w.filter(&p.items, None, &Default::default()).unwrap().as_slice(), [2, 0, 1]);
        };
        check(&mut w, &p);
        let mut step = Snapshot::capture(&p, None);
        step.model_links = vec![[1, 1]];
        let copy = String::from("optimised.ydd");
        w.rebind_rows([(&p.items[1], &copy)]);
        p.items[1].model = copy;
        check(&mut w, &p);
        for _ in 0..2 {
            w.rebind_rows(step.wardrobe_rows(&p));
            step = step.exchange(&mut p);
            check(&mut w, &p);
        }
        let mut old: Wardrobe = serde_json::from_str(
            r#"{"stars":["shared.ydd"],"recent":["shared.ydd"]}"#
        ).unwrap();
        old.migrate_bookmarks(&p.items);
        assert_eq!(old.stars.len(), 4);
        assert_eq!(old.recent.len(), 4);
        old.stars.remove(&Bookmark::new(&p.items[0]));
        assert!(old.stars.contains(&Bookmark::new(&p.items[2])));
    }

    #[test]
    fn workspace_camera_restores_both_framing_modes_and_respects_legacy_defaults() {
        let mut saved: Wardrobe = serde_json::from_str(
            r#"{"camera":[[0.5,0.25,2.0],[0.25,-0.5]]}"#
        ).unwrap();
        for focus in [true, false] {
            let (camera, slot) = saved.restore_camera(focus).unwrap();
            assert_eq!(camera.garment_focus, focus);
            assert_eq!(slot, 0);
        }
        for (slot, focus) in [(0, true), (1, false), (2, true)] {
            saved.garment_focus = Some(focus);
            saved.camera_slot = slot;
            let loaded: Wardrobe =
                serde_json::from_slice(&serde_json::to_vec(&saved).unwrap()).unwrap();
            let (camera, restored_slot) = loaded.restore_camera(!focus).unwrap();
            assert_eq!(restored_slot, slot);
            assert_eq!(camera.garment_focus, focus);
            assert_eq!((camera.angles_zoom, camera.pan), saved.camera.unwrap());
        }
        saved.camera_slot = 3;
        assert_eq!(saved.restore_camera(true).unwrap().1, 0);
        saved.camera = Some(([0.; 3], [0.; 2]));
        assert!(saved.restore_camera(true).is_none());
        saved.camera = None;
        assert!(saved.restore_camera(true).is_none());
    }

    #[test]
    fn workspace_recovers_shared_model_and_colour_after_reordering() {
        let mut items = vec![pack::Item {
            model: "top.ydd".into(),
            gender: "female".into(),
            slot: "jbib".into(),
            collection: "summer".into(),
            textures: vec!["a.ytd".into(), "b.ytd".into()],
            ..Default::default()
        }; 5];
        items[0].gender = "male".into();
        items[1].collection = "winter".into();
        items[2].slot = "accs".into();
        items[3].textures[1] = "other.ytd".into();
        let saved = Wardrobe {
            selected: items[4].model.clone(),
            selection: Some(Selection::capture(&items[4], 4, 1)),
            ..Default::default()
        };
        let mut w: Wardrobe = serde_json::from_slice(&serde_json::to_vec(&saved).unwrap()).unwrap();
        assert_eq!(w.restore_selection(&items), Some((4, Some(1))));
        items.swap(3, 4);
        items[3].textures.swap(0, 1);
        assert_eq!(w.restore_selection(&items), Some((3, Some(0))));
        items.truncate(4);
        items[3].texture_gaps.insert(0);
        assert_eq!(w.restore_selection(&items), Some((3, None)));
        assert!(Selection::capture(&items[3], 3, 0).texture.is_none());
        items[3].texture_gaps.clear();
        items[3].reserved_textures.insert(0);
        assert_eq!(w.restore_selection(&items), Some((3, None)));
        items[3].reserved_textures.clear();
        w.rebind(&[("b.ytd".into(), "saved.ytd".into())].into());
        items[3].textures[0] = "saved.ytd".into();
        assert_eq!(w.restore_selection(&items), Some((3, Some(0))));
        assert_eq!(w.restore_selection(&items[..3]), None);
        let old: Wardrobe = serde_json::from_str(r#"{"selected":"top.ydd"}"#).unwrap();
        assert_eq!(old.restore_selection(&items), Some((0, None)));
    }

    #[test]
    fn workspace_breaks_exact_ties_by_row_and_texture_index() {
        let mut items = vec![pack::Item {
            model: "shared.ydd".into(),
            textures: vec!["same.ytd".into(); 2],
            ..Default::default()
        }; 3];
        items[2].index = 3;
        let saved = Wardrobe {
            selected: items[1].model.clone(),
            selection: Some(Selection::capture(&items[1], 1, 1)),
            ..Default::default()
        };
        assert_eq!(saved.restore_selection(&items), Some((1, Some(1))));
        items.swap(1, 2);
        items[0].index = 1;
        assert_eq!(saved.restore_selection(&items), Some((2, Some(1))));
    }
    #[test]
    fn page_navigation_skips_headers_and_clamps_to_filtered_edges() {
        let rows = [None, Some(8), Some(1), None, Some(6), None];
        let jump = |pos, forward| page_target(rows.len(), pos, 2, forward, |i| rows[i]);
        assert_eq!(jump(Some(1), true), Some(6));
        assert_eq!(jump(Some(4), false), Some(1));
        assert_eq!(jump(Some(4), true), Some(6));
        assert_eq!(jump(None, true), Some(8));
        assert_eq!(jump(None, false), Some(6));
        assert_eq!(page_target(0, None, 0, true, Some), None);
        assert_eq!(page_target(3, None, 1, false, |_| None), None);
    }

    #[test]
    fn optimised_favourites_and_recent_follow_undo_and_redo() {
        use crate::project::{Project,history::Snapshot};
        let mut project = Project::default();
        project.items.push(pack::Item {model:"shirt".into(), ..Default::default()});
        let mut step = Snapshot::capture(&project,None);
        step.model_links = vec![[0,0]];
        project.items[0].model = "managed".into();
        let mut w = Wardrobe {
            stars: [key("managed")].into(), only_stars:true,
            recent: vec![key("managed")], ..Default::default()
        };
        w.toggle_recent();
        for name in ["shirt","managed"] {
            w.rebind_rows(step.wardrobe_rows(&project));
            step = step.exchange(&mut project);
            assert!(w.stars.contains(&key(name)));
            assert_eq!(visits(&w), [name]);
            assert_eq!(&**w.cached_rows(&project.items,1,None,&Default::default()).unwrap(), &[0]);
        }
    }

    #[test]
    fn managed_paths_preserve_favourites_and_newest_visits_across_save() {
        let mut w = Wardrobe {
            selected: "a".into(),
            stars: [key("a"), key("b"), key("untouched")].into(),
            recent: vec![key("b"), key("untouched"), key("a")],
            only_stars: true,
            ..Default::default()
        };
        w.toggle_recent();
        let mut items: Vec<_> = ["a", "b", "untouched"]
            .into_iter()
            .map(|name| pack::Item {
                model: name.into(),
                ..Default::default()
            })
            .collect();
        let visible = |w: &mut Wardrobe, items: &[pack::Item]| {
            w.cached_rows(items, 7, None, &Default::default()).unwrap()
        };
        assert_eq!(visible(&mut w, &items).as_slice(), [1, 2, 0]);
        let paths = [("a".into(), "saved".into()), ("b".into(), "saved".into())].into();
        w.rebind(&paths);
        items[0].model = "saved".into();
        items[1].model = "saved".into();
        assert_eq!(visible(&mut w, &items).as_slice(), [0, 1, 2]);
        let loaded: Wardrobe = serde_json::from_slice(&serde_json::to_vec(&w).unwrap()).unwrap();
        assert_eq!(loaded.selected, "saved");
        assert_eq!(loaded.stars, [key("saved"), key("untouched")].into());
        assert_eq!(visits(&loaded), ["saved", "untouched"]);
    }

    #[test]
    fn filters_intersect_and_recent_visits_are_unique() {
        let mut w = Wardrobe::default();
        let items: Vec<_> = ["a", "b", "c", "d"]
            .into_iter()
            .map(|name| pack::Item {
                model: name.into(),
                collection: if name == "d" { "other" } else { "primary" }.into(),
                ..Default::default()
            })
            .collect();
        for index in [2, 1, 0, 2, 3] {
            w.visit(&items[index]);
        }
        assert_eq!(visits(&w), ["d", "c", "a", "b"]);
        w.stars.extend([0, 2, 3].map(|index| Bookmark::new(&items[index])));
        w.only_stars = true;
        w.toggle_recent();
        w.collection = Some("primary".into());
        assert_eq!(
            w.filter(&items, None, &Default::default())
                .unwrap()
                .as_slice(),
            [2, 0]
        );
        w.mode = Mode::Compare;
        assert_eq!(
            w.filter(&items, Some(Arc::new(vec![1, 2, 3])), &[1, 2].into())
                .unwrap()
                .as_slice(),
            [2]
        );
        let loaded: Wardrobe = serde_json::from_slice(&serde_json::to_vec(&w).unwrap()).unwrap();
        assert_eq!(loaded.stars, w.stars);
        assert!(!loaded.only_stars && loaded.recent_view.is_none() && loaded.collection.is_none());
    }

    #[test]
    fn comparison_restores_previous_browser_only_when_marks_are_cleared() {
        let items = [pack::Item::default()];
        let mut w = Wardrobe {
            mode: Mode::Compare,
            previous: Mode::Catalogue,
            ..Default::default()
        };
        let no_matches = Some(Arc::new(Vec::new()));
        assert!(w.cached_rows(&items, 0, no_matches, &[0].into()).unwrap().is_empty());
        assert!(w.mode == Mode::Compare);
        assert!(w.cached_rows(&items, 1, None, &BTreeSet::new()).is_none());
        assert!(w.mode == Mode::Catalogue);
    }

    #[test]
    fn comparison_cache_tracks_membership_and_filtered_recent_order() {
        let items: Vec<_> = ["a", "b", "a", "c", "d", "e"]
            .into_iter()
            .map(|model| pack::Item {
                model: model.into(),
                collection: if model == "d" { "other" } else { "main" }.into(),
                ..Default::default()
            })
            .collect();
        let mut w = Wardrobe {
            mode: Mode::Compare,
            only_stars: true,
            collection: Some("main".into()),
            ..Default::default()
        };
        for index in [0, 1, 3, 4, 5] {
            w.visit(&items[index]);
            if index != 5 {
                w.stars.insert(Bookmark::new(&items[index]));
            }
        }
        w.toggle_recent();
        let search = Some(Arc::new(vec![2, 0, 1, 3, 4, 5]));
        let mut marked = BTreeSet::from([0, 1, 2, 4, 5]);
        let first = w.cached_rows(&items, 0, search.clone(), &marked).unwrap();
        assert_eq!(&*first, &[1, 2, 0]);
        assert!(Arc::ptr_eq(
            &first,
            &w.cached_rows(&items, 0, search.clone(), &marked).unwrap()
        ));
        marked.remove(&1);
        marked.insert(3);
        let next = w.cached_rows(&items, 0, search, &marked).unwrap();
        assert_eq!(&*next, &[3, 2, 0]);
        let narrowed = Some(Arc::new(vec![0, 1, 2]));
        assert_eq!(
            &*w.cached_rows(&items, 0, narrowed.clone(), &marked).unwrap(),
            &[0, 2]
        );
        w.mode = Mode::Grid;
        assert_eq!(
            &*w.cached_rows(&items, 0, narrowed, &marked).unwrap(),
            &[1, 0, 2]
        );
    }

    #[test]
    fn arrow_visits_keep_recent_order_until_reopened() {
        let mut w = Wardrobe::default();
        let items: Vec<_> = ["a", "b", "c"]
            .into_iter()
            .map(|name| {
                pack::Item {
                    model: name.into(),
                    ..Default::default()
                }
            })
            .collect();
        for item in &items {
            w.visit(item);
        }
        w.toggle_recent();
        for step in 0..3 {
            // A changed revision forces a fresh sort for each step.
            let rows = w
                .cached_rows(&items, step as u64, None, &Default::default())
                .unwrap();
            assert_eq!(rows.as_slice(), [2, 1, 0]);
            w.visit(&items[rows[step]]);
        }
        assert_eq!(visits(&w), ["a", "b", "c"]);
        w.toggle_recent();
        w.toggle_recent();
        assert_eq!(
            w.cached_rows(&items, 2, None, &Default::default())
                .unwrap()
                .as_slice(),
            [0, 1, 2]
        );
    }
}
